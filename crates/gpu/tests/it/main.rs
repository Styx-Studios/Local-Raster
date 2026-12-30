//! The crate's integration tests, linked into one test binary.

/// Concurrent wgpu instances in one process segfault on some drivers (RADV), so every test that
/// creates a device takes this lock and holds it until the device is dropped.
static GPU_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// The default adapter of the backends `WGPU_BACKEND` picks (`wgpu::Instance::default()` ignores
/// it, and on Intel the Vulkan driver crashes the process: `localraster_testkit::gpu`), and a
/// device on it; `None` (the test skips) when there is none.
fn device() -> Option<(wgpu::Adapter, wgpu::Device, wgpu::Queue)> {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
    let Ok(adapter) = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions::default())) else {
        eprintln!("skipping: no adapter");
        return None;
    };
    let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).ok()?;
    Some((adapter, device, queue))
}

mod camera_raw;
mod device_loss;
mod opengl;
mod parity;
mod pipeline_errors;
mod published;
mod timing;
mod uniform_limits;
mod vector_mask;
mod whole_copies;
