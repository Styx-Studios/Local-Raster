//! Texture-to-texture copies, and the Intel D3D12 drivers that lose part of a whole one.
//!
//! wgpu zeroes a texture lazily: before its first use, unless that use overwrites every texel
//! (a copy covering the whole texture counts), in which case it writes nothing first. On the
//! Intel UHD Graphics 630 under D3D12 (driver 31.0.101.2140), such a whole copy into a texture
//! nothing wrote before, when the texture lands in memory a freed texture used, leaves scattered
//! 4×4 to 8×8 blocks of that memory in place: values like 1e38 where the copy's pixels belong.
//! The same copy is exact once the texture has been written to before, and D3D12 allows a whole
//! copy as the first write; WARP on the same machine copies exactly. It showed as garbage under
//! every edit above the layers the lower-stack cache (`prefix.rs`) held for a whole chunk.
//!
//! [`copy`] is every texture-to-texture copy the compositor makes. On an affected adapter
//! ([`affected`]) it copies one texel first when the copy covers the whole destination: if the
//! texture is fresh, wgpu then zeroes it before that partial copy, so the whole copy is no longer
//! its first write; if it was written before, wgpu adds nothing and the extra texel costs nothing
//! to speak of. Like `localraster_ui_egui::texel_guard` for the Iris Xe's upload bug, the rest of
//! the adapters copy as before.

/// PCI vendor id of Intel.
const INTEL: u32 = 0x8086;

/// Whether whole copies on `info`'s adapter need a texel copied first (Intel under D3D12).
pub(crate) fn affected(info: &wgpu::AdapterInfo) -> bool {
    affected_by(info.backend, info.vendor)
}

fn affected_by(backend: wgpu::Backend, vendor: u32) -> bool {
    backend == wgpu::Backend::Dx12 && vendor == INTEL
}

/// Whether a copy of `extent` to `dst` overwrites every texel of a single-level, single-layer
/// destination larger than one texel (the copies [`copy`] primes).
fn whole(dst: &wgpu::TexelCopyTextureInfo<'_>, extent: wgpu::Extent3d) -> bool {
    let size = dst.texture.size();
    dst.mip_level == 0
        && dst.origin == wgpu::Origin3d::ZERO
        && extent.width == size.width
        && extent.height == size.height
        && extent.depth_or_array_layers == size.depth_or_array_layers
        && extent.width.saturating_mul(extent.height) > 1
}

/// Records a copy of `extent` from `src` to `dst`; with `prime` (an [`affected`] adapter), a copy
/// that covers the whole of `dst` goes after a one-texel copy (module docs).
pub(crate) fn copy(
    encoder: &mut wgpu::CommandEncoder,
    src: wgpu::TexelCopyTextureInfo<'_>,
    dst: wgpu::TexelCopyTextureInfo<'_>,
    extent: wgpu::Extent3d,
    prime: bool,
) {
    if prime && whole(&dst, extent) {
        encoder.copy_texture_to_texture(src, dst, wgpu::Extent3d { width: 1, height: 1, depth_or_array_layers: 1 });
    }
    encoder.copy_texture_to_texture(src, dst, extent);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_intel_under_d3d12_is_affected() {
        assert!(affected_by(wgpu::Backend::Dx12, INTEL));
        assert!(!affected_by(wgpu::Backend::Vulkan, INTEL));
        assert!(!affected_by(wgpu::Backend::Dx12, 0x10de));
        // WARP (Microsoft's software adapter).
        assert!(!affected_by(wgpu::Backend::Dx12, 0x1414));
    }
}
