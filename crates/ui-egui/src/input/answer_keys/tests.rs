use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use egui_kittest::{Harness, kittest::Queryable};
use serde_json::json;

use super::*;
use crate::{FileDialogAnswer, FileDialogReply, LocalRasterApp, Services};

mod stacked;

type App = Harness<'static, LocalRasterApp>;

/// What the test gives and sees of the app's files: how often each path was written, by anyone; what the app wrote, in
/// order; and the reply the open file dialog waits with.
#[derive(Clone, Default)]
struct Files {
    stamps: Rc<RefCell<HashMap<String, u64>>>,
    written: Rc<RefCell<Vec<String>>>,
    dialog: Rc<RefCell<Option<FileDialogReply>>>,
}

impl Files {
    fn changed_by_another_app(&self, path: &str) {
        *self.stamps.borrow_mut().entry(path.into()).or_default() += 1;
    }
}

/// The whole app on a document with an unsaved layer, opened from `path` when there is one.
fn harness(path: Option<&str>) -> (App, Files) {
    let files = Files::default();
    let (read, wrote, written, dialog) = (files.stamps.clone(), files.stamps.clone(), files.written.clone(), files.dialog.clone());
    let services = Services {
        export: Some(Box::new(|_: &localraster_doc::Document, _: &str, _: &crate::ExportSettings| Ok((b"out".to_vec(), Vec::new())))),
        write: Some(Box::new(move |path: &str, _: &[u8]| {
            *wrote.borrow_mut().entry(path.into()).or_default() += 1;
            written.borrow_mut().push(path.into());
            Ok(())
        })),
        file_stamp: Some(Box::new(move |path| read.borrow().get(path).map(|&len| crate::FileStamp { len, modified: None }))),
        file_dialog: Some(Box::new(move |_, _, reply| *dialog.borrow_mut() = Some(reply))),
        ..Default::default()
    };
    let mut h = Harness::builder().with_size(egui::vec2(1200.0, 800.0)).with_max_steps(64).build_eframe(|cc| {
        LocalRasterApp::setup_context(&cc.egui_ctx, Default::default());
        let mut app = LocalRasterApp::new(localraster_engine::Session::new(), services);
        app.run("file.new", json!({"width": 8, "height": 8})).unwrap();
        app
    });
    if let Some(path) = path {
        files.changed_by_another_app(path);
        h.state_mut().opened_from(path);
    }
    h.state_mut().run("layer.new.layer", json!({"name": "Ink"})).unwrap();
    h.run_steps(4);
    (h, files)
}

/// Opens the palette and types `text`, which finds the command to run first.
fn find(h: &mut App, text: &str) {
    let ctx = h.ctx.clone();
    crate::menus::invoke(h.state_mut(), &ctx, "edit.search", json!({})).unwrap();
    h.run_steps(2);
    h.event(Event::Text(text.into()));
    h.run_steps(2);
}

/// The key goes down and stays down: the system repeats it.
fn hold(h: &mut App, key: Key) {
    for _ in 0..6 {
        h.key_down(key);
        h.run_steps(1);
    }
}

fn asks(h: &App, owns: fn(&serde_json::Map<String, serde_json::Value>) -> bool) -> bool {
    h.state().ui.dialogs.iter().any(|d| owns(&d.fields))
}

/// The palette runs File › Save, which asks whether to replace a file that another program changed.
#[test]
fn an_enter_held_down_in_the_palette_does_not_replace_a_file_changed_by_another_app() {
    let path = "/pics/a.psd";
    let (mut h, files) = harness(Some(path));
    files.changed_by_another_app(path);
    find(&mut h, "file save");
    hold(&mut h, Key::Enter);
    assert!(files.written.borrow().is_empty(), "the held Enter replaced the file");
    assert!(asks(&h, crate::disk_change_prompt::owns), "the question is still there to read");
    h.key_up(Key::Enter);
    h.run_steps(2);
    assert!(files.written.borrow().is_empty());

    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(*files.written.borrow(), [path], "a new press is an answer");
    assert!(!asks(&h, crate::disk_change_prompt::owns));
}

