//! Which backends take calls on one device from several threads at once.
//!
//! wgpu lets any thread use a device, but on OpenGL every call that reaches the driver takes the one lock of the adapter's
//! context, and compiling a pipeline or waiting for a fence holds it throughout. A thread that waits for it longer than a
//! second (WGL; EGL gives it six) doesn't get an error: wgpu panics, "Could not lock adapter context", and the app ends.
//! Nor is there anything to gain, as only one thread at a time gets to compile.
//!
//! So on OpenGL a device belongs to the thread that draws the window. Whatever would use it from another one asks [`many`]
//! first and stays on that thread, or on the CPU.

use super::fx;

/// Whether several threads may use one device of `backend` at once.
pub fn many(backend: wgpu::Backend) -> bool {
    backend != wgpu::Backend::Gl
}

/// `f` over `items`, in order: spread over threads where the device of `backend` can be shared, else one after the other on
/// the thread that calls. For work that uses the device; what only computes takes `fx::par_map`.
pub(crate) fn map<T: Send, R: Send>(backend: wgpu::Backend, items: Vec<T>, f: impl Fn(T) -> R + Sync + Send) -> Vec<R> {
    if many(backend) { fx::par_map(items, f) } else { items.into_iter().map(f).collect() }
}

#[cfg(test)]
mod tests {
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::thread;
    use std::time::Duration;

    use super::*;

    /// How many of the items ran at the same time at most, and whether all ran on the calling thread.
    fn run(backend: wgpu::Backend) -> (usize, bool) {
        // A pool of its own: a machine with one core has threads to spread over too.
        let pool = rayon::ThreadPoolBuilder::new().num_threads(4).build().unwrap();
        pool.install(|| {
            let (now, most) = (AtomicUsize::new(0), AtomicUsize::new(0));
            let here = thread::current().id();
            let out = map(backend, (0..16).collect(), |i: usize| {
                most.fetch_max(now.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
                thread::sleep(Duration::from_millis(5));
                now.fetch_sub(1, Ordering::SeqCst);
                (i, thread::current().id())
            });
            assert!(out.iter().map(|(i, _)| *i).eq(0..16), "{backend:?}: in order");
            (most.into_inner(), out.iter().all(|(_, id)| *id == here))
        })
    }

    /// OpenGL compiles the pipelines one at a time, on the thread that asks: a second thread would panic after a second of
    /// waiting for the context. The others compile them in parallel (#6419).
    #[test]
    fn only_opengl_keeps_the_device_on_one_thread() {
        assert_eq!(run(wgpu::Backend::Gl), (1, true));
        for backend in [wgpu::Backend::Dx12, wgpu::Backend::Vulkan, wgpu::Backend::Metal] {
            let (at_once, here) = run(backend);
            assert!(at_once > 1 && !here, "{backend:?}: {at_once} at once");
        }
    }

    /// The files that know both a device and threads, and why no second thread uses the device on OpenGL.
    const BOTH: &[(&str, &str)] = &[
        ("apps/localraster/src/main.rs", "a sleep"),
        ("crates/gpu/src/convert.rs", "converts tiles, and uploads them on the calling thread"),
        ("crates/gpu/src/setup.rs", "`map`"),
        ("crates/gpu/src/threads.rs", "the rule"),
        ("crates/ui-egui/src/canvas/gpu_canvas/budget.rs", "waits for a child process"),
        ("crates/ui-egui/src/dialogs/camera_raw_gpu.rs", "asks `many`"),
    ];

    fn sources(dir: &Path, out: &mut Vec<PathBuf>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                sources(&path, out);
            } else if path.extension().is_some_and(|e| e == "rs") {
                out.push(path);
            }
        }
    }

    #[test]
    fn whoever_has_a_device_and_threads_is_known() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut files = Vec::new();
        for dir in ["apps/localraster/src", "crates/gpu/src", "crates/ui-egui/src"] {
            sources(&root.join(dir), &mut files);
        }
        let mut found: Vec<String> = files
            .iter()
            .filter_map(|path| {
                let name = path.strip_prefix(&root).unwrap().to_string_lossy().replace('\\', "/");
                let text = std::fs::read_to_string(path).unwrap();
                let text = text.split("#[cfg(test)]\nmod ").next().unwrap_or_default();
                let device = ["wgpu::Device", ".device", "wgpu::Backend"].iter().any(|d| text.contains(d));
                let threads = ["thread::", "rayon", "par_map", "threads::"].iter().any(|t| text.contains(t));
                (device && threads && !name.contains("test")).then_some(name)
            })
            .collect();
        found.sort();
        let known: Vec<&str> = BOTH.iter().map(|(file, _)| *file).collect();
        assert_eq!(found, known, "a thread that uses the device asks `threads::many` first; then the file goes in the list");
    }
}
