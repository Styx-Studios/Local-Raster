//! Two questions at once: only the one on top hears the keyboard.

use super::*;
use crate::state::{DialogKind, LayersPanelDialog};

const PATH: &str = "/pics/a.psd";

fn invoke(h: &mut App, id: &str) {
    let ctx = h.ctx.clone();
    crate::menus::invoke_unguarded(h.state_mut(), &ctx, id, json!({})).unwrap();
    h.run_steps(4);
}

/// File Info, with an author typed that its file doesn't have.
fn file_info(h: &mut App) {
    invoke(h, "file.fileInfo");
    h.get_by_role_and_label(egui::accesskit::Role::TextInput, "Author").click();
    h.run_steps(2);
    h.event(Event::Text("Ana".into()));
    h.run_steps(2);
    assert_eq!(h.state().ui.dialogs.last().unwrap().fields["author"], "Ana");
}

/// The unsaved-changes question about closing the document, as its tab's close button asks it.
fn save_changes(h: &mut App) {
    assert!(crate::discard_ui::intercept(h.state_mut(), "file.close", &json!({})));
    h.run_steps(4);
    assert!(h.state().discard.is_some());
}

fn press(h: &mut App, key: Key) {
    h.key_press(key);
    h.run_steps(3);
}

/// The focus on the button `label` of what is open now, for [`focus_again`].
fn button(h: &mut App, label: &str) -> egui::Id {
    h.get_by_role_and_label(egui::accesskit::Role::Button, label).focus();
    h.run_steps(2);
    h.ctx.memory(|m| m.focused()).unwrap_or_else(|| panic!("{label} takes the focus"))
}

fn focus_again(h: &mut App, id: egui::Id) {
    h.ctx.memory_mut(|m| m.request_focus(id));
    h.run_steps(1);
}

/// File Info is as it was left: open, with its text, and nothing of it in the document.
fn assert_file_info_waits(h: &mut App, what: &str) {
    assert!(!h.state().session.journal.iter().any(|(id, p)| id == "file.fileInfo" && p.get("author").is_some()), "{what}: confirmed File Info");
    if !h.state().session.documents().is_empty() {
        assert_eq!(h.state().ui.dialogs.last().map(|d| d.fields["author"].clone()), Some(json!("Ana")), "{what}: closed File Info");
    }
}

/// Enter and Space press Yes, which has the focus, and Esc is Cancel. File Info behind it takes none of them.
#[test]
fn save_changes_over_file_info_is_the_only_one_to_answer() {
    for key in [Key::Enter, Key::Space, Key::Escape] {
        let (mut h, files) = harness(Some(PATH));
        file_info(&mut h);
        save_changes(&mut h);
        press(&mut h, key);
        assert!(h.state().discard.is_none(), "{key:?}: the question on top answers");
        assert_eq!(files.written.borrow().len(), usize::from(key != Key::Escape), "{key:?}");
        assert_file_info_waits(&mut h, &format!("{key:?}"));
        if key == Key::Escape {
            press(&mut h, Key::Escape);
            assert!(h.state().ui.dialogs.is_empty(), "with the question gone, Esc is File Info's again");
        }
    }
}

/// egui presses a focused button on Enter and Space even behind another modal.
#[test]
fn a_focused_button_behind_save_changes_is_not_pressed() {
    for (label, key) in [("OK", Key::Enter), ("OK", Key::Space), ("Cancel", Key::Space)] {
        let (mut h, _files) = harness(Some(PATH));
        file_info(&mut h);
        let id = button(&mut h, label);
        save_changes(&mut h);
        focus_again(&mut h, id);
        press(&mut h, key);
        assert_file_info_waits(&mut h, &format!("{label}, {key:?}"));
    }
}

fn error(h: &mut App) {
    h.state_mut().ui.open_dialog(DialogKind::Error, json!({"message": "No."}).as_object().cloned().unwrap());
}

