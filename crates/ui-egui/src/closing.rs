//! What a close would lose, and what is written when there is no time to ask.
//!
//! An update closes the app through the normal path, whose question covers the documents alone, so it waits while anything
//! else would go too ([`LocalRasterApp::holds_open_work`]).

use std::time::Instant;

use craft_update::updater::{Action, Updater};

use crate::LocalRasterApp;

impl LocalRasterApp {
    /// The update card for this frame (`show` is [`Updater::show_if`]). Returns the page it asks to open, if any.
    pub(crate) fn update_step(&mut self, ctx: &egui::Context, show: impl FnOnce(&mut Updater, &egui::Context, bool) -> Action) -> Option<String> {
        let mut updater = self.updates_rt.updater.take()?;
        let was_open = updater.prompt_open();
        updater.tick(ctx);
        let can_close = !self.holds_open_work(ctx, Instant::now());
        let mut page = None;
        match show(&mut updater, ctx, can_close) {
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

    pub(crate) fn holds_open_work(&mut self, _ctx: &egui::Context, _now: Instant) -> bool {
        self.has_unsaved_work()
    }
}

#[cfg(test)]
#[path = "closing_tests.rs"]
mod tests;
