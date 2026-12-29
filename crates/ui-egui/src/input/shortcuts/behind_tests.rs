//! Keys with something over the document that isn't a dialog of the app: a menu opened with the mouse, which has no focus,
//! and the card of an update.

use egui::{Event, Modifiers};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;

use super::*;
use crate::Services;

type App = Harness<'static, LocalRasterApp>;

/// The whole app on a document with a layer "Ink" over the background, and an updater whose folders are the test's.
fn harness() -> App {
    let updater = craft_update::updater::Updater::new(&crate::UPDATE_APP, "0.0.1").with_paths(craft_update::Paths::under(&crate::test_temp::temp_dir()));
    let mut h = Harness::builder().with_size(egui::vec2(1280.0, 900.0)).with_max_steps(64).build_eframe(|cc| {
        LocalRasterApp::setup_context(&cc.egui_ctx, Default::default());
        let mut app = LocalRasterApp::new(localraster_engine::Session::new(), Services { updater: Some(updater), ..Default::default() });
        app.run("file.new", json!({"width": 200, "height": 200})).unwrap();
        app.run("layer.new.layer", json!({"name": "Ink"})).unwrap();
        app.ui.tool = Tool::RectMarquee;
        app
    });
    h.run_steps(4);
    h
}

fn layers(h: &App) -> usize {
    h.state().session.active().unwrap().doc.layer_count()
}

fn press(h: &mut App, key: Key) {
    h.key_press(key);
    h.run_steps(2);
}

/// Delete, the letters of two tools and an opacity digit: none of them does anything.
fn assert_keys_stop(h: &mut App, what: &str) {
    let (tool, brush) = (h.state().ui.tool, h.state().session.tools.brush.clone());
    for key in [Key::Delete, Key::Backspace, Key::B, Key::V, Key::Num5, Key::CloseBracket] {
        press(h, key);
    }
    assert_untouched(h, tool, what);
    assert!(h.state().session.tools.brush == brush, "{what}: a key changed the brush behind it");
}

/// The layer "Ink" is there with its opacity, and `tool` is still the one chosen.
fn assert_untouched(h: &App, tool: Tool, what: &str) {
    assert_eq!(layers(h), 2, "{what}: Delete took the layer behind it");
    assert_eq!(h.state().ui.tool, tool, "{what}: a letter changed the tool behind it");
    let st = h.state().session.active().unwrap();
    assert_eq!(st.active_layer.and_then(|l| st.doc.layer(l)).unwrap().opacity, 1.0, "{what}: a digit changed the layer behind it");
}

