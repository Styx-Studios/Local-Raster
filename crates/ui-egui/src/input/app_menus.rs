//! The menus the app draws by itself, with an `egui::Area` instead of `egui::Popup`. egui doesn't know they are menus and
//! none takes the focus, so without a word from here their keys would act on the document behind: Delete on the layer, a
//! letter on the tool, a digit on the opacity.
//!
//! A new one needs its row in [`MENUS`]: the test at the end reads every `Area::new` of the crate and fails until the row,
//! or the reason for none, is there.

use egui::{Context, Event, Id, Key, Rect};
use localraster_doc::DocId;

use crate::LocalRasterApp;
use crate::state::Tool;

/// What the plain keys, the ones without Ctrl or Cmd, do while a menu is open.
#[derive(Clone, Copy, PartialEq, Eq)]
enum PlainKeys {
    Stop,
    /// The digits and the brackets go on, for they are the brush the menu is about.
    OnlyOfTheBrush,
}

struct Menu {
    /// The file with its `Area::new`, under `src`.
    #[cfg_attr(not(test), expect(dead_code, reason = "for the test that looks for menus without a row"))]
    drawn_in: &'static str,
    open: fn(&LocalRasterApp, &Context) -> bool,
    close: fn(&mut LocalRasterApp, &Context),
    keys: PlainKeys,
    /// The area of a menu about what is in the document in front, which goes with it.
    of_document: Option<fn() -> Id>,
}

const MENUS: &[Menu] = &[
    Menu {
        drawn_in: "canvas/canvas_tool_menu.rs",
        open: |app, _| app.ui.canvas_tool_menu.is_some(),
        close: |app, _| app.ui.canvas_tool_menu = None,
        keys: PlainKeys::Stop,
        of_document: Some(crate::canvas_tool_menu::menu_id),
    },
    Menu {
        drawn_in: "canvas/layer_pick_ui.rs",
        open: |app, _| app.ui.layer_menu.is_some(),
        close: |app, _| app.ui.layer_menu = None,
        keys: PlainKeys::Stop,
        of_document: Some(crate::layer_pick_ui::menu_id),
    },
    Menu {
        drawn_in: "brush_mode_menu.rs",
        open: |app, _| app.ui.brush_mode_menu.is_some(),
        close: |app, _| crate::brush_mode_menu::close(app),
        keys: PlainKeys::Stop,
        of_document: Some(crate::brush_mode_menu::menu_id),
    },
    Menu {
        drawn_in: "canvas/paint_mouse.rs",
        open: |app, _| app.ui.brush_picker.is_some(),
        close: |app, _| crate::brush_picker::close(&mut app.ui),
        keys: PlainKeys::OnlyOfTheBrush,
        // The options bar opens it without a document too.
        of_document: None,
    },
    Menu {
        drawn_in: "panels/color_hud.rs",
        open: |app, _| app.ui.color_hud.is_some(),
        close: |app, _| crate::color_hud::close(&mut app.ui),
        keys: PlainKeys::Stop,
        of_document: None,
    },
    Menu {
        drawn_in: "panels/toolbar.rs",
        open: |_, ctx| tool_flyout_open(ctx),
        close: |_, ctx| close_tool_flyout(ctx),
        keys: PlainKeys::Stop,
        of_document: None,
    },
];

/// The tools behind a button of the toolbar: the button they are open at, kept in egui's memory under this id.
pub(crate) fn tool_flyout_id() -> Id {
    Id::unique("tool-flyout")
}

pub(crate) fn tool_flyout_open(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<(Id, Rect)>(tool_flyout_id())).is_some()
}

fn close_tool_flyout(ctx: &Context) {
    ctx.data_mut(|d| d.remove::<(Id, Rect)>(tool_flyout_id()));
}

/// Closes every menu, egui's own too: a question comes up, and the keys are its. A menu left open under it would take the
/// first Esc, and Enter would run its lit row on the document the question is about.
pub(crate) fn close_all(app: &mut LocalRasterApp, ctx: &Context) {
    egui::Popup::close_all(ctx);
    for menu in MENUS {
        (menu.close)(app, ctx);
    }
}

#[cfg(test)]
pub(crate) fn any_open(app: &LocalRasterApp, ctx: &Context) -> bool {
    egui::Popup::is_any_open(ctx) || MENUS.iter().any(|menu| (menu.open)(app, ctx))
}

/// The toolbar drew its flyout in this pass.
pub(crate) fn tool_flyout_drawn(ctx: &Context) {
    ctx.data_mut(|d| d.insert_temp(tool_flyout_id().with("drawn"), true));
}

