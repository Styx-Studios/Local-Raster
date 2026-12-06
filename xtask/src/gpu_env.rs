//! The wgpu backend the test steps run with.
//!
//! On Windows, wgpu's default instance includes Vulkan, and the Intel Vulkan driver (`igvk64.dll`)
//! crashes a process that so much as creates an instance with Vulkan in it (#4; see
//! `crates/testkit/src/gpu.rs`). The app leaves Vulkan out on Intel by itself; the tests read
//! `WGPU_BACKEND` instead, so the test steps set it to `dx12` on Windows unless it is already set.
//! The GitHub Windows runners run DX12 already (WARP: they have no GPU, and no Vulkan driver), and
//! Linux and macOS are left alone.

use std::ffi::OsString;
use std::process::Command;
use std::sync::Once;

/// The `WGPU_BACKEND` the test steps add: `dx12` on Windows when the variable is unset or blank
/// (wgpu reads a blank value as no backend at all, and every GPU test would skip).
fn default_backend(windows: bool, current: Option<OsString>) -> Option<&'static str> {
    (windows && current.is_none_or(|v| v.to_string_lossy().trim().is_empty())).then_some("dx12")
}

/// Adds the default `WGPU_BACKEND` to a test command, saying so once per xtask run.
pub fn apply(cmd: &mut Command) {
    let Some(backend) = default_backend(cfg!(windows), std::env::var_os("WGPU_BACKEND")) else { return };
    static NOTE: Once = Once::new();
    NOTE.call_once(|| {
        eprintln!(
            "note: WGPU_BACKEND is unset or blank; running the tests with WGPU_BACKEND={backend} (the Intel Vulkan driver crashes test processes; set it to override)"
        );
    });
    cmd.env("WGPU_BACKEND", backend);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn windows_without_a_backend_runs_on_dx12() {
        assert_eq!(default_backend(true, None), Some("dx12"));
    }

    #[test]
    fn a_backend_already_chosen_is_kept() {
        assert_eq!(default_backend(true, Some("vulkan".into())), None);
    }

    #[test]
    fn a_blank_backend_counts_as_unset() {
        assert_eq!(default_backend(true, Some("".into())), Some("dx12"));
        assert_eq!(default_backend(true, Some("  ".into())), Some("dx12"));
    }

    #[test]
    fn other_platforms_are_left_alone() {
        assert_eq!(default_backend(false, None), None);
        assert_eq!(default_backend(false, Some("gl".into())), None);
    }
}