/// The default button of the question has the focus, so each repeat is also a click of it. Space is the same there.
#[test]
fn a_key_held_down_does_not_answer_save_changes() {
    for key in [Key::Enter, Key::Space] {
        let (mut h, files) = harness(Some("/pics/a.psd"));
        if key == Key::Enter {
            find(&mut h, "file close");
        } else {
            let ctx = h.ctx.clone();
            h.key_down(key);
            h.run_steps(1);
            crate::menus::invoke(h.state_mut(), &ctx, "file.close", json!({})).unwrap();
        }
        hold(&mut h, key);
        assert!(files.written.borrow().is_empty(), "{key:?} held down saved over the file");
        assert_eq!(h.state().session.documents().len(), 1, "{key:?} held down closed the document");
        assert!(h.state().discard.is_some(), "{key:?}: the question is still there to read");
        h.key_up(key);
        h.run_steps(2);

        h.key_press(key);
        h.run_steps(3);
        assert_eq!(*files.written.borrow(), ["/pics/a.psd"], "{key:?}: a new press is an answer");
        assert!(h.state().session.documents().is_empty());
    }
}

/// "No" typed as the question comes up was typed at something else: it throws nothing away.
#[test]
fn a_letter_typed_before_the_question_was_seen_does_not_answer_it() {
    let (mut h, _files) = harness(None);
    let ctx = h.ctx.clone();
    crate::menus::invoke(h.state_mut(), &ctx, "file.close", json!({})).unwrap();
    h.key_press(Key::N);
    h.run_steps(1);
    assert!(h.state().discard.is_some() && h.state().session.documents().len() == 1, "the document went unsaved");
    h.run_steps(1);

    h.key_press(Key::N);
    h.run_steps(2);
    assert!(h.state().session.documents().is_empty(), "a new press is an answer");
}

/// "No" closes a document without saving it, and the next question comes up under the same key.
#[test]
fn a_letter_held_down_answers_one_question_only() {
    let (mut h, _files) = harness(None);
    for _ in 0..2 {
        h.state_mut().run("file.new", json!({"width": 8, "height": 8})).unwrap();
        h.state_mut().run("layer.new.layer", json!({})).unwrap();
    }
    let ctx = h.ctx.clone();
    crate::menus::invoke(h.state_mut(), &ctx, "file.closeAll", json!({})).unwrap();
    h.run_steps(3);
    hold(&mut h, Key::N);
    assert_eq!(h.state().session.documents().len(), 2, "the repeats threw away documents nobody was asked about");
}

/// The click of the focused bin and the default button of its question read the same key.
#[test]
fn enter_on_the_focused_bin_asks_and_the_next_one_deletes() {
    for key in [Key::Enter, Key::Space] {
        let (mut h, _files) = harness(None);
        let layers = |h: &App| h.state().session.active().unwrap().doc.layer_count();
        h.get_by_label("Delete layer").focus();
        h.run_steps(2);
        h.key_down(key);
        h.run_steps(1);
        assert_eq!(layers(&h), 2, "{key:?}: the layer went with no question read");
        assert!(asks(&h, crate::delete_layer_prompt::owns), "{key:?}");
        hold(&mut h, key);
        assert_eq!(layers(&h), 2, "{key:?} held down");
        assert!(asks(&h, crate::delete_layer_prompt::owns), "{key:?} held down");
        h.key_up(key);
        h.run_steps(2);

        h.key_press(Key::Enter);
        h.run_steps(3);
        assert_eq!(layers(&h), 1, "a new press is an answer");
    }
}

/// The options of a format are a question too, each drawn by its own code.
#[test]
fn an_enter_held_down_does_not_take_the_options_of_a_save() {
    type Park = fn(&mut LocalRasterApp, String) -> Result<(), String>;
    let options: [(&str, Park); 4] = [
        ("/pics/a.tga", |app, path| crate::targa_options_ui::park(app, path, true, "file.saveACopy")),
        ("/pics/a.jpg", |app, path| crate::jpeg_options_ui::park(app, path, true, "file.saveACopy")),
        ("/pics/a.dds", |app, path| crate::dds_options_ui::park(app, path, true, "file.saveACopy")),
        ("/pics/a.tif", crate::tiff_options_ui::park),
    ];
    for (path, park) in options {
        let (mut h, files) = harness(None);
        h.key_down(Key::Enter);
        h.run_steps(1);
        park(h.state_mut(), path.into()).unwrap();
        hold(&mut h, Key::Enter);
        assert!(files.written.borrow().is_empty() && h.state().save_options_open(), "{path}: the options were taken unread");
        h.key_up(Key::Enter);
        h.run_steps(1);
        h.key_press(Key::Enter);
        h.run_steps(3);
        assert!(!h.state().save_options_open(), "{path}: a new press is an answer");
        assert_eq!(*files.written.borrow(), [path]);

        // Put up in the pass that has the key.
        park(h.state_mut(), path.into()).unwrap();
        h.key_press(Key::Enter);
        h.run_steps(1);
        assert!(h.state().save_options_open(), "{path}: answered by the key that put them up");
    }
}