/// The first key after a question comes up, when egui still takes the one behind it for the top modal: it is no answer to
/// that one.
#[test]
fn the_first_key_after_a_question_comes_up_reaches_nothing_behind_it() {
    for key in [Key::Enter, Key::Space, Key::Escape] {
        let (mut h, _files) = harness(Some(PATH));
        file_info(&mut h);
        let ok = button(&mut h, "OK");
        crate::targa_options_ui::park(h.state_mut(), "/pics/a.tga".into(), true, "file.saveACopy").unwrap();
        h.ctx.memory_mut(|m| m.request_focus(ok));
        h.run_steps(1);
        press(&mut h, key);
        assert_file_info_waits(&mut h, &format!("{key:?}"));

        type Open = fn(&mut App);
        type IsOpen = fn(&LocalRasterApp) -> bool;
        let behind: [(&str, Open, IsOpen); 7] = [
            ("Save changes?", save_changes, |app| app.discard.is_some()),
            ("Targa", |h| crate::targa_options_ui::park(h.state_mut(), "/a.tga".into(), true, "file.saveACopy").unwrap(), |app| app.save_options_open()),
            ("JPEG", |h| crate::jpeg_options_ui::park(h.state_mut(), "/a.jpg".into(), true, "file.saveACopy").unwrap(), |app| app.save_options_open()),
            ("DDS", |h| crate::dds_options_ui::park(h.state_mut(), "/a.dds".into(), true, "file.saveACopy").unwrap(), |app| app.save_options_open()),
            ("TIFF", |h| crate::tiff_options_ui::park(h.state_mut(), "/a.tif".into()).unwrap(), |app| app.save_options_open()),
            (
                "New Group",
                |h| h.state_mut().ui.layers_panel_dialog = Some(LayersPanelDialog::NewGroup("Sky".into())),
                |app| app.ui.layers_panel_dialog.is_some(),
            ),
            ("the Contour Editor", contour_editor, |app| app.ui.dialogs.first().is_some_and(|d| d.fields.contains_key("contourEditor"))),
        ];
        for (what, open, is_open) in behind {
            let (mut h, _files) = harness(Some(PATH));
            open(&mut h);
            h.run_steps(4);
            assert!(is_open(h.state()), "{what}");
            error(&mut h);
            h.run_steps(1);
            press(&mut h, key);
            assert!(is_open(h.state()), "{what}: {key:?} answered it behind the error");
        }
    }
}

/// Layer Style, with the Contour Editor it draws over itself.
fn contour_editor(h: &mut App) {
    invoke(h, "layer.layerStyle.dropShadow");
    let style = h.state_mut().ui.dialogs.last_mut().expect("Layer Style is open");
    assert!(style.kind == DialogKind::LayerStyle);
    style.fields.insert("contourEditor".into(), json!({"effect": "fx1", "key": "contour", "original": "Linear"}));
    h.run_steps(4);
    assert!(h.query_all_by_label("Input:").next().is_some(), "the Contour Editor is open");
}

/// What [`covered`] says of a modal of `egui`'s that isn't one of the app's questions, and of a question that isn't drawn.
#[test]
fn a_modal_of_somebody_else_covers_too() {
    let ctx = egui::Context::default();
    let (ours, other) = (egui::Id::unique("ours"), egui::Id::unique("other"));
    let pass = |draw_ours: bool, draw_other: bool| {
        let mut turn = None;
        ctx.run_ui(egui::RawInput::default(), |ui| {
            let ctx = ui.ctx();
            turn = Some(if draw_ours { Ok(asking(ctx, ours)) } else { Err(covered(ctx, ours)) });
            for id in [(draw_ours, ours), (draw_other, other)].into_iter().filter_map(|(draw, id)| draw.then_some(id)) {
                egui::Modal::new(id).show(ctx, |_| {});
            }
        })
        .textures_delta
        .clear();
        turn.unwrap()
    };
    assert_eq!([pass(true, false), pass(true, false)], [Ok(Turn::New), Ok(Turn::Ours)]);
    for _ in 0..3 {
        let _ = pass(true, true);
    }
    assert_eq!(pass(true, true), Ok(Turn::Covered));
    for _ in 0..3 {
        let _ = pass(true, false);
    }
    assert_eq!(pass(true, false), Ok(Turn::Ours), "the other one is gone");

    for _ in 0..3 {
        let _ = pass(false, true);
    }
    assert_eq!(pass(false, true), Err(true), "with ours not drawn, any other is over it");
    for _ in 0..3 {
        let _ = pass(false, false);
    }
    assert_eq!(pass(false, false), Err(false));
}

/// Tab walks the answers, not the fields of the dialog behind them.
#[test]
fn tab_walks_save_changes_over_file_info() {
    let (mut h, _files) = harness(Some(PATH));
    file_info(&mut h);
    let behind = h.ctx.memory(|m| m.top_modal_layer());
    save_changes(&mut h);
    let yes = h.ctx.memory(|m| m.focused());
    press(&mut h, Key::Tab);
    assert_ne!(h.ctx.memory(|m| m.focused()), yes, "Tab moves to another answer");
    for _ in 0..4 {
        let focused = h.ctx.memory(|m| m.focused()).expect("something has the focus");
        assert_ne!(Some(h.ctx.read_response(focused).unwrap().layer_id), behind, "the focus went behind the question");
        press(&mut h, Key::Tab);
    }
}

