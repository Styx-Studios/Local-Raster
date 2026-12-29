//! What holds an update back, what leaves before the question about saving, and what the end of the session writes.

use std::sync::{Arc, Mutex};
use std::time::Duration;

use eframe::App as _;
use eframe::{SessionEndPhase, SessionEnding};
use egui_kittest::kittest::Queryable as _;
use localraster_engine::Session;
use serde_json::json;

use super::*;
use crate::Services;
use crate::state::{Dialog, DialogKind, Tool};

/// An app with a saved document, and an updater whose folders are the test's.
fn app_with(services: Services) -> LocalRasterApp {
    let updater = Updater::new(&crate::UPDATE_APP, "0.0.1").with_paths(craft_update::Paths::under(&crate::test_temp::temp_dir()));
    let mut app = LocalRasterApp::new(Session::new(), Services { updater: Some(updater), ..services });
    app.run("file.new", json!({"width": 32, "height": 32})).unwrap();
    app.sync_views();
    app
}

fn app() -> LocalRasterApp {
    app_with(Services::default())
}

fn change(app: &mut LocalRasterApp) {
    app.run("edit.fill", json!({"color": "#ff0000"})).unwrap();
}

/// Whether the frame lets an update start: what the card is told.
fn can_start(app: &mut LocalRasterApp) -> bool {
    can_start_in(app, &egui::Context::default(), egui::RawInput::default())
}

fn can_start_in(app: &mut LocalRasterApp, ctx: &egui::Context, input: egui::RawInput) -> bool {
    held_by(app, ctx, input).is_none()
}

/// What the card is told to refuse an update with.
fn held_by(app: &mut LocalRasterApp, ctx: &egui::Context, input: egui::RawInput) -> Option<String> {
    let mut told = None;
    let mut output = ctx.run_ui(input, |ui| {
        app.update_step(ui.ctx(), |_, _, held_by| {
            told = Some(held_by.map(str::to_string));
            Action::None
        });
    });
    output.textures_delta.clear();
    told.expect("the card was not drawn")
}

fn dialog(kind: DialogKind) -> Dialog {
    Dialog { id: 1, kind, fields: Default::default() }
}

#[test]
fn an_update_starts_when_nothing_is_open() {
    let mut app = app();
    assert!(can_start(&mut app));
    // What tells or shows, and what the crop tool shows by itself, holds nothing.
    app.ui.dialogs = vec![dialog(DialogKind::About), dialog(DialogKind::Error)];
    assert!(can_start(&mut app), "a notice");
    app.ui.dialogs.clear();
    app.ui.tool = Tool::Crop;
    crate::crop_ui::ensure_frame(&mut app);
    assert!(app.ui.crop_rect.is_some());
    assert!(can_start(&mut app), "the untouched crop frame");
}

/// The box of a free transform, taken off the screen again.
fn frame(app: &mut LocalRasterApp) -> crate::state::TransformSession {
    app.run("select.rect", json!({"x": 4, "y": 4, "width": 8, "height": 8})).unwrap();
    let st = app.session.active_mut().unwrap();
    st.saved_revision = st.revision;
    crate::transform_tool::begin(app, &egui::Context::default()).unwrap();
    let frame = app.ui.transform.take().unwrap();
    assert!(can_start(app), "only what the case adds holds");
    frame
}

/// Counts the document as saved, so that only what the case adds afterwards can hold.
fn saved(app: &mut LocalRasterApp) {
    let st = app.session.active_mut().unwrap();
    st.saved_revision = st.revision;
    assert!(can_start(app), "only what the case adds holds");
}

/// A raw file opened a moment ago.
fn raw_file(app: &LocalRasterApp) -> crate::camera_raw_ui::RawOpen {
    crate::camera_raw_ui::RawOpen {
        document: app.session.active().unwrap().doc.id,
        name: "a.dng".into(),
        path: None,
        bytes: None,
        developed_with: Default::default(),
        demosaic: Default::default(),
    }
}

/// Opens a full-window tool over a document without changes.
fn invoke(app: &mut LocalRasterApp, command: &str) {
    change(app);
    saved(app);
    crate::menus::invoke(app, &egui::Context::default(), command, json!({})).unwrap();
    assert!(!app.has_unsaved_work());
}

