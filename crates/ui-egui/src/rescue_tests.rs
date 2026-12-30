use std::cell::Cell;

use serde_json::json;

use super::*;
use crate::Services;

fn changed(services: Services) -> LocalRasterApp {
    let mut app = LocalRasterApp::new(localraster_engine::Session::new(), services);
    app.run("file.new", json!({"width": 16, "height": 16})).unwrap();
    app.run("layer.new.layer", json!({})).unwrap();
    app
}

/// A copy the disk refuses at first is asked for again, a few times.
#[test]
fn a_refused_copy_is_asked_for_again_up_to_a_limit() {
    for (refused, left, asked_for) in [(1, 0, 2), (u32::MAX, 1, TRIES)] {
        let asked = Rc::new(Cell::new(0));
        let count = asked.clone();
        let autosave = move |_: &std::sync::Arc<localraster_doc::Document>, _, _: Option<&str>| {
            count.set(count.get() + 1);
            if count.get() <= refused { Err("the disk is busy".to_string()) } else { Ok(()) }
        };
        let kept = Kept::default();
        let _shell = kept.hold(changed(Services { autosave: Some(Box::new(autosave)), ..Default::default() }));
        assert_eq!(kept.rescue(Duration::from_secs(60)), Some(left));
        assert_eq!(asked.get(), asked_for);
        assert_eq!(kept.rescue(Duration::from_secs(60)), None, "only once");
    }
}

/// Without this the process would stay for good with no window.
#[test]
fn a_disk_that_does_not_answer_is_not_waited_for_past_the_limit() {
    let services = Services { autosave: Some(Box::new(|_, _, _| Ok(()))), autosave_results: Some(Box::new(Vec::new)), ..Default::default() };
    let kept = Kept::default();
    let _shell = kept.hold(changed(services));
    let started = Instant::now();
    assert_eq!(kept.rescue(Duration::from_millis(100)), Some(1));
    assert!(started.elapsed() < Duration::from_secs(20));
}

/// The hook asks for the copies, and then the end of the window does: one limit for both.
#[test]
fn copies_asked_for_twice_are_waited_for_once() {
    let services = Services { autosave: Some(Box::new(|_, _, _| Ok(()))), autosave_results: Some(Box::new(Vec::new)), ..Default::default() };
    let kept = Kept::default();
    let _shell = kept.hold(changed(services));
    assert_eq!(kept.copy(Duration::from_millis(100)), Some(1));
    let started = Instant::now();
    assert_eq!(kept.rescue(Duration::from_secs(20)), Some(1));
    assert!(started.elapsed() < Duration::from_secs(10), "it waited again");
}

/// A panic can come while the app itself runs: the hook that asks for the copies then finds it taken.
#[test]
fn an_app_that_is_running_is_left_alone() {
    let kept = Kept::default();
    let _shell = kept.hold(changed(Services::default()));
    assert_eq!(kept.with(|_| kept.rescue(Duration::ZERO)), Some(None));
}

/// A panic that was caught is over once the window calls the app again; until then the next one may be the end, and the
/// copies it asks for leave the app where it is.
#[test]
fn a_second_panic_is_told_from_the_first_and_its_copies_keep_the_app() {
    let kept = Kept::default();
    let _shell = kept.hold(changed(Services { autosave: Some(Box::new(|_, _, _| Ok(()))), ..Default::default() }));
    assert_eq!([kept.panics(), kept.panics()], [false, true]);
    assert_eq!(kept.copy(Duration::from_secs(60)), Some(0));
    assert_eq!(kept.with(|app| app.session.active().is_some()), Some(true));
    assert!(!kept.panics());
}

/// A method of eframe's trait that `Shell` lacks would run eframe's default instead of the app's, with nothing to show it.
#[test]
fn the_shell_passes_every_call_on() {
    let methods = |source: &str, from: &str| -> std::collections::BTreeSet<String> {
        let body = source.split_once(from).expect("the block").1;
        let body = body.replace("\r\n", "\n");
        let body = body.split_once("\n}\n").expect("its end").0;
        body.lines().filter_map(|line| line.trim_start().strip_prefix("fn ")).map(|line| line.split('(').next().unwrap().to_string()).collect()
    };
    let mut wanted = methods(include_str!("../../../libs/egui/crates/eframe/src/epi.rs"), "\npub trait App {");
    // For the browser only.
    assert!(wanted.remove("as_any_mut"));
    assert_eq!(methods(include_str!("rescue.rs"), "impl eframe::App for Shell {"), wanted);
}
