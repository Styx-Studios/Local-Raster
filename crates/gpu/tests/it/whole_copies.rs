//! Whole-texture copies into textures nothing wrote before. On the Intel UHD Graphics 630 under
//! D3D12 such a copy, landing in memory a freed texture used, leaves blocks of that memory in
//! place (`localraster_gpu::copies`): unprimed, the lower-stack cache (one whole 1024 px chunk per
//! entry) shows garbage under every edit above the cached layers, in documents of ordinary size.
//! Skips when no GPU adapter exists, or when it can't render `Rgba32Float`.

use localraster_color::{ColorMode, PixelFormat, SampleType};
use localraster_doc::{Document, Layer, LayerMask};
use localraster_geom::{Rect, Size};
use localraster_gpu::{Compositor, render_to_vec, render_to_vec_stats};

use crate::GPU_LOCK;

const TOL: f32 = 1.0 / 255.0 + 4.0 * f32::EPSILON;

/// A device that can render `Rgba32Float` (what the parity checks need).
fn device() -> Option<(wgpu::Device, wgpu::Queue)> {
    let (adapter, device, queue) = crate::device()?;
    if Compositor::preferred_acc_format(&adapter) != wgpu::TextureFormat::Rgba32Float {
        eprintln!("skipping: the adapter can't render Rgba32Float");
        return None;
    }
    Some((device, queue))
}

fn rnd(seed: u32, i: u32) -> f32 {
    let mut h = seed.wrapping_mul(0x9e37_79b9) ^ i.wrapping_mul(0x85eb_ca6b);
    h ^= h >> 13;
    h = h.wrapping_mul(0xc2b2_ae35);
    h ^= h >> 16;
    (h & 0xffff) as f32 / 65535.0
}

/// A noise background (alpha 0.3..1) and an empty `fmt` layer above it, with a mask.
fn doc(w: u32, h: u32, fmt: PixelFormat) -> Document {
    let mut d = Document::new("t", Size::new(w, h), ColorMode::Rgb, SampleType::U8);
    let mut bg = Layer::raster("bg", PixelFormat::RGBA8);
    let data: Vec<f32> =
        (0..w * h).flat_map(|i| (0..4u32).map(move |c| if c == 3 { 0.3 + 0.7 * rnd(1 + c * 7919, i) } else { rnd(1 + c * 7919, i) })).collect();
    bg.surface_mut().expect("raster").write_region(Rect::from_xywh(0, 0, w, h), &data);
    d.layers.push(bg);
    let mut top = Layer::raster("top", fmt);
    top.surface_mut().expect("raster").fill_rect(Rect::new(100, 100, 300, 300), &[0.9, 0.1, 0.3, 0.7][..fmt.channels()]);
    let mut m = LayerMask::reveal_all();
    m.surface = localraster_raster::Surface::with_default(PixelFormat::GRAY8, &[0.75]);
    m.surface.fill_rect(Rect::new(110, 110, 120, 120), &[0.25]);
    top.mask = Some(m);
    d.layers.push(top);
    d
}

fn worst(cpu: &[[f32; 4]], gpu: &[[f32; 4]]) -> (f32, usize) {
    let mut worst = (0.0f32, 0usize);
    for (i, (c, o)) in cpu.iter().zip(gpu).enumerate() {
        for k in 0..4 {
            let (pc, po) = if k == 3 { (c[3], o[3]) } else { (c[k] * c[3], o[k] * o[3]) };
            let d = (pc - po).abs();
            if d.is_nan() || d > worst.0 {
                worst = (if d.is_nan() { 9.0 } else { d }, i);
            }
        }
    }
    worst
}

/// Renders whose textures are freed again, so the textures made next land in recycled memory:
/// paged documents (a small texture limit) and throwaway compositors.
fn recycle(comp: &Compositor, device: &wgpu::Device, queue: &wgpu::Queue) {
    let mut paged = comp.sibling();
    paged.set_texture_limit(256);
    for fmt in [PixelFormat::RGBA8, PixelFormat::RGBA32F] {
        let mut d = doc(1100, 700, fmt);
        for dab in [Rect::new(480, 320, 760, 380), Rect::new(520, 560, 580, 620)] {
            d.layers[1].surface_mut().expect("raster").fill_rect(dab, &[0.9, 0.1, 0.3, 0.7][..fmt.channels()]);
            render_to_vec(&mut paged, device, queue, &d, d.bounds()).expect("paged render");
            render_to_vec(&mut comp.sibling(), device, queue, &d, d.bounds()).expect("render");
        }
    }
}

