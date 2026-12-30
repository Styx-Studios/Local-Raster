use std::path::Path;
use std::sync::Arc;

use localraster_doc::Document;
use localraster_format::{list_recovery, recover};
use localraster_ui_egui::{LocalRasterApp, Services};
use serde_json::json;

use super::*;

#[test]
fn guard_turns_a_panic_into_an_error() {
    let r: Result<(), String> = guard("Open", || panic!("boom"));
    assert!(r.unwrap_err().contains("Open failed"));
    assert_eq!(guard("Open", || Ok(3)), Ok(3));
    assert_eq!(guard::<()>("Open", || Err("bad file".into())), Err("bad file".into()));
}

/// The app with a new document that has a layer more than when it was made, and that document.
fn changed(services: Services) -> (LocalRasterApp, Arc<Document>) {
    let mut app = LocalRasterApp::new(localraster_engine::Session::new(), services);
    app.run("file.new", json!({"width": 48, "height": 32})).unwrap();
    app.run("layer.new.layer", json!({})).unwrap();
    let document = app.session.active().unwrap();
    assert!(document.is_dirty());
    let doc = document.doc.clone();
    (app, doc)
}

/// What `run_native` does with the app until `end`: it owns it, draws two frames, and loses it as `end` unwinds.
fn window(kept: &Kept, app: LocalRasterApp, end: impl FnOnce()) {
    let mut owned = kept.hold(app);
    let (ctx, mut frame) = (egui::Context::default(), eframe::Frame::_new_kittest());
    for _ in 0..2 {
        let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
            owned.logic(ui.ctx(), &mut frame);
            owned.ui(ui, &mut frame);
        });
        output.textures_delta.clear();
    }
    end();
}

fn lost() {
    panic!("called `Result::unwrap()` on an `Err` value: Lost");
}

/// The only copy in `dir`, opened.
fn copy_in(dir: &Path) -> Document {
    let copies = list_recovery(dir);
    assert_eq!(copies.len(), 1, "one recovery copy");
    recover(&copies[0]).expect("the copy opens")
}

/// wgpu panics on the window's thread when the graphics device is lost while the frame is presented, out of reach of the
/// check each frame makes: the documents went with the app.
#[test]
fn a_panic_that_ends_the_window_leaves_a_copy_that_opens() {
    let dir = crate::test_temp::temp_dir().join("recovery");
    let (app, doc) = changed(crate::services::recovery_services(Some(dir.clone())));
    let kept = Kept::default();
    let ended = catch_unwind(AssertUnwindSafe(|| rescued(&kept, || window(&kept, app, lost))));
    assert!(ended.is_err(), "the panic goes on: the process answers with a failure");
    assert_eq!(copy_in(&dir), *doc);
}

#[test]
fn a_window_that_ends_well_or_has_nothing_unsaved_writes_nothing() {
    let dir = crate::test_temp::temp_dir().join("recovery");
    let kept = Kept::default();
    let (app, _) = changed(crate::services::recovery_services(Some(dir.clone())));
    rescued(&kept, || window(&kept, app, || {}));
    assert_eq!(kept.rescue(Duration::ZERO), None, "the app ended with the window");
    let (mut app, _) = changed(crate::services::recovery_services(Some(dir.clone())));
    let document = app.session.active_mut().unwrap();
    document.saved_revision = document.revision;
    assert!(catch_unwind(AssertUnwindSafe(|| rescued(&kept, || window(&kept, app, lost)))).is_err());
    assert!(list_recovery(&dir).is_empty() && !dir.exists());
}

/// The copy from before is what is left when the new one can't be written, and the panic of the window is the one that goes on.
#[test]
fn a_panic_in_the_rescue_ends_there_and_leaves_the_copy_from_before() {
    let dir = crate::test_temp::temp_dir().join("recovery");
    let mut services = crate::services::recovery_services(Some(dir.clone()));
    let before = Arc::new(Document::with_background(
        "Before",
        localraster_doc::Size::new(4, 3),
        localraster_color::ColorMode::Rgb,
        localraster_color::SampleType::U8,
        localraster_color::Color::WHITE,
    ));
    services.autosave.as_mut().unwrap()(&before, 1, None).unwrap();
    assert!(services.flush_autosaves.as_mut().unwrap()().iter().all(|(_, _, written)| written.is_ok()));
    let asked = std::rc::Rc::new(std::cell::Cell::new(0));
    let count = asked.clone();
    services.autosave = Some(Box::new(move |_, _, _| {
        count.set(count.get() + 1);
        panic!("the writer");
    }));
    let (app, _) = changed(services);
    let kept = Kept::default();
    let ended = catch_unwind(AssertUnwindSafe(|| rescued(&kept, || window(&kept, app, lost))));
    let said = ended.unwrap_err().downcast_ref::<&str>().map(|said| (*said).to_string());
    assert!(said.is_some_and(|said| said.contains("Lost")), "the window's panic goes on, not the writer's");
    assert_eq!(asked.get(), 1, "a writer that panics is not asked again");
    assert_eq!(copy_in(&dir), *before);
}

/// Set for the copy of this test program that [`a_panic_that_cannot_unwind_leaves_a_copy`] starts: how it ends, and where it
/// writes.
const ENDS: &str = "LOCALRASTER_TEST_ENDS";

struct PanicsAsItGoes;

impl Drop for PanicsAsItGoes {
    fn drop(&mut self) {
        panic!("the graphics device again");
    }
}

extern "C" fn called_by_the_system() {
    panic!("in a callback");
}

/// The process ends in these with no unwinding, so nothing after `run_native` ever runs.
#[test]
fn a_panic_that_cannot_unwind_leaves_a_copy() {
    if let Ok(ends) = std::env::var(ENDS) {
        let (how, dir) = ends.split_once('|').unwrap();
        install_hook();
        let (app, _) = changed(crate::services::recovery_services(Some(dir.into())));
        let kept = Kept::default();
        rescued(&kept, || {
            window(&kept, app, || {
                if how == "callback" {
                    called_by_the_system();
                }
                let _second = PanicsAsItGoes;
                lost();
            });
        });
        panic!("the process was to end");
    }
    let name = concat!(module_path!(), "::a_panic_that_cannot_unwind_leaves_a_copy").split_once("::").unwrap().1;
    for how in ["destructor", "callback"] {
        let dir = crate::test_temp::temp_dir().join(how);
        let _spawns = crate::CHILD_SPAWNS.read().unwrap_or_else(std::sync::PoisonError::into_inner);
        let log = crate::test_temp::temp_dir().join(format!("{how}.log"));
        let mut child = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", name, "--nocapture"])
            .env(ENDS, format!("{how}|{}", dir.display()))
            .stdout(std::process::Stdio::null())
            .stderr(std::fs::File::create(&log).unwrap())
            .spawn()
            .unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
        let status = loop {
            if let Some(status) = child.try_wait().unwrap() {
                break Some(status);
            }
            if std::time::Instant::now() >= deadline {
                child.kill().unwrap();
                child.wait().unwrap();
                break None;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        };
        let said = String::from_utf8_lossy(&std::fs::read(&log).unwrap()).into_owned();
        let status = status.unwrap_or_else(|| panic!("{how}: it did not end: {said}"));
        assert!(!status.success() && !said.contains("the process was to end"), "{how}: {said}");
        assert_eq!(copy_in(&dir).layers.len(), 2, "{how}: {said}");
    }
}