/// egui's own menus, the way most panels open them.
#[test]
fn keys_do_nothing_behind_the_menu_of_a_layer() {
    let mut h = harness();
    let layer = h.state().session.active().unwrap().active_layer.unwrap().0;
    let row = crate::layer_row_ui::recorded(&h.ctx).into_iter().find(|r| r.layer == layer).expect("the row is drawn");
    let at = row.name.map_or(row.row.center(), |r| r.center());
    h.hover_at(at);
    h.run_steps(1);
    for pressed in [true, false] {
        h.event(Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
        h.run_steps(1);
    }
    h.run_steps(2);
    assert!(egui::Popup::is_any_open(&h.ctx), "the right click opens the menu");
    assert_keys_stop(&mut h, "the menu of a layer");

    press(&mut h, Key::Escape);
    assert!(!egui::Popup::is_any_open(&h.ctx));
    press(&mut h, Key::Delete);
    assert_eq!(layers(&h), 1, "with the menu gone the key is the document's again");
}

/// The menus of the canvas are the app's own.
#[test]
fn keys_do_nothing_behind_a_menu_of_the_canvas() {
    type Open = fn(&mut LocalRasterApp, &egui::Context);
    let menus: [(&str, Open); 2] = [
        ("the menu of the tool", |app, ctx| assert!(crate::canvas_tool_menu::open_at(app, ctx, Tool::RectMarquee, [500.0, 400.0], None))),
        ("the list of layers", |app, _| {
            app.ui.layer_menu = Some(crate::layer_pick_ui::LayerMenu { pos: [500.0, 400.0], layers: vec![(1, "Ink".into())] });
        }),
    ];
    for (what, open) in menus {
        let mut h = harness();
        let ctx = h.ctx.clone();
        open(h.state_mut(), &ctx);
        h.run_steps(2);
        assert_keys_stop(&mut h, what);
        let ui = &h.state().ui;
        assert!(ui.canvas_tool_menu.is_some() || ui.layer_menu.is_some(), "{what} is still open");
        // The menu's own shortcuts still run, as from the menu bar.
        h.key_press_modifiers(Modifiers::COMMAND, Key::J);
        h.run_steps(3);
        assert_eq!(layers(&h), 3, "{what}: Ctrl+J");
    }
}

/// The tools behind the marquee's button, as a press on it opens them.
fn flyout_of_the_marquee(app: &mut LocalRasterApp, ctx: &egui::Context) {
    assert_eq!(app.ui.tool, Tool::RectMarquee);
    let anchor = egui::Rect::from_min_size(egui::pos2(4.0, 120.0), egui::vec2(30.0, 30.0));
    ctx.data_mut(|d| d.insert_temp(crate::app_menus::tool_flyout_id(), (egui::Id::unique(("tool-slot", MARQUEE_SLOT)), anchor)));
    // The toolbar draws it in the pass of the press.
    crate::app_menus::tool_flyout_drawn(ctx);
}

/// The place of the marquee among the buttons of the toolbar.
const MARQUEE_SLOT: usize = 1;

/// The rest of the menus the app draws by itself.
#[test]
fn keys_do_nothing_behind_the_other_menus_of_the_app() {
    type Open = fn(&mut LocalRasterApp, &egui::Context);
    let menus: [(&str, Tool, Open); 3] = [
        ("the tools of a button", Tool::RectMarquee, flyout_of_the_marquee),
        ("the colour under the brush", Tool::Brush, |app, _| crate::color_hud::open(app, [500.0, 400.0], false)),
        ("the modes of the brush", Tool::Brush, |app, ctx| crate::brush_mode_menu::open(app, ctx, [500.0, 400.0])),
    ];
    for (what, tool, open) in menus {
        let mut h = harness();
        h.state_mut().ui.tool = tool;
        h.run_steps(2);
        let ctx = h.ctx.clone();
        open(h.state_mut(), &ctx);
        h.run_steps(2);
        assert_keys_stop(&mut h, what);
        press(&mut h, Key::Escape);
        press(&mut h, Key::Delete);
        assert_eq!(layers(&h), 1, "{what}: with Esc it is gone, and the key is the document's again");
    }
}

/// The window is asked to close with a menu open that is not the menu bar's: it goes, and the first Esc answers the question.
#[test]
fn a_request_to_close_closes_every_menu() {
    type Open = fn(&mut App);
    fn at_the_canvas(h: &mut App, tool: Tool, open: fn(&mut LocalRasterApp, &egui::Context)) {
        h.state_mut().ui.tool = tool;
        h.run_steps(2);
        let ctx = h.ctx.clone();
        open(h.state_mut(), &ctx);
    }
    let menus: [(&str, Open); 7] = [
        ("the menu of a layer", |h| {
            let row = crate::layer_row_ui::recorded(&h.ctx).into_iter().next().expect("a row is drawn");
            let at = row.name.map_or(row.row.center(), |r| r.center());
            h.hover_at(at);
            h.step();
            for pressed in [true, false] {
                h.event(Event::PointerButton { pos: at, button: egui::PointerButton::Secondary, pressed, modifiers: Modifiers::NONE });
                h.step();
            }
        }),
        ("the menu of the tool", |h| {
            at_the_canvas(h, Tool::RectMarquee, |app, ctx| {
                assert!(crate::canvas_tool_menu::open_at(app, ctx, Tool::RectMarquee, [500.0, 400.0], None));
            });
        }),
        ("the list of layers", |h| {
            at_the_canvas(h, Tool::RectMarquee, |app, _| {
                app.ui.layer_menu = Some(crate::layer_pick_ui::LayerMenu { pos: [500.0, 400.0], layers: vec![(1, "Ink".into())] });
            });
        }),
        ("the modes of the brush", |h| at_the_canvas(h, Tool::Brush, |app, ctx| crate::brush_mode_menu::open(app, ctx, [500.0, 400.0]))),
        ("the brush picker", |h| at_the_canvas(h, Tool::Brush, |app, ctx| crate::brush_picker::open(&mut app.ui, ctx, [500.0, 400.0]))),
        ("the colour under the brush", |h| at_the_canvas(h, Tool::Brush, |app, _| crate::color_hud::open(app, [500.0, 400.0], false))),
        ("the tools of a button", |h| at_the_canvas(h, Tool::RectMarquee, flyout_of_the_marquee)),
    ];
    for (what, open) in menus {
        let mut h = harness();
        open(&mut h);
        h.run_steps(3);
        assert!(crate::app_menus::any_open(h.state(), &h.ctx), "{what} is open");
        h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
        h.run_steps(3);
        assert!(h.state().discard.is_some(), "the question is up");
        assert!(!crate::app_menus::any_open(h.state(), &h.ctx), "{what} is still open under the question");
        press(&mut h, Key::Escape);
        assert!(h.state().discard.is_none(), "the first Esc answers over {what}");
        press(&mut h, Key::Delete);
        assert_eq!(layers(&h), 1, "{what}: the keys are the document's again");
    }
}

/// Ctrl+Q and the X get to the same question as Alt+F4.
#[test]
fn ctrl_q_with_a_menu_open_closes_it() {
    let mut h = harness();
    let ctx = h.ctx.clone();
    assert!(crate::canvas_tool_menu::open_at(h.state_mut(), &ctx, Tool::RectMarquee, [500.0, 400.0], None));
    h.run_steps(3);
    h.key_press_modifiers(Modifiers::COMMAND, Key::Q);
    h.run_steps(1);
    // The window answers the command with the request, which the harness doesn't.
    h.input_mut().viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
    h.run_steps(3);
    assert!(h.state().discard.is_some() && h.state().ui.canvas_tool_menu.is_none());
    press(&mut h, Key::Escape);
    assert!(h.state().discard.is_none());
}

/// The brush picker is about the brush, and so are the digits and the brackets: those go on.
#[test]
fn only_the_keys_of_the_brush_work_behind_its_picker() {
    let mut h = harness();
    h.state_mut().ui.tool = Tool::Brush;
    h.run_steps(2);
    let ctx = h.ctx.clone();
    crate::brush_picker::open(&mut h.state_mut().ui, &ctx, [500.0, 400.0]);
    h.run_steps(2);
    for key in [Key::Delete, Key::Backspace, Key::V, Key::E, Key::X, Key::ArrowDown] {
        press(&mut h, key);
    }
    // On Windows Shift+Delete arrives as a Cut.
    ctx.set_os(egui::os::OperatingSystem::Windows);
    h.event_modifiers(Event::Cut, Modifiers::SHIFT);
    h.run_steps(2);
    assert_untouched(&h, Tool::Brush, "the brush picker");
    assert!(h.state().ui.dialogs.is_empty(), "Shift+Delete opened Fill");

    let size = h.state().session.tools.brush.size;
    press(&mut h, Key::Num5);
    press(&mut h, Key::CloseBracket);
    let brush = &h.state().session.tools.brush;
    assert_eq!(brush.opacity, 0.5, "a digit is the opacity of the brush");
    assert!(brush.size > size, "a bracket is its size");
    // The key of the bracket where it types something else.
    let size = brush.size;
    let plus = Event::Key { key: Key::Plus, physical_key: Some(Key::CloseBracket), pressed: true, repeat: false, modifiers: Modifiers::NONE };
    h.event(plus);
    h.event(Event::Text("+".into()));
    h.run_steps(2);
    assert!(h.state().session.tools.brush.size > size, "the bracket of a German keyboard");
    // One of these with another key: neither acts, rather than both.
    h.event(Event::Key { key: Key::Num9, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
    h.event(Event::Key { key: Key::Delete, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE });
    h.run_steps(2);
    assert_untouched(&h, Tool::Brush, "the brush picker");
    assert!(h.state().ui.brush_picker.is_some());
}

/// With a tool whose digits are the layer's opacity they stop too.
#[test]
fn a_digit_never_reaches_the_layer_behind_the_brush_picker() {
    let mut h = harness();
    h.state_mut().ui.tool = Tool::QuickSelection;
    h.run_steps(2);
    let ctx = h.ctx.clone();
    crate::brush_picker::open(&mut h.state_mut().ui, &ctx, [500.0, 400.0]);
    h.run_steps(2);
    assert!(h.state().ui.brush_picker.is_some());
    press(&mut h, Key::Num5);
    assert_untouched(&h, Tool::QuickSelection, "the brush picker");
}

/// A menu of a document goes with it: nothing draws it any more, so nothing would close it either.
#[test]
fn the_menus_of_a_document_go_with_it() {
    type Open = fn(&mut LocalRasterApp, &egui::Context);
    let menus: [(&str, Open); 3] = [
        ("the menu of the tool", |app, ctx| assert!(crate::canvas_tool_menu::open_at(app, ctx, Tool::RectMarquee, [500.0, 400.0], None))),
        ("the list of layers", |app, _| {
            app.ui.layer_menu = Some(crate::layer_pick_ui::LayerMenu { pos: [500.0, 400.0], layers: vec![(1, "Ink".into())] });
        }),
        ("the modes of the brush", |app, ctx| {
            app.ui.tool = Tool::Brush;
            crate::brush_mode_menu::open(app, ctx, [500.0, 400.0]);
        }),
    ];
    let open_menus = |h: &App| {
        let ui = &h.state().ui;
        [ui.canvas_tool_menu.is_some(), ui.layer_menu.is_some(), ui.brush_mode_menu.is_some()].iter().filter(|open| **open).count()
    };
    for (what, open) in menus {
        for closed in [true, false] {
            let mut h = harness();
            let ctx = h.ctx.clone();
            open(h.state_mut(), &ctx);
            h.run_steps(3);
            assert_eq!(open_menus(&h), 1, "{what} is open");
            if closed {
                // Even in the pass that opened it.
                open(h.state_mut(), &ctx);
                h.state_mut().session.close(0);
            } else {
                h.state_mut().run("file.new", json!({"width": 200, "height": 200})).unwrap();
            }
            h.run_steps(2);
            assert_eq!(open_menus(&h), 0, "{what} outlived its document (closed: {closed})");
            press(&mut h, Key::M);
            assert_eq!(h.state().ui.tool, Tool::RectMarquee, "{what}: the letters are the app's again (closed: {closed})");
            press(&mut h, Key::B);
            assert_eq!(h.state().ui.tool, Tool::Brush, "{what}: the letters are the app's again (closed: {closed})");
        }
    }
}

/// The press that opens a menu on another document brings that one to the front first.
#[test]
fn a_menu_that_opens_again_on_another_document_stays() {
    let mut h = harness();
    let ctx = h.ctx.clone();
    let open = |h: &mut App| assert!(crate::canvas_tool_menu::open_at(h.state_mut(), &ctx, Tool::RectMarquee, [500.0, 400.0], None));
    open(&mut h);
    h.run_steps(3);
    h.state_mut().run("file.new", json!({"width": 200, "height": 200})).unwrap();
    open(&mut h);
    h.run_steps(3);
    assert!(h.state().ui.canvas_tool_menu.is_some());
}

/// The toolbar was hidden with the tools of a button open: they went with it.
#[test]
fn the_tools_of_a_button_go_with_the_toolbar() {
    let mut h = harness();
    let ctx = h.ctx.clone();
    flyout_of_the_marquee(h.state_mut(), &ctx);
    h.run_steps(2);
    press(&mut h, Key::B);
    assert_eq!(h.state().ui.tool, Tool::RectMarquee, "the flyout is open");
    h.state_mut().ui.panels.toolbar = false;
    h.run_steps(3);
    press(&mut h, Key::B);
    assert_eq!(h.state().ui.tool, Tool::Brush);
}

fn offer(h: &mut App) {
    let release = craft_update::Release { tag: "v99.0.0".into(), html_url: "https://example.invalid/v99.0.0".into(), ..Default::default() };
    let updater = h.state_mut().updates_rt.updater.as_mut().unwrap();
    updater.offer_without_a_pause(release);
    assert!(updater.prompt_open());
    h.run_steps(3);
    h.get_by_label("LATER");
}

fn close_the_card(h: &mut App) {
    h.get_by_label("LATER").click();
    h.run_steps(4);
    assert!(h.query_by_label("LATER").is_none());
}

#[test]
fn keys_do_nothing_behind_the_card_of_an_update() {
    let mut h = harness();
    offer(&mut h);
    assert_keys_stop(&mut h, "the card");
    // What a floating panel's own window did not use runs in this one, which the card covers.
    let ctx = h.ctx.clone();
    for key in [Key::Delete, Key::B] {
        let event = Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        handle_forwarded(h.state_mut(), &ctx, vec![event], Modifiers::NONE);
    }
    h.run_steps(2);
    assert_eq!((layers(&h), h.state().ui.tool), (2, Tool::RectMarquee), "keys from the window of a panel");

    close_the_card(&mut h);
    press(&mut h, Key::Delete);
    assert_eq!(layers(&h), 1, "with the card gone the key is the document's again");
}

#[test]
fn text_stays_out_of_the_layer_behind_the_card_and_goes_on_after_it() {
    let mut h = harness();
    let layer = h.state_mut().run("type.create", json!({"x": 20, "y": 80, "text": "a", "size": 40})).unwrap()["layer"].as_u64().unwrap();
    h.state_mut().ui.tool = Tool::Type;
    h.state_mut().ui.text_edit = Some(crate::state::TextEdit {
        layer,
        document: None,
        caret: 1,
        anchor: 1,
        session: "card".into(),
        created: false,
        mask: false,
        dragging: false,
        resize: None,
        preedit: None,
    });
    h.run_steps(2);
    let text = |h: &App| match &h.state().session.active().unwrap().doc.layer(localraster_doc::LayerId(layer)).unwrap().content {
        localraster_doc::LayerContent::Text(t) => t.text.clone(),
        _ => panic!("not text"),
    };
    offer(&mut h);
    h.event(Event::Text("x".into()));
    press(&mut h, Key::Backspace);
    assert_eq!(text(&h), "a");
    assert!(h.state().ui.text_edit.is_some(), "the text is still being edited");

    close_the_card(&mut h);
    h.event(Event::Text("b".into()));
    h.run_steps(2);
    assert_eq!(text(&h), "ab");
}

/// Tab hides the panels, except under a card: there it walks the buttons.
#[test]
fn tab_reaches_the_card() {
    let mut h = harness();
    offer(&mut h);
    let panels = h.state().ui.panels.dock;
    press(&mut h, Key::Tab);
    press(&mut h, Key::Tab);
    assert_eq!(h.state().ui.panels.dock, panels, "Tab hid the panels behind the card");
    let focused = h.ctx.memory(|m| m.focused()).expect("Tab focuses a button of the card");
    let layer = h.ctx.read_response(focused).unwrap().layer_id;
    assert_eq!(Some(layer), h.ctx.memory(|m| m.top_modal_layer()), "the focus is behind the card");
}

/// The card over a dialog of the app: its Esc closes nothing else.
#[test]
fn a_dialog_behind_the_card_hears_nothing() {
    let mut h = harness();
    let ctx = h.ctx.clone();
    crate::menus::invoke(h.state_mut(), &ctx, "file.fileInfo", json!({})).unwrap();
    h.run_steps(4);
    offer(&mut h);
    press(&mut h, Key::Escape);
    assert!(h.query_by_label("LATER").is_none(), "Esc is the card's Later");
    assert_eq!(h.state().ui.dialogs.len(), 1, "Esc");
}

/// The key of the Hand tool held as the card comes up: nothing is held behind it.
#[test]
fn a_tool_held_with_a_key_ends_under_the_card() {
    let mut h = harness();
    h.key_down(Key::Space);
    h.run_steps(2);
    let ctx = h.ctx.clone();
    assert!(crate::hold_keys::held_tool(h.state(), &ctx).is_some());
    offer(&mut h);
    assert_eq!(crate::hold_keys::held_tool(h.state(), &ctx), None);
}

/// The card takes the focus from the field: the name goes on where it was, with nothing committed meanwhile.
#[test]
fn the_name_of_a_layer_goes_on_after_the_card() {
    let mut h = harness();
    let layer = h.state().session.active().unwrap().active_layer.unwrap().0;
    let name = |h: &App| h.state().session.active().unwrap().doc.layer(localraster_doc::LayerId(layer)).unwrap().name.clone();
    crate::layer_row_ui::start_rename(&h.ctx, layer, "Ink");
    h.run_steps(3);
    h.event(Event::Text("Sk".into()));
    h.run_steps(2);
    offer(&mut h);
    h.event(Event::Text("z".into()));
    press(&mut h, Key::B);
    assert_eq!((name(&h).as_str(), h.state().ui.tool), ("Ink", Tool::RectMarquee));

    close_the_card(&mut h);
    h.event(Event::Text("y".into()));
    press(&mut h, Key::Enter);
    assert_eq!(name(&h), "Sky");
    assert!(crate::layer_row_ui::renaming(&h.ctx).is_none());
}

/// One pass of the window of a floating panel, which has its own focus and its own modals.
fn in_the_window_of_a_panel<R>(h: &App, events: Vec<Event>, mut draw: impl FnMut(&mut egui::Ui) -> R) -> R {
    let id = egui::ViewportId::from_hash_of("the window of a panel");
    let mut input = egui::RawInput { viewport_id: id, events, ..Default::default() };
    input.viewports.insert(id, egui::ViewportInfo::default());
    let mut result = None;
    h.ctx.run_ui(input, |ui| result = Some(draw(ui))).textures_delta.clear();
    result.expect("drawn")
}

/// The Layers panel in a window of its own knows about the card too.
#[test]
fn the_name_of_a_layer_goes_on_in_a_window_of_its_own() {
    let mut h = harness();
    let layer = h.state().session.active().unwrap().active_layer.unwrap().0;
    // Not in this window.
    h.state_mut().ui.panels.dock = false;
    h.run_steps(2);
    crate::layer_row_ui::start_rename(&h.ctx, layer, "Ink");
    let rect = egui::Rect::from_min_size(egui::pos2(10.0, 10.0), egui::vec2(120.0, 20.0));
    let field = |h: &App, events| in_the_window_of_a_panel(h, events, |ui| crate::layer_row_ui::rename_field(ui, layer, rect));
    let leave = |h: &App| in_the_window_of_a_panel(h, vec![], |ui| ui.memory_mut(|m| m.stop_text_input()));
    for typed in [vec![], vec![], vec![Event::Text("Sk".into())]] {
        assert_eq!(field(&h, typed), None);
    }
    offer(&mut h);
    leave(&h);
    assert_eq!(field(&h, vec![]), None, "half a name was given to the layer");
    assert_eq!(crate::layer_row_ui::renaming(&h.ctx), Some(layer), "the rename is over");

    close_the_card(&mut h);
    assert_eq!(field(&h, vec![]), None);
    assert_eq!(field(&h, vec![Event::Text("y".into())]), None);
    let enter = Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
    let (_, params) = field(&h, vec![enter]).expect("Enter ends it");
    assert_eq!(params["name"], "Sky");
}

/// The result of a check the person asked for is a card too.
#[test]
fn keys_do_nothing_behind_the_result_of_a_check() {
    let mut h = harness();
    h.state_mut().ui.updates_open = true;
    h.state_mut().session.updates.status = localraster_engine::updates_cmds::Status::UpToDate;
    h.run_steps(4);
    assert!(h.ctx.memory(|m| m.top_modal_layer()).is_some(), "the result is on the screen");
    let ctx = h.ctx.clone();
    for key in [Key::Delete, Key::B] {
        let event = Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        handle_forwarded(h.state_mut(), &ctx, vec![event], Modifiers::NONE);
    }
    h.run_steps(2);
    assert_untouched(&h, Tool::RectMarquee, "keys from the window of a panel");
}

/// Enter held in the window of a floating panel: only its going down commits.
#[test]
fn a_held_enter_from_the_window_of_a_panel_commits_nothing() {
    let mut h = harness();
    h.state_mut().ui.tool = Tool::Remove;
    h.state_mut().ui.tool_options.remove_after_each_stroke = false;
    crate::retouch_ui::remove_pending_add(h.state_mut(), &[[30.0, 30.0, 1.0], [40.0, 30.0, 1.0]]);
    let ctx = h.ctx.clone();
    let enter = |h: &mut App, repeat| {
        let event = Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat, modifiers: Modifiers::NONE };
        handle_forwarded(h.state_mut(), &ctx, vec![event], Modifiers::NONE);
    };
    enter(&mut h, true);
    assert_eq!(h.state().remove_pending.len(), 1, "the repeat of a held Enter");
    enter(&mut h, false);
    assert!(h.state().remove_pending.is_empty(), "Enter going down");
}