/// Enter closes the system's save dialog, whose name the app then changes into that of a file that is already there. The
/// window gets the keyboard back with the key still down.
#[test]
fn the_enter_that_closed_the_save_dialog_does_not_replace_a_file() {
    let (mut h, files) = harness(None);
    files.changed_by_another_app("/pics/kept.psd");
    let ctx = h.ctx.clone();
    crate::menus::invoke(h.state_mut(), &ctx, "file.save", json!({})).unwrap();
    h.run_steps(2);
    assert!(h.state().file_dialog_open());
    h.event(Event::WindowFocused(false));
    h.run_steps(1);
    files.dialog.borrow_mut().take().expect("the save dialog is open").send(Some(FileDialogAnswer::SaveTo("/pics/kept".into())));
    h.event(Event::WindowFocused(true));
    h.run_steps(2);
    assert!(asks(&h, crate::replace_prompt::owns));
    hold(&mut h, Key::Enter);
    assert!(files.written.borrow().is_empty(), "the Enter of the save dialog replaced the file");
    assert!(asks(&h, crate::replace_prompt::owns), "the question is still there to read");
    h.key_up(Key::Enter);
    h.run_steps(1);

    h.key_press(Key::Enter);
    h.run_steps(3);
    assert_eq!(*files.written.borrow(), ["/pics/kept.psd"], "a new press is an answer");
}

/// The key went up before the window had the keyboard back, so nothing says it did.
#[test]
fn enter_answers_again_some_time_after_a_file_dialog() {
    let ctx = egui::Context::default();
    let pass = |time: f64, events: Vec<Event>, dialog: bool| {
        let mut left = 0;
        ctx.run_ui(egui::RawInput { time: Some(time), events, ..Default::default() }, |ui| {
            begin_pass(ui.ctx(), dialog, false);
            left = ui.input(|i| i.num_presses(Key::Enter));
        })
        .textures_delta
        .clear();
        left
    };
    let enter = |pressed| Event::Key { key: Key::Enter, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
    pass(0.0, vec![Event::WindowFocused(false)], true);
    pass(1.0, vec![Event::WindowFocused(true)], false);
    assert_eq!(pass(1.5, vec![enter(true)], false), 0, "it may be the one that closed the dialog");
    assert_eq!(pass(1.6, vec![enter(false), enter(true)], false), 1, "it went up");
    pass(2.0, vec![enter(false), Event::WindowFocused(false)], true);
    pass(3.0, vec![Event::WindowFocused(true)], false);
    assert_eq!(pass(4.3, vec![enter(true)], false), 1, "no key waits this long to repeat");
    // Another program had the keyboard, not a dialog of the app's.
    pass(5.0, vec![enter(false), Event::WindowFocused(false)], false);
    assert_eq!(pass(5.1, vec![Event::WindowFocused(true), enter(true)], false), 1);
}

/// Holding Enter writes blank lines, in a text on the canvas or in a field.
#[test]
fn a_held_enter_still_breaks_lines_while_typing() {
    let ctx = egui::Context::default();
    let presses = |typing: bool| {
        let mut left = 0;
        let enter = Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat: false, modifiers: Modifiers::NONE };
        ctx.run_ui(egui::RawInput { events: vec![enter], ..Default::default() }, |ui| {
            begin_pass(ui.ctx(), false, typing);
            left = ui.input(|i| i.num_presses(Key::Enter));
        })
        .textures_delta
        .clear();
        left
    };
    assert_eq!([presses(false), presses(false), presses(true)], [1, 0, 1], "the press, a repeat, and a repeat while typing");
}

