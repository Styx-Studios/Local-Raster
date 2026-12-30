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
//!
//! Esc is the same the other way round: what it closes is gone at once, and its repeats went on to what was behind, a notice,
//! full screen, the selection. One press closes one thing, so [`begin_pass`] takes every repeat of it out.
//!
//! Questions pile up too: "Save changes?" over a dialog, an error over that. Each is drawn by its own code and egui keeps
//! no key from the ones behind, so [`asking`] tells each one whether it is the one on top.

use std::collections::HashMap;

use egui::{Event, Key, Modifiers};

/// How long after the window has the keyboard back a press of Enter or Esc can still be the one that closed a file dialog,
/// when nothing said it went up. The system waits up to a second before the first repeat of a key.
///
/// One that is really pressed in that time is lost, and has to be pressed again: nothing tells it from the repeat. That
/// costs a second press; taking the repeat for one would answer, unread, whatever the file dialog left on the screen.
const LEFT_DOWN: f64 = 1.2;

/// An Enter or an Esc that may still be down from a file dialog, or from another window that those keys close.
#[derive(Clone, Copy, Default)]
struct FromDialog {
    /// The window lost the keyboard with that window open.
    away: bool,
    /// The last sign that each key is down, Enter and Esc: the keyboard coming back, then each press.
    down_at: [Option<f64>; 2],
}

/// Start of a pass, before anything reads the keyboard. Takes out the Enter or Esc that a file dialog, or another window that
/// those keys close, left down (`window_open`: there is one), the repeats of a held Esc and, unless somebody is `typing`,
/// the ones of a held Enter: they commit no tool and run no menu item.
pub(crate) fn begin_pass(ctx: &egui::Context, window_open: bool, typing: bool) {
    let id = egui::Id::unique("answer-keys-from-dialog");
    let mut from = ctx.data(|d| d.get_temp::<FromDialog>(id)).unwrap_or_default();
    ctx.input_mut(|i| {
        let now = i.time;
        i.events.retain(|e| match e {
            Event::WindowFocused(false) => {
                from.away = window_open;
                true
            }
            Event::WindowFocused(true) => {
                from.down_at = [from.away.then_some(now); 2];
                from.away = false;
                true
            }
            Event::Key { key: key @ (Key::Enter | Key::Escape), pressed, repeat, .. } => {
                let down_at = &mut from.down_at[usize::from(*key == Key::Escape)];
                if !pressed {
                    *down_at = None;
                    return true;
                }
                if down_at.is_some_and(|at| now - at < LEFT_DOWN) {
                    *down_at = Some(now);
                    return false;
                }
                *down_at = None;
                !repeat || (typing && *key == Key::Enter)
            }
            _ => true,
        });
    });
    ctx.data_mut(|d| d.insert_temp(id, from));
}

/// Whether a question hears the keyboard in this pass.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Turn {
    /// Nobody has seen it yet.
    New,
    /// Another question is over it: every key is that one's.
    Covered,
    /// It is on the screen with nothing over it.
    Ours,
}

/// The questions drawn, by the id of their modal: the last pass of each, and what it asked.
type Shown = HashMap<egui::Id, (u64, egui::Id)>;

fn shown_id() -> egui::Id {
    egui::Id::unique("answer-keys-shown")
}

/// Whether the person sees another question over the one of `modal`, as of the last pass; with `modal` not on the screen,
/// whether there is any other. The order is the one egui paints them in, since the question drawn last isn't always the one
/// on top. A modal that doesn't call [`asking`] (the cards of an update) counts too, a pass later.
pub(crate) fn covered(ctx: &egui::Context, modal: egui::Id) -> bool {
    let pass = ctx.cumulative_pass_nr();
    let mut others: Vec<egui::Id> =
        ctx.data(|d| d.get_temp::<Shown>(shown_id())).unwrap_or_default().iter().filter(|(_, (last, _))| *last + 1 >= pass).map(|(id, _)| *id).collect();
    ctx.memory(|m| {
        others.extend(m.top_modal_layer().map(|top| top.id));
        let place = |id| m.layer_ids().position(|layer| layer == egui::LayerId::new(egui::Order::Foreground, id));
        // Not on the screen is `None`, which any other is over; egui remembers the place of what is gone.
        let own = place(modal).filter(|_| others.contains(&modal));
        others.iter().any(|other| *other != modal && place(*other) > own)
    })
}

/// Called right before the question whose [`egui::Modal`] is `modal` is drawn, in every pass that draws it. In its first
/// pass, the Enter and Space belong to whatever put it up, and nothing drawn from here on gets them. The repeats of a held
/// one click none of its buttons. Only [`Turn::Ours`] answers to a key; [`hush`] a question that is [`Turn::Covered`].
pub(crate) fn asking(ctx: &egui::Context, modal: egui::Id) -> Turn {
    asking_about(ctx, modal, modal)
}

/// [`asking`] for a modal that goes from one question to the next: each `question` is a new one.
pub(crate) fn asking_about(ctx: &egui::Context, modal: egui::Id, question: egui::Id) -> Turn {
    let pass = ctx.cumulative_pass_nr();
    let was_covered = covered(ctx, modal);
    let seen = ctx.data_mut(|d| {
        let shown = d.get_temp_mut_or_default::<Shown>(shown_id());
        shown.retain(|_, (last, _)| *last + 1 >= pass);
        shown.insert(modal, (pass, question)).is_some_and(|(last, asked)| last < pass && asked == question)
    });
    if seen && was_covered {
        return Turn::Covered;
    }
    // A field of several lines takes the repeats as line breaks.
    let typing = ctx.text_edit_focused();
    ctx.input_mut(|i| {
        i.events.retain(|e| !matches!(e, Event::Key { key: Key::Enter | Key::Space, pressed: true, repeat, .. } if !seen || (*repeat && !typing)));
    });
    if seen { Turn::Ours } else { Turn::New }
}

/// Keeps Enter and Space from the focused button of a question another one covers: egui still clicks it in the pass after the
/// other one comes up. It looks as it did.
pub(crate) fn hush(ui: &mut egui::Ui, turn: Turn) {
    if turn == Turn::Covered {
        ui.disable();
        ui.set_opacity(1.0);
    }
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