/// The options of a save, each drawn by its own code.
#[test]
fn the_options_of_a_save_over_file_info_are_the_only_ones_to_answer() {
    type Park = fn(&mut LocalRasterApp, String) -> Result<(), String>;
    let options: [(&str, Park); 4] = [
        ("/pics/a.tga", |app, path| crate::targa_options_ui::park(app, path, true, "file.saveACopy")),
        ("/pics/a.jpg", |app, path| crate::jpeg_options_ui::park(app, path, true, "file.saveACopy")),
        ("/pics/a.dds", |app, path| crate::dds_options_ui::park(app, path, true, "file.saveACopy")),
        ("/pics/a.tif", crate::tiff_options_ui::park),
    ];
    for (path, park) in options {
        for key in [Key::Enter, Key::Escape] {
            let (mut h, files) = harness(Some(PATH));
            file_info(&mut h);
            let ok = button(&mut h, "OK");
            park(h.state_mut(), path.into()).unwrap();
            h.run_steps(4);
            // Nothing in the options takes the focus by itself: it is still on the OK behind them.
            focus_again(&mut h, ok);
            press(&mut h, key);
            assert!(!h.state().save_options_open(), "{path}, {key:?}");
            assert_eq!(files.written.borrow().len(), usize::from(key == Key::Enter), "{path}, {key:?}");
            assert_file_info_waits(&mut h, &format!("{path}, {key:?}"));

            // And the other way around: a dialog that comes up over them.
            park(h.state_mut(), path.into()).unwrap();
            h.run_steps(4);
            let count = h.state().ui.dialogs.len();
            error(&mut h);
            h.run_steps(4);
            press(&mut h, key);
            assert_eq!(h.state().ui.dialogs.len(), count, "{path}, {key:?}: the error is read");
            assert!(h.state().save_options_open(), "{path}, {key:?}: the options behind it took the key");
        }
    }
}

/// An error that comes up over the question about unsaved changes.
#[test]
fn an_error_over_save_changes_is_the_only_one_to_answer() {
    for key in [Key::Enter, Key::Space, Key::Escape, Key::N, Key::C] {
        let (mut h, files) = harness(Some(PATH));
        save_changes(&mut h);
        error(&mut h);
        h.run_steps(4);
        press(&mut h, key);
        assert!(h.state().discard.is_some() && files.written.borrow().is_empty(), "{key:?} answered the question behind the error");
        if matches!(key, Key::Enter | Key::Escape) {
            assert!(h.state().ui.dialogs.is_empty(), "{key:?}: the error is read");
            press(&mut h, Key::Enter);
            assert_eq!(*files.written.borrow(), [PATH], "the question is the one on top again");
        }
    }
}

/// The Contour Editor is drawn from inside Layer Style, which is behind it.
#[test]
fn an_error_layer_style_and_its_contour_editor_answer_one_at_a_time() {
    for key in [Key::Enter, Key::Escape] {
        let (mut h, _files) = harness(None);
        contour_editor(&mut h);
        error(&mut h);
        h.run_steps(4);
        let open = |h: &App| (h.state().ui.dialogs.len(), h.state().ui.dialogs.first().is_some_and(|d| d.fields.contains_key("contourEditor")));
        for left in [(1, true), (1, false), (0, false)] {
            press(&mut h, key);
            assert_eq!(open(&h), left, "{key:?}");
        }
    }
}

/// The dialogs of the Layers panel.
#[test]
fn save_changes_over_a_dialog_of_the_layers_panel_is_the_only_one_to_answer() {
    for key in [Key::Escape, Key::Space] {
        let (mut h, _files) = harness(Some(PATH));
        h.state_mut().ui.layers_panel_dialog = Some(LayersPanelDialog::NewGroup("Sky".into()));
        h.run_steps(4);
        let ok = button(&mut h, "OK");
        save_changes(&mut h);
        focus_again(&mut h, ok);
        press(&mut h, key);
        assert!(h.state().ui.layers_panel_dialog.is_some(), "{key:?} answered the dialog behind the question");
        assert_eq!(h.state().session.documents()[0].doc.layer_count(), 2, "{key:?}");
    }
}

