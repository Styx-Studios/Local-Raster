//! What a panic on the window's thread leaves behind.
//!
//! eframe owns the app and drops it as the panic unwinds, the documents with it. wgpu panics when the graphics device is
//! lost after [`gpu_status::check_window`](crate::gpu_status::check_window) looked at it and before the frame is presented,
//! so no check of ours can keep that panic from happening. [`Kept`] holds the app instead: what eframe owns only points at
//! it, and after the panic it is still there, whole, for [`Kept::rescue`] to write the recovery copies. A frame costs
//! nothing for it: no document is copied or looked at.
//!
//! The documents are whole wherever the panic came from: an edit changes a copy of the document and puts it in place when
//! it is done (`Session::edit`), and the bytes of a copy already on the disk are only replaced once the new one is complete.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use crate::LocalRasterApp;

/// How many times a copy that the disk refuses is asked for.
const TRIES: u32 = 3;

/// Between those times.
const RETRY: Duration = Duration::from_secs(1);

/// The app, held where a panic can't take it. A clone holds the same app.
#[derive(Clone, Default)]
pub struct Kept(Rc<Held>);

#[derive(Default)]
struct Held {
    app: RefCell<Option<LocalRasterApp>>,
    /// Whether a panic started since the window last called the app.
    panicked: Cell<bool>,
    /// Until when copies are waited for, once a panic asked for them: a second one that asks again gets no more time.
    deadline: Cell<Option<Instant>>,
}

impl Kept {
    /// Takes `app` in; what comes back is the app for eframe, which ends `app` when it is dropped, except by a panic.
    pub fn hold(&self, app: LocalRasterApp) -> Box<dyn eframe::App> {
        *self.0.app.borrow_mut() = Some(app);
        Box::new(Shell(self.clone()))
    }

    /// Notes that a panic starts on the window's thread. Whether another one was already on its way, or was caught since the
    /// window last called the app: nobody can tell those two apart from here.
    pub fn panics(&self) -> bool {
        self.0.panicked.replace(true)
    }

    /// Writes a recovery copy of every document with changes that are not on the disk, whatever the Autosave preference, and
    /// waits for the copies up to `limit`, counted from the first time they are asked for. Returns how many documents were left without one; `None` when there is no app to
    /// save: it was not made yet, ended already, or is what is running. Nothing is written without unsaved changes.
    ///
    /// The app stays where it is, for a panic that may not be the end.
    pub fn copy(&self, limit: Duration) -> Option<usize> {
        self.0.app.try_borrow_mut().ok()?.as_mut().map(|app| copies(app, self.deadline(limit)))
    }

    /// [`Kept::copy`] when the window is gone. Only once: the app is not used again, nor dropped, since dropping what it has
    /// on a lost device can panic.
    pub fn rescue(&self, limit: Duration) -> Option<usize> {
        let app = self.0.app.try_borrow_mut().ok()?.take()?;
        let mut app = std::mem::ManuallyDrop::new(app);
        let left = copies(&mut app, self.deadline(limit));
        // After the copies, so that nothing here costs one, and not while a panic unwinds: wgpu may hold the lock this asks for.
        if !std::thread::panicking() {
            crate::gpu_status::log_after_panic(&app);
        }
        Some(left)
    }

    fn deadline(&self, limit: Duration) -> Instant {
        let until = self.0.deadline.get().unwrap_or_else(|| Instant::now() + limit);
        self.0.deadline.set(Some(until));
        until
    }

    fn with<R>(&self, f: impl FnOnce(&mut LocalRasterApp) -> R) -> Option<R> {
        self.0.panicked.set(false);
        self.0.deadline.set(None);
        let Ok(mut app) = self.0.app.try_borrow_mut() else {
            log::error!("the window called the app while it was running: the call was left out");
            return None;
        };
        app.as_mut().map(f)
    }
}

/// Asks for the copies until all are written, [`TRIES`] times at most and never past `deadline`. How many are missing.
fn copies(app: &mut LocalRasterApp, deadline: Instant) -> usize {
    let mut left = crate::prefs_ui::write_recovery_copies(app, deadline);
    for _ in 1..TRIES {
        if left == 0 || Instant::now() + RETRY >= deadline {
            break;
        }
        std::thread::sleep(RETRY);
        left = crate::prefs_ui::write_recovery_copies(app, deadline);
    }
    left
}

/// What eframe owns: every call goes to the app in [`Kept`]. A test compares the list with the trait's.
struct Shell(Kept);

impl eframe::App for Shell {
    fn logic(&mut self, ctx: &egui::Context, frame: &mut eframe::Frame) {
        self.0.with(|app| app.logic(ctx, frame));
    }

    fn ui(&mut self, ui: &mut egui::Ui, frame: &mut eframe::Frame) {
        self.0.with(|app| app.ui(ui, frame));
    }

    fn on_viewport_open_failed(&mut self, failure: &eframe::ViewportOpenFailure) {
        self.0.with(|app| app.on_viewport_open_failed(failure));
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.0.with(|app| app.save(storage));
    }

    fn on_session_end(&mut self, ending: &eframe::SessionEnding) {
        self.0.with(|app| app.on_session_end(ending));
    }

    fn on_exit(&mut self) {
        self.0.with(eframe::App::on_exit);
    }

    fn auto_save_interval(&self) -> Duration {
        self.0.with(|app| app.auto_save_interval()).unwrap_or(Duration::from_secs(30))
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        self.0.with(|app| app.clear_color(visuals)).unwrap_or_default()
    }

    fn persist_egui_memory(&self) -> bool {
        self.0.with(|app| app.persist_egui_memory()).unwrap_or(true)
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw_input: &mut egui::RawInput) {
        self.0.with(|app| app.raw_input_hook(ctx, raw_input));
    }
}

impl Drop for Shell {
    fn drop(&mut self) {
        // The window closed: the app ends where it always did, before the window does.
        if !std::thread::panicking() {
            let app = self.0.0.app.try_borrow_mut().ok().and_then(|mut app| app.take());
            drop(app);
        }
    }
}

#[cfg(test)]
#[path = "rescue_tests.rs"]
mod tests;
