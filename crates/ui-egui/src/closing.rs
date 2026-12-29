//! What a close would lose, and what is written when there is no time to ask.
//!
//! An update closes the app through the normal path, whose question covers the documents alone, so it waits while anything
//! else would go too ([`LocalRasterApp::open_work`]). The end of the Windows session asks nothing at all: what can be
//! written then is written ([`LocalRasterApp::save_for_session_end`]).

use std::time::{Duration, Instant};

use craft_update::updater::{Action, Updater};

use crate::LocalRasterApp;
use crate::state::DialogKind;

/// How long background work that reports nothing new still holds an update. It should end by itself; a printer driver or a
/// network folder that never answers must not hold every update from then on.
const STUCK: Duration = Duration::from_secs(10 * 60);

/// How long one phase of the end of the session may take before it stops waiting for the recovery copies, the writing of the
/// preferences included. There are two phases and the system gives about five seconds for everything; a copy that takes
/// longer goes on being written for as long as the process lives.
const SESSION_END_WAIT: Duration = Duration::from_millis(1500);

/// The background work as it was last seen, and since when it has said the same.
#[derive(Default)]
pub(crate) struct Progress(Option<(String, Instant)>);

impl Progress {
    /// Takes what the work says at `now`; whether it is still worth waiting for.
    fn moving(&mut self, says: String, now: Instant) -> bool {
        if says.is_empty() {
            self.0 = None;
            return false;
        }
        match &self.0 {
            Some((last, since)) if *last == says => now.saturating_duration_since(*since) < STUCK,
            _ => {
                self.0 = Some((says, now));
                true
            }
        }
    }
}

/// Whether a dialog of this kind holds what the person set or typed.
fn holds(kind: DialogKind) -> bool {
    match kind {
        DialogKind::NewDocument | DialogKind::Command | DialogKind::LayerStyle => true,
        DialogKind::About | DialogKind::Error => false,
    }
}

impl LocalRasterApp {
    /// The update card for this frame (`show` is [`Updater::show_unless`]). Returns the page it asks to open, if any.
    pub(crate) fn update_step(&mut self, ctx: &egui::Context, show: impl FnOnce(&mut Updater, &egui::Context, Option<&str>) -> Action) -> Option<String> {
        let mut updater = self.updates_rt.updater.take()?;
        let was_open = updater.prompt_open();
        updater.tick(ctx);
        let held_by = self.open_work(ctx, Instant::now());
        let mut page = None;
        match show(&mut updater, ctx, held_by) {
            Action::None => {}
            Action::OpenUrl(url) => page = Some(url),
            // The guarded close path asks about unsaved work and waits for saves; the restart helper
            // relaunches once the process exits.
            Action::Close => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
        }
        if was_open && !updater.prompt_open() {
            self.ui.updates_open = false;
        }
        self.updates_rt.updater = Some(updater);
        page
    }