/// Esc in one of them is its Cancel, not the canvas's Deselect.
#[test]
fn esc_in_a_dialog_of_the_layers_panel_leaves_the_selection() {
    let (mut h, _files) = harness(None);
    h.state_mut().run("select.all", json!({})).unwrap();
    h.state_mut().ui.layers_panel_dialog = Some(LayersPanelDialog::NewGroup("Sky".into()));
    h.run_steps(4);
    press(&mut h, Key::Escape);
    assert!(h.state().ui.layers_panel_dialog.is_none());
    assert!(h.state().session.active().unwrap().doc.selection.is_some());
}

/// A job that runs until it is cancelled, with its progress up.
fn working(h: &mut App) -> localraster_engine::jobs::JobId {
    h.state_mut().background_jobs = true;
    let job = h.state_mut().session.start_job(
        "test.slow",
        json!({}),
        "Slow Filter",
        true,
        |ctx| loop {
            ctx.check()?;
            std::thread::sleep(std::time::Duration::from_millis(1));
        },
        |_, ()| Ok(json!({})),
    );
    let Ok(localraster_engine::jobs::Started::Job(id)) = job else { panic!("ran inline") };
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while h.query_by_label("Esc to cancel").is_none() {
        assert!(std::time::Instant::now() < deadline, "the progress never came up");
        std::thread::sleep(std::time::Duration::from_millis(20));
        h.run_steps(1);
    }
    h.run_steps(3);
    id
}

/// The progress of a job hears Esc before anything is drawn.
#[test]
fn a_question_and_the_progress_of_a_job_never_share_a_key() {
    // The question on top: Esc is its Cancel, and the work goes on.
    let (mut h, _files) = harness(Some(PATH));
    let job = working(&mut h);
    save_changes(&mut h);
    press(&mut h, Key::Escape);
    assert!(h.state().discard.is_none(), "Esc is the question's");
    assert!(h.state().session.job(job).is_some(), "Esc cancelled the work behind the question");
    press(&mut h, Key::Escape);
    assert!(h.state().session.job(job).is_none(), "with the question gone it is the work's again");

    // The progress on top: Enter and Space press nothing behind it, and Esc ends the work alone.
    for key in [Key::Enter, Key::Space, Key::Escape] {
        let (mut h, _files) = harness(Some(PATH));
        file_info(&mut h);
        let ok = button(&mut h, "OK");
        let job = working(&mut h);
        focus_again(&mut h, ok);
        press(&mut h, key);
        assert_eq!(h.state().session.job(job).is_none(), key == Key::Escape, "{key:?}");
        assert_file_info_waits(&mut h, &format!("{key:?} under the progress"));
        h.state_mut().session.cancel_all_jobs();

        let (mut h, files) = harness(Some(PATH));
        save_changes(&mut h);
        let job = working(&mut h);
        press(&mut h, key);
        assert_eq!(h.state().session.job(job).is_none(), key == Key::Escape, "{key:?}");
        assert!(h.state().discard.is_some() && files.written.borrow().is_empty(), "{key:?} answered the question under the progress");
        h.state_mut().session.cancel_all_jobs();
    }
}

/// The windows that ask something without being modal: the workspaces', and the warning of a GPU that failed.
#[test]
fn a_window_that_asks_hears_nothing_under_a_question() {
    type Open = fn(&mut LocalRasterApp);
    type IsOpen = fn(&LocalRasterApp) -> bool;
    let windows: [(&str, &str, Open, IsOpen); 2] = [
        (
            "the workspaces' window",
            "Cancel",
            |app| app.ui.shell.dialog = Some(("newWorkspace".into(), Default::default())),
            |app| app.ui.shell.dialog.is_some(),
        ),
        ("the GPU warning", "Keep Using CPU", |app| crate::gpu_status::queue_fallback_notice(app, "lost"), |app| app.ui.gpu_fallback_notice.is_some()),
    ];
    for (what, label, open, is_open) in windows {
        let (mut h, _files) = harness(Some(PATH));
        open(h.state_mut());
        h.run_steps(4);
        let id = button(&mut h, label);
        error(&mut h);
        h.run_steps(4);
        focus_again(&mut h, id);
        press(&mut h, Key::Space);
        assert!(is_open(h.state()), "{what}: pressed behind the error");
        press(&mut h, Key::Escape);
        assert!(h.state().ui.dialogs.is_empty());
        focus_again(&mut h, id);
        press(&mut h, Key::Space);
        assert!(!is_open(h.state()), "{what}: with the error gone, its button is pressed");
    }
}
