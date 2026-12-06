//! Texture-to-texture copies, and the Intel D3D12 drivers that lose part of a whole one.
//!
//! wgpu zeroes a texture lazily: before its first use, unless that use overwrites every texel
//! of the subresource (a copy covering the whole of it counts), in which case it writes nothing
//! first. On the Intel UHD Graphics 630 under D3D12 (driver 31.0.101.2140), such a whole copy into
//! a subresource nothing wrote before, when the texture lands in memory a freed texture used,
//! leaves scattered 4×4 to 8×8 blocks of that memory in place: values like 1e38 where the copy's
//! pixels belong. The same copy is exact once the subresource has been written before, D3D12
//! allows a whole copy as the first write, and WARP on the same machine copies exactly. Unprimed,
//! the lower-stack cache (`prefix.rs`) shows that garbage under every edit above the layers it
//! holds for a whole chunk.
//!
//! [`Primer::copy`] is every texture-to-texture copy the compositor (and the canvas's mip chain)
//! makes. When it is on ([`enabled`]: Intel under D3D12, or `LOCALRASTER_PRIME_COPIES=1`), a copy
//! that covers a whole subresource ([`whole`]) goes after a one-texel copy into it: if the
//! subresource is fresh, wgpu zeroes it at submit, ahead of the command buffer, so the whole copy
//! is no longer its first write; if it was written before, wgpu adds nothing and the extra texel
//! costs nothing to speak of. Like `localraster_ui_egui::texel_guard` for the Iris Xe's upload
//! bug, the other adapters copy as before.

use std::sync::atomic::{AtomicU64, Ordering};

/// PCI vendor id of Intel.
const INTEL: u32 = 0x8086;

/// The variable that forces priming on (`1`) or off (`0`) on any adapter.
pub const ENV: &str = "LOCALRASTER_PRIME_COPIES";

/// Whether whole copies on `info`'s adapter are primed: `setting` (the value of [`ENV`]) `1` or
/// `0` decides; anything else leaves the default, Intel under D3D12.
pub fn enabled(info: &wgpu::AdapterInfo, setting: Option<&str>) -> bool {
    enabled_for(info.backend, info.vendor, setting)
}

/// [`enabled`] with the setting read from the environment.
pub fn enabled_from_env(info: &wgpu::AdapterInfo) -> bool {
    enabled(info, std::env::var(ENV).ok().as_deref())
}

fn enabled_for(backend: wgpu::Backend, vendor: u32, setting: Option<&str>) -> bool {
    match setting.map(str::trim) {
        Some("1") => true,
        Some("0") => false,
        _ => backend == wgpu::Backend::Dx12 && vendor == INTEL,
    }
}

/// Whether a copy of `extent` at `origin` overwrites every texel of a single-layer subresource of
/// `level` size (the size of the destination's mip level) larger than one texel: the copies
/// [`Primer::copy`] primes. Copies into a texture with array layers are never primed (the
/// compositor and the canvas make none).
pub fn whole(level: wgpu::Extent3d, origin: wgpu::Origin3d, extent: wgpu::Extent3d) -> bool {
    level.depth_or_array_layers == 1 && origin == wgpu::Origin3d::ZERO && extent == level && u64::from(extent.width) * u64::from(extent.height) > 1
}

/// Primes whole copies when on, and counts the copies it primed.
#[derive(Debug, Default)]
pub struct Primer {
    on: bool,
    primed: AtomicU64,
}

impl Primer {
    pub fn new(on: bool) -> Self {
        Self { on, primed: AtomicU64::new(0) }
    }

    pub fn is_on(&self) -> bool {
        self.on
    }

    /// Copies this primer primed so far.
    pub fn primed(&self) -> u64 {
        self.primed.load(Ordering::Relaxed)
    }

    /// Records a copy of `extent` from `src` to `dst`; when on, a copy that covers a whole
    /// subresource of `dst` goes after a one-texel copy (module docs).
    pub fn copy(&self, encoder: &mut wgpu::CommandEncoder, src: wgpu::TexelCopyTextureInfo<'_>, dst: wgpu::TexelCopyTextureInfo<'_>, extent: wgpu::Extent3d) {
        if self.on && whole(dst.texture.size().mip_level_size(dst.mip_level, dst.texture.dimension()), dst.origin, extent) {
            encoder.copy_texture_to_texture(src, dst, wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 });
            self.primed.fetch_add(1, Ordering::Relaxed);
        }
        encoder.copy_texture_to_texture(src, dst, extent);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn e(width: u32, height: u32, layers: u32) -> wgpu::Extent3d {
        wgpu::Extent3d { width, height, depth_or_array_layers: layers }
    }

    #[test]
    fn intel_under_d3d12_by_default_and_the_variable_decides() {
        assert!(enabled_for(wgpu::Backend::Dx12, INTEL, None));
        assert!(!enabled_for(wgpu::Backend::Vulkan, INTEL, None));
        assert!(!enabled_for(wgpu::Backend::Dx12, 0x10de, None));
        // WARP (Microsoft's software adapter).
        assert!(!enabled_for(wgpu::Backend::Dx12, 0x1414, None));
        assert!(enabled_for(wgpu::Backend::Dx12, 0x1414, Some("1")));
        assert!(!enabled_for(wgpu::Backend::Dx12, INTEL, Some(" 0 ")));
        assert!(enabled_for(wgpu::Backend::Dx12, INTEL, Some("yes")));
        assert!(!enabled_for(wgpu::Backend::Metal, 0, Some("")));
    }

    #[test]
    fn only_a_copy_over_a_whole_single_layer_subresource_is_whole() {
        let z = wgpu::Origin3d::ZERO;
        assert!(whole(e(256, 256, 1), z, e(256, 256, 1)));
        // A mip level: the level's own size is what counts.
        assert!(whole(e(3, 1, 1), z, e(3, 1, 1)));
        assert!(whole(e(1, 2, 1), z, e(1, 2, 1)));
        // One texel: the priming copy itself would be the whole copy.
        assert!(!whole(e(1, 1, 1), z, e(1, 1, 1)));
        // Partial: wgpu zeroes the subresource itself.
        assert!(!whole(e(256, 256, 1), z, e(255, 256, 1)));
        assert!(!whole(e(256, 256, 1), z, e(256, 255, 1)));
        assert!(!whole(e(256, 256, 1), wgpu::Origin3d { x: 1, y: 0, z: 0 }, e(256, 256, 1)));
        assert!(!whole(e(256, 256, 1), wgpu::Origin3d { x: 0, y: 1, z: 0 }, e(256, 256, 1)));
        // Array layers are never primed.
        assert!(!whole(e(256, 256, 2), z, e(256, 256, 2)));
        assert!(!whole(e(256, 256, 2), z, e(256, 256, 1)));
    }

    #[test]
    fn mip_levels_are_judged_by_their_own_size() {
        let size = e(1791, 1083, 1);
        let level = size.mip_level_size(3, wgpu::TextureDimension::D2);
        assert_eq!(level, e(223, 135, 1));
        assert!(whole(level, wgpu::Origin3d::ZERO, level));
        assert!(!whole(size, wgpu::Origin3d::ZERO, level));
    }
}
