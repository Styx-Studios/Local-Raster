//! The compositor with its shaders compiled as in a release build of the app. wgpu asks FXC (D3D12) not to optimize when the
//! program was built with debug assertions (`InstanceFlags::DEBUG`), which is how every other test here compiles them: a
//! shader that FXC refuses only when it optimizes (X3507) passed them all, and the app drew on the CPU.

use std::time::Instant;

use localraster_gpu::{CameraRawDevelop, Compositor};

use crate::{GPU_LOCK, parity, whole_copies};

/// The compositor on D3D12, and how long it took to compile. `None` (the test skips) outside Windows: the other backends
/// compile the shaders the same way in every build. Windows always has an adapter for it (WARP), so there it never skips.
fn published() -> Option<(wgpu::Device, wgpu::Queue, Compositor)> {
    if !cfg!(windows) {
        eprintln!("skipping: D3D12 is only on Windows");
        return None;
    }
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle_from_env();
    desc.flags.remove(wgpu::InstanceFlags::DEBUG);
    // Not the default, which is Vulkan where there is one.
    desc.backends = wgpu::Backends::DX12;
    let adapter = pollster::block_on(wgpu::Instance::new(desc).request_adapter(&wgpu::RequestAdapterOptions::default())).expect("a D3D12 adapter");
    let info = adapter.get_info();
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("a device");
    let start = Instant::now();
    let comp = Compositor::try_new_with_format(&device, wgpu::TextureFormat::Rgba32Float).unwrap_or_else(|e| panic!("{e}"));
    eprintln!("{} ({}): pipelines in {:.0} ms", info.name, info.driver, start.elapsed().as_secs_f64() * 1000.0);
    Some((device, queue, comp))
}

#[test]
fn shaders_compiled_as_in_a_release_build_draw_as_the_cpu() {
    let lock = GPU_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((device, queue, mut comp)) = published() else { return };
    if let Err(e) = CameraRawDevelop::new(&device) {
        panic!("{e}");
    }
    whole_copies::whole_chunks_restore_exactly(&mut comp, &device, &queue);
    let (checked, wrong) = parity::unlike_the_cpu(&mut parity::Gpu::new(device, queue, comp, lock), 0);
    assert!(wrong.is_empty(), "{} of {checked} differ from the CPU:\n{}", wrong.len(), wrong.join("\n"));
}

/// Paints three times on each of those documents, and prints which come out unlike on the CPU: why the app composites on the
/// CPU on D3D12 (`no_compositor_on` in `ui-egui`). On an Intel UHD 630, and on WARP, with the shaders optimized
/// or not and with nothing cached: one pixel of "outer glow dissolve" (up to 82.62/255), one of "drop shadow dissolve"
/// (5.02/255) and three of "bevel inner chisel hard" (2.02/255).
#[test]
#[ignore = "measures a difference that is known"]
fn what_strokes_do_to_layer_effects() {
    let lock = GPU_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let Some((device, queue, comp)) = published() else { return };
    let (checked, wrong) = parity::unlike_the_cpu(&mut parity::Gpu::new(device, queue, comp, lock), 3);
    eprintln!("{checked} documents, {} differences from the CPU:\n{}", wrong.len(), wrong.join("\n"));
}
