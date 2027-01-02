//! ⌘V through the whole app, with the events egui-winit sends for what the clipboard holds: a
//! `PasteImage` for an image, whose key never comes, and the key itself (press, repeats, release)
//! when it holds neither text nor an image, as when it is empty or holds copied files.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use egui::{Event, Key, Modifiers};
use egui_kittest::Harness;
use serde_json::json;

use crate::state::Tool;
use crate::{LocalRasterApp, Services};

type App = Harness<'static, LocalRasterApp>;
type Image = Option<(u32, u32, Vec<u8>)>;

/// What egui-winit holds ⌘ as on Windows and Linux.
const CMD: Modifiers = Modifiers { ctrl: true, command: true, ..Modifiers::NONE };

/// The OS clipboard as the app reads and writes it, and how often it was read.
#[derive(Clone, Default)]
struct Os {
    image: Arc<Mutex<Image>>,
    reads: Arc<AtomicUsize>,
}

fn red(w: u32, h: u32) -> Image {
    Some((w, h, [255u8, 0, 0, 255].repeat((w * h) as usize)))
}

fn harness(os: &Os) -> App {
    let (write, read) = (os.clone(), os.clone());
    let mut h = Harness::builder().with_size(egui::vec2(1280.0, 900.0)).with_max_steps(64).build_eframe(move |cc| {
        LocalRasterApp::setup_context(&cc.egui_ctx, Default::default());
        let services = Services {
            clipboard_set_image: Some(Box::new(move |w: u32, h: u32, px: &[u8]| {
                *write.image.lock().unwrap() = Some((w, h, px.to_vec()));
                Ok(())
            })),
            clipboard_get_image: Some(Box::new(move || {
                read.reads.fetch_add(1, Ordering::SeqCst);
                Ok(read.image.lock().unwrap().clone())
            })),
            ..Default::default()
        };
        let mut app = LocalRasterApp::new(localraster_engine::Session::new(), services);
        app.run("file.new", json!({"width": 64, "height": 64})).unwrap();
        app.ui.tool = Tool::RectMarquee;
        app
    });
    h.run_steps(4);
    h
}

fn layers(h: &App) -> usize {
    h.state().session.active().unwrap().doc.layer_count()
}

fn v(pressed: bool, modifiers: Modifiers) -> Event {
    Event::Key { key: Key::V, physical_key: Some(Key::V), pressed, repeat: false, modifiers }
}

fn send(h: &mut App, events: impl IntoIterator<Item = Event>) {
    for e in events {
        h.event(e);
        h.run_steps(1);
    }
    h.run_steps(1);
}

/// What one held ⌘V sends. `image`: the clipboard has an image, so the press is one `PasteImage` and
/// its repeats are silent. With ⌘ up first, V goes on repeating without it, as the Move tool's key.
fn held_paste(image: bool, command_up_first: bool) -> Vec<Event> {
    let mut events = vec![Event::ModifiersChanged(CMD)];
    if image {
        events.push(Event::PasteImage(Arc::new(egui::ColorImage::filled([1, 1], egui::Color32::RED))));
    } else {
        events.extend([v(true, CMD), v(true, CMD), v(true, CMD)]);
    }
    if command_up_first {
        events.extend([Event::ModifiersChanged(Modifiers::NONE), v(true, Modifiers::NONE), v(true, Modifiers::NONE), v(false, Modifiers::NONE)]);
    } else {
        if !image {
            events.push(v(false, CMD));
        }
        events.push(Event::ModifiersChanged(Modifiers::NONE));
    }
    events
}

/// A held ⌘V is one paste and never the Move tool, and the next ⌘V is another.
fn assert_each_held_paste_adds(os: &Os, h: &mut App, image: bool, added: usize, what: &str) {
    for command_up_first in [false, true, false] {
        let (before, reads) = (layers(h), os.reads.load(Ordering::SeqCst));
        send(h, held_paste(image, command_up_first));
        let what = format!("{what}, command up first: {command_up_first}");
        assert_eq!(layers(h) - before, added, "{what}");
        assert_eq!(os.reads.load(Ordering::SeqCst) - reads, 1, "{what}: one read of the clipboard");
        assert_eq!(h.state().ui.tool, Tool::RectMarquee, "{what}: the tool");
    }
}

#[test]
fn a_held_paste_of_an_image_from_another_app_is_one_layer() {
    let os = Os::default();
    let mut h = harness(&os);
    *os.image.lock().unwrap() = red(3, 2);
    assert_each_held_paste_adds(&os, &mut h, true, 1, "an image");
}

/// A copied image file is no image to egui, so ⌘V comes as its key; the app's read decodes the file.
#[test]
fn a_held_paste_of_an_image_file_is_one_layer() {
    let os = Os::default();
    let mut h = harness(&os);
    *os.image.lock().unwrap() = red(5, 4);
    assert_each_held_paste_adds(&os, &mut h, false, 1, "an image file");
}