/// The lower-stack cache restores whole chunks exactly after memory was recycled. Documents of
/// 2100 × 1100 px hold two whole 1024 px chunks, which the cache captures with whole copies.
pub(crate) fn whole_chunks_restore_exactly(comp: &mut Compositor, device: &wgpu::Device, queue: &wgpu::Queue) {
    recycle(comp, device, queue);
    let (w, h) = (2100u32, 1100u32);
    for round in 0..2 {
        let mut d = doc(w, h, PixelFormat::RGBA8);
        for step in 0..3 {
            if step > 0 {
                let x = 100 + step * 50;
                d.layers[1].surface_mut().expect("raster").fill_rect(Rect::new(x, 100, x + 40, 140), &[0.1, 0.8, 0.3, 0.9]);
            }
            let cpu = localraster_compose::render(&d, d.bounds());
            let (gpu, stats) = render_to_vec_stats(comp, device, queue, &d, d.bounds()).expect("render");
            let (diff, i) = worst(&cpu.px, &gpu);
            let (x, y) = (i % w as usize, i / w as usize);
            assert!(
                diff <= TOL,
                "round {round} step {step} ({} prefix hits): max diff {:.2}/255 at ({x},{y}): cpu {:?} gpu {:?}",
                stats.prefix_hits,
                diff * 255.0,
                cpu.px[i],
                gpu[i]
            );
            if step > 0 {
                assert!(stats.prefix_hits > 0, "round {round} step {step}: the edit above the background resumes from the cache: {stats:?}");
            }
        }
    }
}

#[test]
fn whole_chunk_captures_in_recycled_memory_restore_exactly() {
    let _lock = GPU_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((device, queue)) = device() else { return };
    let mut comp = Compositor::new_with_format(&device, wgpu::TextureFormat::Rgba32Float);
    whole_chunks_restore_exactly(&mut comp, &device, &queue);
}

/// The same with the priming forced on, so adapters that don't need it (WARP on CI) run its path.
#[test]
fn primed_whole_copies_restore_exactly() {
    let _lock = GPU_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((device, queue)) = device() else { return };
    let mut comp = Compositor::new_with_format(&device, wgpu::TextureFormat::Rgba32Float);
    comp.set_prime_copies(true);
    whole_chunks_restore_exactly(&mut comp, &device, &queue);
    assert!(comp.primed_copies() > 0, "whole chunk captures are primed");
    // Paged: whole copies into one-tile pages, donors and kept overlaps.
    let mut paged = comp.sibling();
    paged.set_texture_limit(256);
    let mut d = doc(1100, 700, PixelFormat::RGBA32F);
    for (i, dab) in [Rect::new(480, 320, 760, 380), Rect::new(60, 40, 120, 100), Rect::new(0, 0, 1100, 700)].into_iter().enumerate() {
        d.layers[1].surface_mut().expect("raster").fill_rect(dab, &[0.9, 0.1, 0.3, 0.7]);
        if i == 2 {
            // A duplicate shares the filled layer's tiles: its pages start as copies of them.
            let mut dup = d.layers[1].duplicate();
            dup.opacity = 0.5;
            d.layers.push(dup);
        }
        let cpu = localraster_compose::render(&d, d.bounds());
        let gpu = render_to_vec(&mut paged, &device, &queue, &d, d.bounds()).expect("paged render");
        let (diff, at) = worst(&cpu.px, &gpu);
        assert!(diff <= TOL, "paged dab {i}: max diff {:.2}/255 at {at}: cpu {:?} gpu {:?}", diff * 255.0, cpu.px[at], gpu[at]);
    }
    assert!(paged.primed_copies() > 0, "whole copies into one-tile pages and chunks are primed");
}

/// Off, nothing is primed: the counter the test above relies on counts only primed copies.
#[test]
fn unprimed_whole_copies_are_not_counted() {
    let _lock = GPU_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((device, queue)) = device() else { return };
    let mut comp = Compositor::new_with_format(&device, wgpu::TextureFormat::Rgba32Float);
    comp.set_prime_copies(false);
    // Whole 1024 px chunks, captured and restored (pixels aren't compared: on the affected
    // adapters they are what priming exists for).
    let mut d = doc(2100, 1100, PixelFormat::RGBA8);
    render_to_vec(&mut comp, &device, &queue, &d, d.bounds()).expect("render");
    d.layers[1].surface_mut().expect("raster").fill_rect(Rect::new(150, 100, 190, 140), &[0.1, 0.8, 0.3, 0.9]);
    let (_, stats) = render_to_vec_stats(&mut comp, &device, &queue, &d, d.bounds()).expect("render");
    assert!(stats.prefix_hits > 0, "{stats:?}");
    assert_eq!(comp.primed_copies(), 0);
}
