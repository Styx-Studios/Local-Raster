//! Which presses of a key answer a question: a dialog's default button, the unsaved-changes prompt, the options of a save.
//!
//! Three things make a key answer what nobody has read yet:
//! - egui clicks the focused widget on Enter and Space and leaves the key in the input, so the Enter on the layer bin also
//!   reached the question that click puts up, drawn later in the same pass.
//! - A key held down repeats, and `key_pressed`, `consume_key` and that click all take a repeat for a press.
//! - A system file dialog that Enter closes gives the window back with the key still down. egui forgets the keys that are
//!   down when the window loses the focus, so their next repeat arrives as a new press.
//!
//! So a question takes a key only from the pass after the one that first showed it ([`asking`]), only when it goes down
//! ([`pressed`], [`take`]), and never the one a file dialog left behind ([`begin_pass`]).

use std::collections::HashMap;

use egui::{Event, Key, Modifiers};

/// How long after the window has the keyboard back a press of Enter can still be the one that closed a file dialog, when
/// nothing said it went up. The system waits up to a second before the first repeat of a key.
const LEFT_DOWN: f64 = 1.2;

/// An Enter that may still be down from a file dialog.
#[derive(Clone, Copy, Default)]
struct FromDialog {
    /// The window lost the keyboard with a file dialog open.
    away: bool,
    /// The last sign that the key is down: the keyboard coming back, then each press.
    down_at: Option<f64>,
}

/// Start of a pass, before anything reads the keyboard. Takes out the Enter a file dialog left down and, unless somebody
/// is `typing`, the repeats of a held one: they commit no tool and run no menu item.
pub(crate) fn begin_pass(ctx: &egui::Context, file_dialog_open: bool, typing: bool) {
    let id = egui::Id::unique("answer-keys-from-dialog");
    let mut from = ctx.data(|d| d.get_temp::<FromDialog>(id)).unwrap_or_default();
    ctx.input_mut(|i| {
        let now = i.time;
        i.events.retain(|e| match e {
            Event::WindowFocused(false) => {
                from.away = file_dialog_open;
                true
            }
            Event::WindowFocused(true) => {
                from.down_at = from.away.then_some(now);
                from.away = false;
                true
            }
            Event::Key { key: Key::Enter, pressed: false, .. } => {
                from.down_at = None;
                true
            }
            Event::Key { key: Key::Enter, repeat, .. } => {
                if from.down_at.is_some_and(|at| now - at < LEFT_DOWN) {
                    from.down_at = Some(now);
                    return false;
                }
                from.down_at = None;
                typing || !repeat
            }
            _ => true,
        });
    });
    ctx.data_mut(|d| d.insert_temp(id, from));
}

/// Called right before `question` is drawn, in every pass that draws it. True when an earlier pass showed it. When none
/// did, the Enter and Space of this pass belong to whatever put it up, and nothing drawn from here on gets them. The repeats
/// of a held one click none of its buttons.
pub(crate) fn asking(ctx: &egui::Context, question: egui::Id) -> bool {
    let pass = ctx.cumulative_pass_nr();
    let seen = ctx.data_mut(|d| {
        let shown = d.get_temp_mut_or_default::<HashMap<egui::Id, u64>>(egui::Id::unique("answer-keys-shown"));
        shown.retain(|_, last| *last + 1 >= pass);
        shown.insert(question, pass).is_some_and(|last| last < pass)
    });
    // A field of several lines takes the repeats as line breaks.
    let typing = ctx.text_edit_focused();
    ctx.input_mut(|i| {
        i.events.retain(|e| !matches!(e, Event::Key { key: Key::Enter | Key::Space, pressed: true, repeat, .. } if !seen || (*repeat && !typing)));
    });
    seen
}

/// Whether Enter went down in this pass (the repeats of a held one don't count). The key stays in the input.
pub(crate) fn pressed(ctx: &egui::Context) -> bool {
    ctx.input(|i| i.events.iter().any(|e| matches!(e, Event::Key { key: Key::Enter, pressed: true, repeat: false, .. })))
}

/// Takes every press of `key` without Ctrl or Cmd out of the input, repeats included, and tells whether one of them was the
/// key going down.
pub(crate) fn take(ctx: &egui::Context, key: Key) -> bool {
    let mut went_down = false;
    ctx.input_mut(|i| {
        i.events.retain(|e| match e {
            Event::Key { key: k, pressed: true, repeat, modifiers, .. } if *k == key && modifiers.matches_logically(Modifiers::NONE) => {
                went_down |= !repeat;
                false
            }
            _ => true,
        });
    });
    went_down
}

#[cfg(test)]
mod tests;