#[test]
fn a_held_paste_of_the_apps_own_copy_is_one_layer() {
    let os = Os::default();
    let mut h = harness(&os);
    h.state_mut().run("shape.create", json!({"kind": "rect", "rect": [10, 10, 40, 20], "fill": "#ff0000"})).unwrap();
    h.state_mut().run("edit.copy", json!({})).unwrap();
    assert!(os.image.lock().unwrap().is_some(), "the copy is on the OS clipboard too");
    assert_each_held_paste_adds(&os, &mut h, true, 1, "a shape");
    let st = h.state().session.active().unwrap();
    let pasted = st.doc.layer(st.active_layer.unwrap()).unwrap();
    assert!(matches!(pasted.content, localraster_doc::LayerContent::Shape(_)), "still a shape, not its picture");
}

/// Empty, or only files that are no images: nothing is pasted, not the app's older copy either, and
/// the status bar says so.
#[test]
fn a_paste_with_nothing_to_paste_says_so_and_leaves_the_older_copy_out() {
    let os = Os::default();
    let mut h = harness(&os);
    h.state_mut().run("edit.fill", json!({"color": "#ff0000"})).unwrap();
    h.state_mut().run("edit.copy", json!({})).unwrap();
    *os.image.lock().unwrap() = None;
    assert_each_held_paste_adds(&os, &mut h, false, 0, "nothing");
    assert_eq!(h.state().ui.status, "Nothing to paste: the clipboard holds no image");
}

/// Another program has the clipboard open at ⌘C, ⌘X or ⇧⌘C: whichever way the command ran, the status bar
/// says the copy stayed in the app, and the next ⌘V takes it, not the older image still on the clipboard.
#[test]
fn a_copy_refused_by_a_busy_clipboard_is_told_and_is_what_the_next_paste_takes() {
    let shifted = Modifiers { shift: true, ..CMD };
    for (id, name, mods, event) in
        [("edit.copy", "Copy", CMD, Event::Copy), ("edit.cut", "Cut", CMD, Event::Cut), ("edit.copyMerged", "Copy Merged", shifted, Event::Copy)]
    {
        for way in ["shortcut", "menu", "search"] {
            let what = format!("{id} from the {way}");
            let os = Os::default();
            *os.image.lock().unwrap() = red(3, 2);
            let mut h = harness(&os);
            h.state_mut().services.clipboard_set_image = Some(Box::new(|_, _, _| Err("the clipboard is busy".into())));
            h.state_mut().services.clipboard_stamp = Some(Box::new(|| Some(1)));
            h.state_mut().run("layer.new.layer", json!({})).unwrap();
            h.state_mut().run("edit.fill", json!({"color": "#0000ff"})).unwrap();
            h.run_steps(2);
            let ctx = h.ctx.clone();
            match way {
                "shortcut" => send(&mut h, [Event::ModifiersChanged(mods), event.clone(), Event::ModifiersChanged(Modifiers::NONE)]),
                "menu" => _ = crate::menus::invoke(h.state_mut(), &ctx, id, json!({})).unwrap(),
                _ => {
                    h.state_mut().ui.palette_open = true;
                    h.run_steps(4);
                    let enter = |pressed| Event::Key { key: Key::Enter, physical_key: None, pressed, repeat: false, modifiers: Modifiers::NONE };
                    send(&mut h, [Event::Text(name.into()), enter(true), enter(false)]);
                    assert_eq!(crate::palette::recent_ids(&ctx).first().map(String::as_str), Some(id), "{what}");
                }
            }
            h.run_steps(4);
            assert_eq!(h.state().ui.status, "Kept in Local Raster only: the copy couldn't be put on the system clipboard", "{what}");
            let before = layers(&h);
            for pasted in 1..=2 {
                send(&mut h, held_paste(true, false));
                assert_eq!(layers(&h), before + pasted, "{what}");
                let clip = h.state().session.clipboard.as_ref().unwrap();
                assert_eq!(clip.surface.rgba(10, 10), [0.0, 0.0, 1.0, 1.0], "{what}: paste {pasted} is the copy");
            }
            assert_eq!(os.reads.load(Ordering::SeqCst), 0, "{what}: nothing was copied since");
        }
    }
}

/// With Export Clipboard off the app's copy was never on the OS clipboard, so an empty one says
/// nothing about it: it is pasted, and the status bar says where it came from.
#[test]
fn a_copy_kept_in_the_app_is_not_pasted_silently() {
    const KEPT: &str = "Pasted the copy kept in Local Raster: the clipboard holds no image";
    let os = Os::default();
    let mut h = harness(&os);
    h.state_mut().session.edit_prefs(|p| p.general.export_clipboard = false);
    h.state_mut().run("edit.fill", json!({"color": "#ff0000"})).unwrap();
    h.state_mut().run("edit.copy", json!({})).unwrap();
    assert!(os.image.lock().unwrap().is_none());
    assert_each_held_paste_adds(&os, &mut h, false, 1, "the app's copy");
    assert_eq!(h.state().ui.status, KEPT);

    // An image copied elsewhere since then is what the next paste takes, with nothing to add.
    h.state_mut().ui.status.clear();
    *os.image.lock().unwrap() = red(3, 2);
    assert_each_held_paste_adds(&os, &mut h, true, 1, "an image");
    assert_ne!(h.state().ui.status, KEPT);
}