/// Start of a pass: closes the menus nothing draws any more, which nothing else would close, and which would keep the keys.
/// Those are the menus of a document that closed or gave way to another, and the flyout of a toolbar that was hidden.
pub(crate) fn begin_pass(app: &mut LocalRasterApp, ctx: &Context) {
    let front = app.session.active().map(|st| st.doc.id);
    for menu in MENUS {
        let Some(area) = menu.of_document else { continue };
        let id = of_document_id(area());
        if !(menu.open)(app, ctx) {
            ctx.data_mut(|d| d.remove::<Option<DocId>>(id));
            continue;
        }
        // The first pass that sees it open tells whose it is: the press that opens it brings its document to the front.
        let document = ctx.data_mut(|d| *d.get_temp_mut_or_insert_with(id, || front));
        if front.is_none() || document != front {
            (menu.close)(app, ctx);
        }
    }
    let drawn = ctx.data_mut(|d| d.remove_temp::<bool>(tool_flyout_id().with("drawn"))).is_some();
    if !drawn {
        close_tool_flyout(ctx);
    }
}

/// Where the document of the menu drawn in `area` is kept. It is forgotten as the menu opens (`canvas_popup::mark_open`),
/// which may be on another document with no pass in between.
pub(crate) fn of_document_id(area: Id) -> Id {
    area.with("document")
}

/// Whether an open menu keeps the keys of this pass from the document behind it. A command with Ctrl or Cmd runs, as with
/// the menus of the menu bar.
pub(crate) fn keeps_the_keys(app: &LocalRasterApp, ctx: &Context) -> bool {
    if ctx.input(|i| i.modifiers.command || i.modifiers.ctrl) {
        return false;
    }
    // egui's own, which take no focus either when the mouse opened them.
    egui::Popup::is_any_open(ctx)
        || MENUS.iter().filter(|menu| (menu.open)(app, ctx)).any(|menu| menu.keys == PlainKeys::Stop || !only_of_the_brush(ctx, app.ui.tool))
}

/// Whether nothing was pressed in this pass but the keys of the brush. One that arrives together with another key is lost.
fn only_of_the_brush(ctx: &Context, tool: Tool) -> bool {
    if !ctx.text_edit_focused() {
        // On most keyboards the brackets are other keys.
        crate::layout_keys::apply(ctx);
    }
    ctx.input(|i| {
        i.events.iter().all(|e| match e {
            Event::Key { modifiers, pressed: true, .. } if modifiers.alt => false,
            Event::Key { key: Key::OpenBracket | Key::CloseBracket, pressed: true, .. } => true,
            // With a tool whose brush has no opacity they are the layer's.
            Event::Key { key, physical_key, pressed: true, .. } => {
                crate::opacity_keys::is_digit(*key, *physical_key) && !crate::opacity_keys::of_the_layer(tool)
            }
            // The clipboard's events are presses by now (`shortcuts::clipboard_keys`).
            _ => true,
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The areas that aren't menus, by file and how many it has.
    const NOT_MENUS: &[(&str, usize, &str)] = &[
        ("canvas/drag.rs", 1, "a label at the pointer"),
        ("icons.rs", 2, "the pointer itself"),
        ("panels/brushes_tab.rs", 1, "a label at the pointer"),
        ("panels/titlebar.rs", 2, "the strip that moves the window and its buttons, over a dialog"),
        ("notices.rs", 1, "notices, which ask nothing"),
        ("panels/properties.rs", 1, "a panel over the canvas, that stays while one works"),
        ("widgets/text_field_menu.rs", 1, "its text field keeps the focus, and so the keys"),
        ("dialogs/caf_ui/view.rs", 1, "a workspace with its own keys"),
        ("dialogs/camera_raw_ui/controls.rs", 2, "a workspace with its own keys"),
        ("dialogs/gallery_ui.rs", 1, "a workspace with its own keys"),
        ("dialogs/liquify_ui.rs", 1, "a workspace with its own keys"),
        ("dialogs/select_mask_ui.rs", 1, "a workspace with its own keys"),
        ("dialogs/wide_angle_ui.rs", 1, "a workspace with its own keys"),
    ];

    fn sources(dir: &std::path::Path, out: &mut Vec<std::path::PathBuf>) {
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
    fn every_menu_the_app_draws_has_a_row() {
        let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
        let mut files = Vec::new();
        sources(&src, &mut files);
        // In two pieces, so that this file doesn't count.
        let drawn = ["egui::Area", "::new("].concat();
        let mut found: Vec<(String, usize)> = files
            .iter()
            .filter_map(|path| {
                let text = std::fs::read_to_string(path).unwrap();
                // What a test draws isn't the app's.
                let count = text.split("#[cfg(test)]\nmod ").next().unwrap_or_default().matches(&drawn).count();
                let name = path.strip_prefix(&src).unwrap().to_string_lossy().replace('\\', "/");
                (count > 0 && !name.contains("tests")).then_some((name, count))
            })
            .collect();
        found.sort();
        let mut known: Vec<(String, usize)> =
            NOT_MENUS.iter().map(|(file, count, _)| (file.to_string(), *count)).chain(MENUS.iter().map(|menu| (menu.drawn_in.to_string(), 1))).collect();
        known.sort();
        assert_eq!(found, known, "a menu drawn with an area needs its row in MENUS, anything else in NOT_MENUS");
    }
}