    /// What the person started that closing the app now would lose, in the words the update's card refuses with: what to do
    /// about it, the nearest to them first. `None`: nothing. Each line ends by itself in a bounded time or is on the screen
    /// for the person to end: what can stay for good out of sight is not here, or an update would never install and nobody
    /// would know why. What a close loses all the same is in `AGENTS.md`.
    pub(crate) fn open_work(&mut self, ctx: &egui::Context, now: Instant) -> Option<&'static str> {
        let says = self.background_work();
        let working = self.closing_progress.moving(says, now);
        // A stroke, a drag or a slider; a name being typed in a panel, which the click on the card ends.
        let hands = ctx.input(|i| i.pointer.any_down()) || ctx.text_edit_focused();
        if self.asking() || self.editing_in_a_dialog() {
            Some(tl!("Answer or close the open dialog first; the update restarts the app."))
        } else if hands || self.editing_on_the_canvas() {
            Some(tl!("Finish or cancel what you are drawing or typing first; the update restarts the app."))
        } else if self.has_unsaved_work() || self.strokes_wait_elsewhere() {
            Some(tl!("Save or close your documents first; the update restarts the app."))
        } else if working {
            Some(tl!("Wait for the work in progress to finish first; the update restarts the app."))
        } else {
            None
        }
    }

    /// A question of the app or of the system waits for its answer, or for the file behind it.
    fn asking(&self) -> bool {
        self.discard.is_some()
            || self.file_dialog_open()
            || self.save_options_open()
            || !self.held_opens.is_empty()
            || self.held_preset_import.is_some()
            || self.pending_raw_open.is_some()
            || self.pending_after_prompt.is_some()
            || self.smart_svg.modal_open()
    }

    fn editing_in_a_dialog(&self) -> bool {
        self.ui.dialogs.iter().any(|dialog| holds(dialog.kind))
            || self.ui.layers_panel_dialog.is_some()
            || self.ui.analysis.dialog.is_some()
            || self.ui.shell.dialog.is_some()
            || self.ui.type_panels.spell.is_some()
            || self.camera_raw.is_some()
            || self.wide_angle.is_some()
            // Liquify, Content-Aware Fill, Select and Mask, the warps, Vanishing Point: they end with their document's turn.
            || self.distort.active()
            || self.distort.gallery.is_some()
    }

    /// What is drawn over the document in front and is not in it yet. Each ends when another tool comes, and with another
    /// document it ends too or, for the Remove strokes, waits out of sight ([`Self::strokes_wait_elsewhere`]).
    fn editing_on_the_canvas(&self) -> bool {
        self.ui.transform.is_some()
            || self.ui.type_transform.is_some()
            || self.ui.cam_transform.is_some()
            || self.ui.symmetry_transform.is_some()
            || !self.drop_places.is_empty()
            || self.ui.text_edit.is_some()
            || self.ui.pen.is_some()
            // Drawn with "Remove after each stroke" off: they wait for Enter.
            || !self.remove_pending.is_empty()
            || !self.ui.polygon.is_empty()
            || self.ui.magnetic.active()
            || crate::crop_ui::pending(self)
            || crate::perspective_crop_ui::pending(self)
    }

    /// Remove strokes that wait on a document that isn't in front: closing asks about it.
    fn strokes_wait_elsewhere(&self) -> bool {
        self.session.documents().iter().any(|d| crate::retouch_ui::remove_waits_for_enter(self, d.doc.id))
    }

    /// What the work on other threads says of itself, empty when there is none.
    fn background_work(&self) -> String {
        use std::fmt::Write as _;
        let mut says = String::new();
        // Filters, opens, saves, prints: writing to a `String` can't fail.
        for job in self.session.jobs() {
            let _ = write!(says, "{:?} {} {};", job.id, job.progress, job.message);
        }
        if !self.raw_redevelop.is_empty() {
            let _ = write!(says, "raw {};", self.raw_redevelop.len());
        }
        says
    }

    /// The session ends and nobody will answer a question: the changed documents go to crash recovery and the preferences
    /// to their file. Runs inside the system's message: no dialog, and no wait without an end. The copies are written with
    /// Autosave off too: that preference turns the timer off, and here the work would be lost with no question asked.
    pub(crate) fn save_for_session_end(&mut self) {
        let deadline = Instant::now() + SESSION_END_WAIT;
        // The copies are written on their own threads while the preferences are.
        crate::prefs_ui::queue_recovery_copies(self);
        if let Err(e) = crate::tool_memory::save_on_session_end(self) {
            log::warn!("Preferences: could not save them at the end of the session: {e}");
        }
        crate::prefs_ui::discard_owed_copies(self, false);
        let left = crate::prefs_ui::wait_for_recovery_copies(self, deadline);
        if left > 0 {
            log::warn!("the session ends with {left} recovery copies still being written");
        }
    }
}

#[cfg(test)]
#[path = "closing_tests.rs"]
mod tests;
