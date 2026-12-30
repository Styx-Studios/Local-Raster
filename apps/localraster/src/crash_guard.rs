//! Last-resort crash guard (AGENTS.md, Never crash).
//!
//! Code must return errors, never panic. This is the safety net for a panic that escapes anyway:
//! the hook logs it, and [`guard`] turns a panic during file import/export into an error the UI
//! shows, so the open documents stay in place. Commands get the same treatment in
//! `Session::execute`.
//!
//! Any other panic on the window's thread ends the app, wherever it comes from: a widget, egui, or wgpu, which panics when
//! the graphics device is lost between the frame's check of it and the presentation. [`rescued`] runs the window and, on
//! such a panic, writes a recovery copy of every document with changes that are not on the disk before it lets the panic go
//! on; the next start brings them back. A second panic while the first one unwinds, or one that reaches a callback of the
//! system, ends the process before that: the hook writes the copies then ([`install_hook`]).
//!
//! It takes up to [`RESCUE_LIMIT`]. A panic inside it is logged and goes no further, and the copy that was on
//! the disk before stays until the new one is complete.
//!
//! Still lost: what is not in the document yet (the stroke being drawn, an open dialog, a transform, waiting Remove
//! strokes), a copy that is not done within the limit, and everything since the last Autosave when no panic runs on the
//! window's thread: an abort, a stack overflow, memory that ran out, a fault inside a driver, a process ended from outside,
//! or a second panic inside the app's own code while the first one unwinds through it. A panic on another thread does not
//! end the app, so it needs no copy.

use std::cell::RefCell;
use std::panic::{AssertUnwindSafe, PanicHookInfo, catch_unwind, resume_unwind};
use std::time::Duration;

use localraster_ui_egui::rescue::Kept;

/// How long the copies are waited for. The window is gone by then, and a start of the app in the meantime waits for this
/// one or opens on its own (`single_instance`).
const RESCUE_LIMIT: Duration = Duration::from_secs(30);

thread_local! {
    /// The app of the window this thread runs, for the hook.
    static WINDOW: RefCell<Option<Kept>> = const { RefCell::new(None) };
}

/// Log every panic (with its location) before the default hook prints it.
///
/// It is also the last code to run when a destructor panics while a panic unwinds: Windows ends the process right after it,
/// and says nothing first. So a panic on the window's thread that is not the first one writes the copies here. Where the app
/// itself is what panics there is nothing to write from, and `Kept::copy` leaves it alone.
pub fn install_hook() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        log::error!("Local Raster internal error: {info}");
        default(info);
        if let Ok(Some(kept)) = WINDOW.try_with(|window| window.try_borrow().ok()?.clone()) {
            let again = kept.panics();
            if again || ends_the_process(info) {
                report(kept.copy(RESCUE_LIMIT));
            }
        }
    }));
}

/// Whether the process is aborted as soon as the hook returns, though this may be the first panic. Only the text of the panic says it (`core::panicking`:
/// `panic_in_cleanup` and `panic_cannot_unwind`); `a_panic_that_cannot_unwind_leaves_a_copy` fails if a toolchain changes it.
fn ends_the_process(info: &PanicHookInfo<'_>) -> bool {
    matches!(info.payload_as_str(), Some("panic in a destructor during cleanup" | "panic in a function that cannot unwind"))
}

/// Runs the window, `open`, whose app is held in `kept`. A panic that ends it goes on once the documents are safe.
pub fn rescued<T>(kept: &Kept, open: impl FnOnce() -> T) -> T {
    WINDOW.set(Some(kept.clone()));
    let ended = catch_unwind(AssertUnwindSafe(open));
    WINDOW.set(None);
    ended.unwrap_or_else(|panic| {
        if catch_unwind(AssertUnwindSafe(|| report(kept.rescue(RESCUE_LIMIT)))).is_err() {
            log::error!("writing the recovery copies failed with an internal error (logged); the copies from before are unchanged");
        }
        resume_unwind(panic)
    })
}

fn report(left: Option<usize>) {
    match left {
        None => {}
        Some(0) => log::error!("after the internal error: every unsaved change has a recovery copy"),
        Some(left) => log::error!("after the internal error: {left} documents with unsaved changes were left without a recovery copy"),
    }
}

/// Run `f`; a panic inside it becomes an `Err` naming `what`.
pub fn guard<T>(what: &str, f: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(f)).unwrap_or_else(|_| Err(format!("{what} failed with an internal error (logged); your open documents are unchanged")))
}

#[cfg(test)]
#[path = "crash_guard_tests.rs"]
mod tests;