#[test]
fn an_update_waits_for_everything_a_close_would_lose() {
    type Case = (&'static str, fn(&mut LocalRasterApp));
    let cases: &[Case] = &[
        ("a changed document", change),
        ("a changed document behind another", |app| {
            change(app);
            app.run("file.new", json!({"width": 8, "height": 8})).unwrap();
        }),
        ("a new document's dialog", |app| app.ui.dialogs.push(dialog(DialogKind::NewDocument))),
        ("a command's dialog", |app| app.ui.dialogs.push(dialog(DialogKind::Command))),
        ("the layer styles", |app| app.ui.dialogs.push(dialog(DialogKind::LayerStyle))),
        ("a layers panel dialog", |app| app.ui.layers_panel_dialog = Some(crate::state::LayersPanelDialog::NewLayer("Sky".into()))),
        ("the spelling", |app| app.ui.type_panels.spell = Some(Default::default())),
        ("an analysis dialog", |app| app.ui.analysis.dialog = Some(("rulerTool".into(), Default::default()))),
        ("a workspace dialog", |app| app.ui.shell.dialog = Some(("newWorkspace".into(), Default::default()))),
        ("a free transform", |app| {
            app.run("select.rect", json!({"x": 4, "y": 4, "width": 8, "height": 8})).unwrap();
            // Only the box holds: the selection is saved.
            let st = app.session.active_mut().unwrap();
            st.saved_revision = st.revision;
            crate::transform_tool::begin(app, &egui::Context::default()).unwrap();
            assert!(app.ui.transform.is_some() && !app.has_unsaved_work());
        }),
        ("a drag of a layer's text", |app| {
            let frame = frame(app);
            let gesture = crate::transform_tool::Gesture { hit: crate::transform_tool::Hit::Inside, start: [0.0; 2], quad0: [[0.0; 2]; 4], pivot0: [0.0; 2] };
            app.ui.type_transform =
                Some(crate::state::TypeTransform { document: 1, revision: 1, original: localraster_geom::Affine::IDENTITY, frame, gesture });
        }),
        ("the box on a moved area", |app| {
            let frame = frame(app);
            app.ui.cam_transform = Some(crate::state::CamTransform { document: 1, revision: 1, offset: [0, 0], frame, gesture: None });
        }),
        ("text being typed", |app| {
            app.ui.text_edit = Some(crate::state::TextEdit {
                layer: 1,
                document: None,
                caret: 0,
                anchor: 0,
                session: "typing".into(),
                created: true,
                mask: false,
                dragging: false,
                resize: None,
                preedit: None,
            });
        }),
        ("a path of the pen", |app| app.ui.pen = Some(Default::default())),
        ("Camera Raw", |app| invoke(app, "filter.cameraRaw")),
        ("Adaptive Wide Angle", |app| invoke(app, "filter.adaptiveWideAngle")),
        ("the filter gallery", |app| invoke(app, "filter.filterGallery")),
        ("a file dialog", |app| {
            app.services.file_dialog = Some(Box::new(|_, _, _| {}));
            app.ask_folder(|_, _| Ok(json!({}))).unwrap();
        }),
        ("the options of a TIFF", |app| crate::tiff_options_ui::park(app, "a.tif".into()).unwrap()),
        ("a file with a question before it opens", |app| {
            let doc = (*app.session.active().unwrap().doc).clone();
            app.held_opens.push_back(crate::open_prompt::Held {
                doc,
                read_only: false,
                damage_pending: true,
                name: "a.psd".into(),
                path: None,
                warnings: Vec::new(),
                bytes: None,
                slot: None,
                question: None,
                policy_applied: false,
            });
        }),
        ("presets with a question before they are added", |app| {
            app.held_preset_import = Some(crate::preset_group_prompt::Held { cmd: "brush.import", what: "brushes", stem: "a".into(), params: json!({}) });
        }),
        ("a command waiting for an answer", |app| app.pending_after_prompt = Some(("file.save".into(), json!({})))),
        ("a dropped file to be placed", |app| app.drop_places.push_back(crate::file_open::DropPlace::Bytes("a.png".into(), Vec::new()))),
        ("a crop", |app| {
            app.ui.tool = Tool::Crop;
            crate::crop_ui::ensure_frame(app);
            app.crop.default_frame = false;
        }),
        ("a perspective crop", |app| app.pcrop.clicks.push([1.0, 1.0])),
        ("a polygonal lasso", |app| {
            app.ui.tool = Tool::PolygonLasso;
            app.ui.polygon.push([1.0, 1.0]);
        }),
        ("a magnetic lasso", |app| {
            app.ui.magnetic.path = vec![[1.0, 1.0], [9.0, 9.0]];
            app.ui.magnetic.anchors = vec![0];
        }),
        ("a gallery of filters or another full-window tool", |app| {
            app.run("edit.fill", json!({"color": "#00ff00"})).unwrap();
            let st = app.session.active_mut().unwrap();
            st.saved_revision = st.revision;
            crate::menus::invoke(app, &egui::Context::default(), "filter.liquify", json!({})).unwrap();
            assert!(app.distort.active() && !app.has_unsaved_work());
        }),
        ("strokes of the Remove tool that wait for Enter", |app| {
            app.ui.tool = Tool::Remove;
            app.ui.tool_options.remove_after_each_stroke = false;
            crate::retouch_ui::remove_pending_add(app, &[[2.0, 2.0, 1.0], [9.0, 9.0, 1.0]]);
            assert!(crate::retouch_ui::remove_pending_live(app) && !app.session.active().unwrap().is_dirty());
        }),
        ("the box of the symmetry", |app| {
            app.ui.tool = Tool::Brush;
            app.run("paint.setSymmetry", json!({"mode": "vertical"})).unwrap();
            saved(app);
            crate::symmetry_ui::begin(app).unwrap();
            assert!(app.ui.symmetry_transform.is_some() && !app.has_unsaved_work());
        }),
        ("a raw file about to open in Camera Raw", |app| app.pending_raw_open = Some(raw_file(app))),
        ("a raw file between two steps of its development", |app| {
            let raw = raw_file(app);
            app.raw_redevelop.push(crate::camera_raw_ui::Redevelop::landed(raw));
            assert!(app.session.jobs().is_empty());
        }),
        ("the choice of a program for an SVG", |app| {
            const SVG: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="8"><rect width="12" height="8" fill="red"/></svg>"#;
            app.services.open_external_svg = Some(Box::new(|_, _| Err("no program is started by a test".into())));
            localraster_engine::file_cmds::place_bytes(&mut app.session, "a.svg", SVG.to_vec(), None, &json!({"smartObject": true})).unwrap();
            app.sync_views();
            saved(app);
            crate::smart_svg_ui::intercept(app, "layer.smartObjects.editContents", &json!({})).unwrap().unwrap();
            assert!(app.smart_svg.modal_open() && !app.has_unsaved_work());
        }),
        ("a question about unsaved changes", |app| {
            change(app);
            assert!(crate::discard_ui::intercept(app, "file.close", &json!({})));
            app.allow_close = true;
        }),
    ];
    for (what, open) in cases {
        let mut app = app();
        open(&mut app);
        assert!(!can_start(&mut app), "{what}: the update closes over it");
    }
}

#[test]
fn an_update_waits_while_the_pointer_is_down_and_while_a_name_is_typed() {
    let mut app = app();
    let ctx = egui::Context::default();
    let press = egui::Event::PointerButton { pos: egui::pos2(5.0, 5.0), button: egui::PointerButton::Primary, pressed: true, modifiers: Default::default() };
    let input = egui::RawInput { events: vec![egui::Event::PointerMoved(egui::pos2(5.0, 5.0)), press], ..Default::default() };
    assert!(!can_start_in(&mut app, &ctx, input), "a stroke in progress");

    let ctx = egui::Context::default();
    let mut name = String::from("Sky");
    let mut output = ctx.run_ui(egui::RawInput::default(), |ui| ui.text_edit_singleline(&mut name).request_focus());
    output.textures_delta.clear();
    assert_eq!(app.open_work(&egui::Context::default(), Instant::now()), None);
    assert!(app.open_work(&ctx, Instant::now()).is_some_and(|says| says.starts_with("Finish")), "a name being typed");
}

const SENTENCES: [&str; 4] = [
    "Answer or close the open dialog first; the update restarts the app.",
    "Finish or cancel what you are drawing or typing first; the update restarts the app.",
    "Save or close your documents first; the update restarts the app.",
    "Wait for the work in progress to finish first; the update restarts the app.",
];

/// The card says what to do about what holds the update: "your open work" sent people to look for a document to save. With
/// more than one thing, the one on top: a dialog can only be left first.
#[test]
fn the_card_says_what_holds_the_update() {
    let says = |open: fn(&mut LocalRasterApp)| {
        let mut app = app();
        open(&mut app);
        held_by(&mut app, &egui::Context::default(), egui::RawInput::default()).unwrap()
    };
    let [dialog_open, drawing, unsaved, _] = SENTENCES;
    assert_eq!(says(|app| app.ui.dialogs.push(dialog(DialogKind::Command))), dialog_open);
    assert_eq!(says(|app| app.ui.pen = Some(Default::default())), drawing);
    assert_eq!(says(change), unsaved);
    let another_tab = |app: &mut LocalRasterApp| {
        app.ui.tool = Tool::Remove;
        app.ui.tool_options.remove_after_each_stroke = false;
        crate::retouch_ui::remove_pending_add(app, &[[2.0, 2.0, 1.0], [9.0, 9.0, 1.0]]);
        app.run("file.new", json!({"width": 8, "height": 8})).unwrap();
        let st = app.session.active_mut().unwrap();
        st.saved_revision = st.revision;
        assert!(!crate::retouch_ui::remove_pending_live(app) && app.session.documents().iter().all(|d| !d.is_dirty()));
    };
    assert_eq!(says(another_tab), unsaved, "strokes that wait on a tab that isn't in front");
    let both = |app: &mut LocalRasterApp| {
        change(app);
        app.ui.pen = Some(Default::default());
    };
    assert_eq!(says(both), drawing);
    assert_eq!(
        says(|app| {
            change(app);
            app.ui.pen = Some(Default::default());
            app.ui.dialogs.push(dialog(DialogKind::Command));
        }),
        dialog_open
    );
}

#[test]
fn what_holds_the_update_is_said_in_every_language() {
    use crate::i18n::{Lang, has};
    for lang in Lang::all().filter(|lang| lang.code() != "en") {
        for sentence in SENTENCES {
            assert!(has(lang, sentence), "{}: {sentence}", lang.code());
        }
    }
}

/// Work on another thread ends by itself, but not always: a driver or a network folder that never answers must not hold
/// every update from then on.
#[test]
fn work_that_stops_moving_holds_an_update_for_ten_minutes_only() {
    let mut app = app();
    let (release, wait) = std::sync::mpsc::channel::<()>();
    let work = move |ctx: &localraster_engine::jobs::JobCtx| {
        ctx.progress(0.5, "Sending");
        let _ = wait.recv_timeout(Duration::from_secs(20));
        Ok(())
    };
    app.session.start_job("file.print", json!({}), "Print", false, work, |_, ()| Ok(json!({}))).unwrap();
    // Until the worker has said what it says.
    while app.session.jobs().iter().any(|job| job.progress < 0.5) {
        std::thread::sleep(Duration::from_millis(1));
    }
    let ctx = egui::Context::default();
    let start = Instant::now();
    assert!(app.open_work(&ctx, start).is_some_and(|says| says.starts_with("Wait")));
    assert!(app.open_work(&ctx, start + Duration::from_secs(9 * 60)).is_some());
    assert_eq!(app.open_work(&ctx, start + Duration::from_secs(11 * 60)), None, "it has not moved for eleven minutes");
    drop(release);
}

fn a_release() -> craft_update::Release {
    // No file of it is for any system: not even an app that forgets to refuse gets to the network or to a file.
    let nothing = craft_update::Asset { name: "nothing.txt".into(), size: 0, url: String::new(), sha256: None };
    craft_update::Release {
        tag: "v99.0.0".into(),
        version: None,
        name: "Local Raster v99.0.0".into(),
        published_at: None,
        html_url: "https://example.invalid/v99.0.0".into(),
        notes: String::new(),
        prerelease: false,
        assets: vec![nothing],
    }
}

fn updater(app: &mut LocalRasterApp) -> &mut Updater {
    app.updates_rt.updater.as_mut().unwrap()
}

/// The real card, as each frame shows it: over open work that is no document, UPDATE AND RESTART is refused and nothing
/// is installed.
///
/// A program run by cargo is offered only the download, unless a variable says otherwise, and a debug build alone reads
/// it: the test runs itself again with that variable.
#[cfg(debug_assertions)]
#[test]
fn the_update_card_of_the_frame_refuses_over_open_work() {
    const NAME: &str = "closing::tests::the_update_card_of_the_frame_refuses_over_open_work";
    if std::env::var_os(craft_update::self_update::DEV_VAR).is_none() {
        let mut again = std::process::Command::new(std::env::current_exe().unwrap());
        again.args(["--exact", NAME, "--nocapture"]).env(craft_update::self_update::DEV_VAR, "1").env_remove("CRAFT_UPDATE_TEST_DIR");
        let again = again.output().unwrap();
        let said = String::from_utf8_lossy(&again.stdout);
        assert!(again.status.success() && said.contains("1 passed"), "{said}\n{}", String::from_utf8_lossy(&again.stderr));
        return;
    }
    let mut app = app();
    app.ui.tool = Tool::PolygonLasso;
    let mut h = egui_kittest::Harness::builder().with_size(egui::vec2(1280.0, 900.0)).build_eframe(move |cc| {
        LocalRasterApp::setup_context(&cc.egui_ctx, Default::default());
        app
    });
    h.run_steps(3);
    let doc = h.state().session.active().map(|st| st.doc.id);
    h.state_mut().ui.polygon_doc = doc;
    h.state_mut().ui.polygon.push([1.0, 1.0]);
    updater(h.state_mut()).offer(a_release());
    h.run_steps(3);
    h.get_by_label("UPDATE AND RESTART").click();
    h.run_steps(3);
    assert!(!h.state().ui.polygon.is_empty() && !h.state().has_unsaved_work());
    h.get_by_label_contains("Finish or cancel what you are drawing or typing first");
}

/// The offer is drawn over everything: it goes before the app asks whether to save, whichever command closes.
#[test]
fn the_offer_of_an_update_leaves_before_the_question_about_saving() {
    type Way = (&'static str, fn(&mut LocalRasterApp));
    let ways: [Way; 4] = [
        ("Close", |app| assert!(crate::discard_ui::intercept(app, "file.close", &json!({})))),
        ("Close All", |app| assert!(crate::discard_ui::intercept(app, "file.closeAll", &json!({})))),
        ("Revert", |app| assert!(crate::discard_ui::intercept(app, "file.revert", &json!({})))),
        // By itself, without the card's turn: the card goes on its own when it is drawn in the pass that closes.
        ("The window", |app| {
            let mut input = egui::RawInput::default();
            input.viewports.entry(egui::ViewportId::ROOT).or_default().events.push(egui::ViewportEvent::Close);
            let mut output = egui::Context::default().run_ui(input, |ui| crate::discard_ui::guard_window_close(app, ui.ctx()));
            output.textures_delta.clear();
            let commands = &output.viewport_output[&egui::ViewportId::ROOT].commands;
            assert!(commands.contains(&egui::ViewportCommand::CancelClose), "the window goes with the changes");
        }),
    ];
    for (way, close) in ways {
        let mut app = app();
        change(&mut app);
        updater(&mut app).offer(a_release());
        assert!(updater(&mut app).prompt_open());
        close(&mut app);
        assert!(app.discard.is_some() && !updater(&mut app).prompt_open(), "{way}");
    }
}

/// What a recovery service was given, and what it answers.
#[derive(Clone, Default)]
struct Recovery {
    log: Arc<Mutex<Vec<String>>>,
    /// How many of the next writes, and of the next deletions, are refused.
    refuse: Arc<Mutex<u32>>,
}

impl Recovery {
    fn services(&self) -> Services {
        let (write, discard) = (self.clone(), self.clone());
        Services {
            autosave: Some(Box::new(move |doc, revision, _| write.answer(format!("write {} {revision}", doc.id.0)))),
            discard_autosave: Some(Box::new(move |id| discard.answer(format!("discard {id}")))),
            ..Default::default()
        }
    }

    fn answer(&self, what: String) -> Result<(), String> {
        let mut refuse = self.refuse.lock().unwrap();
        self.log.lock().unwrap().push(what);
        if *refuse == 0 {
            return Ok(());
        }
        *refuse -= 1;
        Err("the disk is full".into())
    }

    fn take(&self) -> Vec<String> {
        std::mem::take(&mut *self.log.lock().unwrap())
    }
}

fn session_end(app: &mut LocalRasterApp, phase: SessionEndPhase) {
    app.on_session_end(&SessionEnding::new(phase));
}

#[test]
fn the_end_of_the_session_writes_every_changed_document_for_recovery() {
    let recovery = Recovery::default();
    let mut app = app_with(recovery.services());
    change(&mut app);
    app.run("file.new", json!({"width": 8, "height": 8})).unwrap();
    change(&mut app);
    app.run("file.new", json!({"width": 9, "height": 9})).unwrap();
    let expected: Vec<_> = app.session.documents()[..2].iter().map(|d| format!("write {} {}", d.doc.id.0, d.revision)).collect();
    session_end(&mut app, SessionEndPhase::Query);
    assert_eq!(recovery.take(), expected, "the unchanged document is not written");
    // The same again has nothing to add.
    session_end(&mut app, SessionEndPhase::Ending);
    assert_eq!(recovery.take(), Vec::<String>::new());
    // It goes on, and a later change is written by the next end.
    session_end(&mut app, SessionEndPhase::Cancelled);
    assert_eq!(recovery.take(), Vec::<String>::new());
    assert!(app.has_unsaved_work() && app.discard.is_none(), "nothing was asked, and nothing counts as saved");
    app.session.set_active(0);
    change(&mut app);
    session_end(&mut app, SessionEndPhase::Ending);
    assert_eq!(recovery.take().len(), 1);
}

#[test]
fn a_refused_copy_is_tried_once_in_each_phase() {
    let recovery = Recovery::default();
    let mut app = app_with(recovery.services());
    change(&mut app);
    *recovery.refuse.lock().unwrap() = 1;
    session_end(&mut app, SessionEndPhase::Query);
    assert_eq!(recovery.take().len(), 1);
    session_end(&mut app, SessionEndPhase::Ending);
    assert_eq!(recovery.take().len(), 1, "the phase that follows tries again");
}

/// A writer that never answers holds the end of the session for a moment only.
#[test]
fn a_writer_that_never_answers_does_not_hold_the_end_of_the_session() {
    let recovery = Recovery::default();
    let mut app = app_with(Services { autosave_results: Some(Box::new(Vec::new)), ..recovery.services() });
    change(&mut app);
    let start = Instant::now();
    session_end(&mut app, SessionEndPhase::Query);
    assert_eq!(recovery.take().len(), 1);
    // It is still being written: no second copy of the same revision is asked for.
    session_end(&mut app, SessionEndPhase::Ending);
    assert_eq!(recovery.take(), Vec::<String>::new());
    // A newer change is asked for all the same: the writer keeps the newest of what waits.
    change(&mut app);
    let newest = app.session.active().map(|d| format!("write {} {}", d.doc.id.0, d.revision)).unwrap();
    crate::prefs_ui::queue_recovery_copies(&mut app);
    assert_eq!(recovery.take(), [newest]);
    // The system gives both phases about five seconds together.
    assert!(start.elapsed() < Duration::from_secs(4), "{:?}", start.elapsed());
}

/// The time the preferences take comes out of the phase's own, not on top of it.
#[test]
fn slow_preferences_do_not_add_to_the_wait_for_the_copies() {
    let save_prefs: crate::services::SaveTextFn = Box::new(|_: &str| {
        std::thread::sleep(Duration::from_millis(1300));
        Err("another program holds the file".into())
    });
    let services = Services { autosave_results: Some(Box::new(Vec::new)), save_prefs: Some(save_prefs), ..Recovery::default().services() };
    let mut app = app_with(services);
    change(&mut app);
    app.ui.tool = Tool::Eraser;
    let start = Instant::now();
    session_end(&mut app, SessionEndPhase::Query);
    session_end(&mut app, SessionEndPhase::Ending);
    assert!(start.elapsed() < Duration::from_secs(4), "{:?}", start.elapsed());
}

/// Preferences › File Handling › Autosave off stops the timer, not this: the session ends without a question, and the
/// changed document would be lost.
#[test]
fn the_end_of_the_session_writes_the_copy_with_autosave_off_too() {
    let recovery = Recovery::default();
    let mut app = app_with(recovery.services());
    app.run("prefs.set", json!({"path": "fileHandling.autosave", "value": false})).unwrap();
    change(&mut app);
    session_end(&mut app, SessionEndPhase::Query);
    assert_eq!(recovery.take().len(), 1);
    session_end(&mut app, SessionEndPhase::Ending);
    assert_eq!(recovery.take(), Vec::<String>::new(), "nothing changed since the first phase");
}

#[test]
fn the_end_of_the_session_keeps_the_preferences() {
    let saved: Arc<Mutex<Vec<String>>> = Arc::default();
    let log = saved.clone();
    let save_prefs: crate::services::SaveTextFn = Box::new(move |text: &str| {
        log.lock().unwrap().push(text.to_string());
        Ok(())
    });
    let mut app = app_with(Services { save_prefs: Some(save_prefs), ..Default::default() });
    app.ui.tool = Tool::Eraser;
    session_end(&mut app, SessionEndPhase::Query);
    let written = saved.lock().unwrap().last().cloned().expect("the preferences were not written");
    let written: serde_json::Value = serde_json::from_str(&written).unwrap();
    assert_eq!(written["selectedTool"], serde_json::to_value(Tool::Eraser).unwrap());
    let writes = saved.lock().unwrap().len();
    session_end(&mut app, SessionEndPhase::Ending);
    assert_eq!(saved.lock().unwrap().len(), writes, "the second phase wrote the same again");
}

/// A recovery copy that could not be deleted once its document was saved would come back on the next start as unsaved
/// work: it is tried again.
#[test]
fn a_recovery_copy_that_could_not_be_deleted_is_tried_again() {
    let recovery = Recovery::default();
    let mut app = app_with(recovery.services());
    change(&mut app);
    session_end(&mut app, SessionEndPhase::Query);
    session_end(&mut app, SessionEndPhase::Cancelled);
    recovery.take();
    let id = app.session.active().unwrap().doc.id.0;
    app.run("file.close", json!({})).unwrap();
    *recovery.refuse.lock().unwrap() = 1;
    let ctx = egui::Context::default();
    crate::prefs_ui::tick(&mut app, &ctx);
    assert_eq!(recovery.take(), [format!("discard {id}")]);
    crate::prefs_ui::retry_discards_now(&mut app);
    crate::prefs_ui::tick(&mut app, &ctx);
    assert_eq!(recovery.take(), [format!("discard {id}")], "it was refused, and nobody tried again");
    crate::prefs_ui::retry_discards_now(&mut app);
    crate::prefs_ui::tick(&mut app, &ctx);
    assert_eq!(recovery.take(), Vec::<String>::new(), "it is gone");
}

/// An app whose document has a recovery copy and was then saved, with its deletion refused `refused` times from now on.
fn saved_with_a_copy(recovery: &Recovery, services: Services, refused: u32) -> (LocalRasterApp, String) {
    let mut app = app_with(services);
    change(&mut app);
    crate::prefs_ui::queue_recovery_copies(&mut app);
    let st = app.session.active_mut().unwrap();
    st.saved_revision = st.revision;
    let discard = format!("discard {}", st.doc.id.0);
    recovery.take();
    *recovery.refuse.lock().unwrap() = refused;
    (app, discard)
}

/// No frame comes any more once the app or the session ends: the deletions still owed are asked for there.
#[test]
fn the_end_of_the_app_and_of_the_session_tries_the_refused_deletions_again() {
    let recovery = Recovery::default();
    let (mut app, discard) = saved_with_a_copy(&recovery, recovery.services(), 2);
    let ctx = egui::Context::default();
    crate::prefs_ui::tick(&mut app, &ctx);
    crate::prefs_ui::tick(&mut app, &ctx);
    assert_eq!(recovery.take(), [discard.as_str()], "not at every frame");
    session_end(&mut app, SessionEndPhase::Query);
    assert_eq!(recovery.take(), [discard.as_str()], "the first phase");
    session_end(&mut app, SessionEndPhase::Ending);
    assert_eq!(recovery.take(), [discard], "the second phase");
    app.on_exit();
    assert_eq!(recovery.take(), Vec::<String>::new(), "it is gone");

    let (mut app, discard) = saved_with_a_copy(&recovery, recovery.services(), 1);
    crate::prefs_ui::tick(&mut app, &ctx);
    app.on_exit();
    assert_eq!(recovery.take(), [discard.clone(), discard], "the end of the app");
}

/// To delete a copy still being written is to wait for the disk, which the end of the session has no time for.
#[test]
fn the_end_of_the_session_does_not_wait_to_delete_a_copy_still_being_written() {
    let recovery = Recovery::default();
    let services = Services { autosave_results: Some(Box::new(Vec::new)), ..recovery.services() };
    let (mut app, discard) = saved_with_a_copy(&recovery, services, 0);
    session_end(&mut app, SessionEndPhase::Query);
    assert_eq!(recovery.take(), Vec::<String>::new());
    app.on_exit();
    assert_eq!(recovery.take(), [discard]);
}
