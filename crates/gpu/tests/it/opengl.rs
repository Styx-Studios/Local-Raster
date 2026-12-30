//! OpenGL, whose driver only one thread may use (`localraster_gpu::threads`). By hand, as it needs a real OpenGL driver and
//! compiles every pipeline: `cargo test -p localraster-gpu --test it opengl -- --ignored --nocapture`.

use std::time::Instant;

use localraster_gpu::Compositor;

use crate::parity;

/// An OpenGL device, and the format the app would accumulate in there.
fn opengl() -> (wgpu::Device, wgpu::Queue, wgpu::TextureFormat) {
    let mut desc = wgpu::InstanceDescriptor::new_without_display_handle();
    desc.backends = wgpu::Backends::GL;
    let adapter = pollster::block_on(wgpu::Instance::new(desc).request_adapter(&wgpu::RequestAdapterOptions::default())).expect("an OpenGL adapter");
    let info = adapter.get_info();
    let format = Compositor::preferred_acc_format(&adapter);
    eprintln!("{} ({}, {}), {format:?}", info.name, info.driver, info.driver_info);
    let desc = wgpu::DeviceDescriptor { required_limits: adapter.limits(), ..Default::default() };
    let (device, queue) = pollster::block_on(adapter.request_device(&desc)).expect("a device");
    (device, queue, format)
}

/// Compiling the pipelines from several threads ended the app here: "Could not lock adapter context". On one it works, and
/// this prints what it takes and which documents come out unlike on the CPU: why the app composites on the CPU on OpenGL
/// (`no_compositor_on` in `ui-egui`). An Intel UHD 630 took 3.6 to 3.7 seconds, and drew 6 of 77 wrong.
#[test]
#[ignore = "needs an OpenGL driver"]
fn what_the_compositor_does_on_opengl() {
    let lock = crate::GPU_LOCK.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let (device, queue, format) = opengl();
    let build = |round: &str| {
        let start = Instant::now();
        let comp = Compositor::try_new_with_format(&device, format).expect("the pipelines");
        eprintln!("{round}: pipelines in {:.0} ms", start.elapsed().as_secs_f64() * 1000.0);
        comp
    };
    drop(build("first"));
    let comp = build("again");
    let (checked, wrong) = parity::unlike_the_cpu(&mut parity::Gpu::new(device, queue, comp, lock), 0);
    eprintln!("{} of {checked} documents differ from the CPU:\n{}", wrong.len(), wrong.join("\n"));
}