/// The same in a question with a field of several lines: the repeats are line breaks there, and answer nothing.
#[test]
fn a_held_enter_breaks_lines_in_the_field_of_a_question() {
    let ctx = egui::Context::default();
    let mut text = String::new();
    let mut answers = 0;
    let mut pass = |events: Vec<Event>, typing: bool| {
        ctx.run_ui(egui::RawInput { events, ..Default::default() }, |ui| {
            begin_pass(ui.ctx(), false, ui.ctx().text_edit_focused());
            let modal = egui::Id::unique("a question with a text");
            let turn = asking(ui.ctx(), modal);
            egui::Modal::new(modal).show(ui.ctx(), |ui| {
                let field = ui.add(egui::TextEdit::multiline(&mut text).id(egui::Id::unique("several lines")));
                if typing {
                    field.request_focus();
                } else {
                    field.surrender_focus();
                }
            });
            if turn == Turn::Ours && !typing && pressed(ui.ctx()) {
                answers += 1;
            }
        })
        .textures_delta
        .clear();
        (text.matches('\n').count(), answers)
    };
    let enter = |repeat| vec![Event::Key { key: Key::Enter, physical_key: None, pressed: true, repeat, modifiers: Modifiers::NONE }];
    for _ in 0..3 {
        pass(vec![], true);
    }
    assert_eq!(pass(enter(false), true), (1, 0));
    assert_eq!(pass(enter(true), true), (2, 0), "the repeat of a held Enter is a line break");
    assert_eq!(pass(enter(true), true), (3, 0));
    pass(vec![], false);
    assert_eq!(pass(enter(true), false), (3, 0), "with the focus gone it is nothing");
}

/// What is behind the thing that Esc closed: two notices and a selection, in full screen.
fn behind(h: &App) -> (usize, bool, bool) {
    let app = h.state();
    (app.ui.notices.len(), app.ui.view.screen_mode != "standard", app.session.active().unwrap().doc.selection.is_some())
}

fn with_notices_and_a_selection() -> (App, Files) {
    let (mut h, files) = harness(None);
    let app = h.state_mut();
    app.run("select.rect", json!({"x": 1, "y": 1, "width": 4, "height": 4})).unwrap();
    app.ui.notices.clear();
    for title in ["first", "second"] {
        crate::notices::post(app, title, Vec::new(), false, None);
    }
    app.ui.view.screen_mode = "fullScreenWithMenuBar".into();
    h.run_steps(2);
    assert_eq!(behind(&h), (2, true, true));
    (h, files)
}

#[test]
fn a_held_esc_closes_one_thing() {
    let (mut h, _files) = with_notices_and_a_selection();
    for left in [(1, true, true), (0, true, true), (0, false, true), (0, false, false)] {
        hold(&mut h, Key::Escape);
        assert_eq!(behind(&h), left);
        h.key_up(Key::Escape);
        h.run_steps(1);
    }
}

#[test]
fn a_held_esc_that_closes_a_dialog_closes_nothing_behind_it() {
    let (mut h, _files) = with_notices_and_a_selection();
    let ctx = h.ctx.clone();
    crate::menus::invoke(h.state_mut(), &ctx, "file.new", json!({})).unwrap();
    h.run_steps(3);
    assert!(!h.state().ui.dialogs.is_empty());
    hold(&mut h, Key::Escape);
    assert!(h.state().ui.dialogs.is_empty());
    assert_eq!(behind(&h), (2, true, true));
}

/// egui forgets the keys that are down when the window loses the keyboard, so the first repeat after the file dialog arrives
/// as a new press.
#[test]
fn the_esc_that_closed_a_file_dialog_closes_nothing_behind_it() {
    let (mut h, files) = with_notices_and_a_selection();
    let ctx = h.ctx.clone();
    crate::menus::invoke(h.state_mut(), &ctx, "file.open", json!({})).unwrap();
    h.event(Event::WindowFocused(false));
    h.run_steps(2);
    let reply = files.dialog.borrow_mut().take().expect("the file dialog");
    reply.send(None);
    h.event(Event::WindowFocused(true));
    h.run_steps(1);
    hold(&mut h, Key::Escape);
    assert_eq!(behind(&h), (2, true, true));
    h.key_up(Key::Escape);
    h.key_press(Key::Escape);
    h.run_steps(1);
    assert_eq!(behind(&h), (1, true, true), "a new press is an answer");
}
