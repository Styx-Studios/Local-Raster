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

/// Delete, a tool's letter and an opacity digit: none of them does anything.
fn assert_keys_stop(h: &mut App, what: &str) {
    for key in [Key::Delete, Key::Backspace, Key::B, Key::Num5] {
        press(h, key);
    }
    assert_eq!(layers(h), 2, "{what}: Delete took the layer behind it");
    assert_eq!(h.state().ui.tool, Tool::RectMarquee, "{what}: a letter changed the tool behind it");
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
