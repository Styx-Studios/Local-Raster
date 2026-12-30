//! No test touches the system of whoever runs it: the clipboard, the printers, the file dialogs, the app's real folders
//! (settings, recovery, control tokens, the updater's `window.lock`), the browser, the desktop program with a window.
//!
//! Said of the text of the sources, so nothing of the system is touched to prove it: a test that called the real thing
//! to see it refuse would erase what the person had copied on the day the refusal is gone.
//!
//! Known limits: only `apps` and `crates` are read, not `libs/` or `xtask/`; what a macro puts together is not seen; and a
//! test that calls a function of the app which itself reaches the system passes, unless `NOT_IN_TESTS` names it. What only
//! reads is let through where it is listed: the fonts, the colour profiles, the graphics card, a printer's driver asked
//! for by a name no printer has.

use std::path::{Path, PathBuf};

use crate::LocalRasterApp;

const MAIN: &str = "apps/localraster/src/main.rs";
const SERVICES: &str = "apps/localraster/src/services.rs";
const INSTANCE: &str = "apps/localraster/src/single_instance.rs";
const PRINT: &str = "crates/engine/src/cmd/print_cmds.rs";
/// Its tests that ask a real driver are ignored, or give a name no printer has.
const PRINT_TESTS: &str = "crates/engine/src/cmd/print_cmds/tests.rs";
const PRINT_UI: &str = "crates/ui-egui/src/dialogs/file_ui/print.rs";
/// The desktop program's tests, which start it with folders of their own.
const PROGRAM_TESTS: &str = "apps/localraster/tests/it/main.rs";

/// What reaches the system, as whole words of the Rust that says it, and the only files that may: each for that alone, and
/// in the code of the app, not in the tests at the end of the same file ([`IN_ITS_TESTS_TOO`]).
const REACHES: [(&str, &[&str]); 51] = [
    // The clipboard. The one test that uses the real one is ignored.
    ("arboard", &[SERVICES, "apps/localraster/src/services/tests.rs"]),
    // The native file dialogs and message boxes.
    (".pick_file()", &[SERVICES]),
    (".pick_files()", &[SERVICES]),
    (".pick_folder()", &[SERVICES]),
    (".pick_folders()", &[]),
    (".save_file()", &[SERVICES]),
    ("rfd::FileDialog", &[]),
    ("MessageDialog", &["apps/localraster/src/startup_report.rs"]),
    ("AsyncMessageDialog", &[]),
    ("MessageBeep", &[SERVICES]),
    // The printers.
    ("craft_print::printers", &[PRINT]),
    ("craft_print::submit", &[PRINT]),
    ("rgb::printers", &[PRINT]),
    ("rgb::print", &[PRINT]),
    ("rgb::default_printer", &[PRINT]),
    ("rgb::default_settings", &[PRINT, PRINT_TESTS]),
    ("rgb::page", &[PRINT, PRINT_TESTS, PRINT_UI]),
    ("rgb::settings_dialog", &[PRINT_UI]),
    ("system_printers: true", &[SERVICES]),
    // The network.
    ("ureq", &[]),
    ("craft_update::Http", &["apps/localraster/src/updates.rs"]),
    ("UdpSocket", &[]),
    (
        "TcpStream",
        &[
            "apps/localraster/src/control_server.rs",
            INSTANCE,
            "apps/localraster/src/single_instance/tests.rs",
            "crates/automation/src/bridge.rs",
            "crates/automation/src/rpc.rs",
            "crates/automation/src/rpc/tests.rs",
            "crates/automation/src/security.rs",
            "crates/automation/tests/it/bridge.rs",
            "crates/ipp/src/lib.rs",
            "crates/ipp/src/tests.rs",
        ],
    ),
    (
        "TcpListener",
        &[
            MAIN,
            "apps/localraster/src/control_server.rs",
            INSTANCE,
            "apps/localraster/src/single_instance/tests.rs",
            "apps/localraster/tests/it/control_exit_code.rs",
            "apps/localraster-cli/tests/it/cli.rs",
            "crates/automation/src/bridge.rs",
            "crates/automation/src/rpc.rs",
            "crates/automation/src/rpc/tests.rs",
            "crates/automation/src/security.rs",
            "crates/automation/tests/it/bridge.rs",
            "crates/automation/tests/it/mcp.rs",
            PRINT_TESTS,
            "crates/ipp/src/tests.rs",
        ],
    ),
    ("UnixListener", &[INSTANCE, "crates/ipp/src/tests.rs"]),
    ("uds_windows", &[]),
    ("keyring", &[]),
    // Registry, read only: the decimal symbol and the fonts of the system.
    ("HKEY", &["crates/ui-egui/src/i18n/system.rs"]),
    ("winreg", &[]),
    ("Command::new(\"reg\")", &["crates/text/src/cjk.rs"]),
    ("RegSetValue", &[]),
    ("RegSetKeyValue", &[]),
    // The app's real folders.
    ("eframe::storage_dir", &[]),
    ("Paths::for_app", &[]),
    ("app_dirs::config_dir", &[SERVICES]),
    ("app_dirs::recovery_dir", &[SERVICES]),
    ("app_dirs::current", &[MAIN]),
    ("services::config_dir", &[MAIN]),
    ("services::recovery_dir", &[MAIN]),
    ("services::prefs_file", &[MAIN]),
    ("services::presets_dir", &[MAIN]),
    ("generated_token_dir", &[MAIN, "apps/localraster-cli/src/automation.rs", "crates/automation/src/security.rs"]),
    (
        "\"APPDATA\"",
        &[
            "apps/localraster/src/app_dirs.rs",
            // Folders of their own in the place of the variable.
            "apps/localraster/src/app_dirs/tests.rs",
            "apps/localraster/src/photoshop_settings.rs",
            PROGRAM_TESTS,
        ],
    ),
    (
        "\"LOCALAPPDATA\"",
        &[
            "apps/localraster/src/app_dirs.rs",
            "apps/localraster/src/app_dirs/tests.rs",
            // Where another program is looked for.
            "apps/localraster/src/external_svg.rs",
            // The fonts the person installed.
            "crates/text/src/fonts.rs",
            PROGRAM_TESTS,
        ],
    ),
    // The browser and the window itself.
    ("open::that", &[SERVICES]),
    ("ShellExecuteW", &[]),
    ("ShellExecuteExW", &[]),
    ("webbrowser", &[]),
    ("run_native", &[MAIN]),
    ("live_keyboard_shortcuts", &["apps/localraster/src/photoshop_settings.rs", SERVICES]),
    // The desktop program is started by these alone, each with arguments that end before any window.
    ("env!(\"CARGO_BIN_EXE_localraster\")", &[PROGRAM_TESTS]),
];

/// What a file listed for it may reach in the tests at its end too: sockets of this machine, and a variable's name.
const IN_ITS_TESTS_TOO: [&str; 3] = ["TcpStream", "TcpListener", "\"APPDATA\""];

/// The programs that any file, test or not, may start (or other things called `Command`).
const STARTS: [&str; 33] = [
    "apps/localraster-cli/tests/it/cli.rs",
    "apps/localraster-cli/tests/it/mold.rs",
    "apps/localraster-cli/tests/it/orientation.rs",
    // The test of a panic that ends the process runs itself again.
    "apps/localraster/src/crash_guard_tests.rs",
    "apps/localraster/src/external_svg.rs",
    "apps/localraster/src/external_svg_portal.rs",
    "apps/localraster/src/linux_libs.rs",
    "apps/localraster/src/main.rs",
    "apps/localraster/src/monitor_profile.rs",
    "apps/localraster/src/native_saveback_tests.rs",
    "apps/localraster/src/portal_save/tests.rs",
    "apps/localraster/src/vector_conversion.rs",
    "apps/localraster/tests/it/main.rs",
    "crates/affinity/src/tests.rs",
    "crates/affinity/tests/it/compound_limits.rs",
    "crates/automation/src/workspace/tests.rs",
    "crates/engine/examples/abr_memory.rs",
    "crates/engine/src/cmd/automate_cmds/tests.rs",
    "crates/engine/src/cmd/layer_menu_cmds.rs",
    "crates/engine/src/cmd/print_cmds.rs",
    "crates/engine/src/cmd/print_cmds/tests.rs",
    "crates/format/src/atomic/meta/tests.rs",
    "crates/format/src/atomic/tests.rs",
    "crates/io/src/psd_export/tests.rs",
    "crates/io/src/svg.rs",
    "crates/plugins/tests/abi.rs",
    "crates/text/src/cjk.rs",
    "crates/text/src/fonts.rs",
    "crates/ui-egui/examples/layout_bench.rs",
    "crates/ui-egui/src/canvas/gpu_canvas/budget.rs",
    "crates/ui-egui/src/canvas/gpu_canvas/tests.rs",
    // The updater's own test runs itself again.
    "crates/ui-egui/src/closing_tests.rs",
    "crates/ui-egui/src/dialogs/palette.rs",
];

/// What no test may say, whatever would stop it further down.
const NOT_IN_TESTS: [&str; 13] = [
    "config_dir()",
    "recovery_dir()",
    "prefs_file()",
    "presets_dir()",
    "generated_token_dir()",
    "app_dirs::current()",
    "show_file_dialog",
    "platform_beep",
    "startup_report::show",
    "install_windows()",
    "claim_single_instance",
    "control_setup",
    "system_printers: true",
];

/// Said of the whole of a file named here: this list, which has every word in it.
const THIS: &str = "crates/ui-egui/src/system_tests.rs";

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

pub(crate) fn source(name: &str) -> String {
    std::fs::read_to_string(root().join(name)).unwrap_or_default().replace('\r', "")
}

fn rs_files(dir: &Path, out: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rs_files(&path, out);
        } else if path.extension().is_some_and(|e| e == "rs") {
            out.push(path);
        }
    }
}

/// Every Rust file of the app and of its own crates, by its path from the root of the repository.
pub(crate) fn sources() -> Vec<String> {
    let mut files = Vec::new();
    for folder in ["apps", "crates"] {
        rs_files(&root().join(folder), &mut files);
    }
    files.iter().map(|path| path.strip_prefix(root()).unwrap().to_string_lossy().replace('\\', "/")).filter(|name| name != THIS).collect()
}

/// `code` without its lines of comments, and with no space but between two words: a call broken over lines reads the same.
pub(crate) fn squeezed(code: &str) -> String {
    let code: String = code.lines().filter(|l| !l.trim_start().starts_with("//")).flat_map(|line| [line, "\n"]).collect();
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let mut out = String::with_capacity(code.len());
    for part in code.split_whitespace() {
        if word(out.chars().next_back()) && word(part.chars().next()) {
            out.push(' ');
        }
        out.push_str(part);
    }
    out
}

/// Whether `line` says `what` in whole words.
fn says(line: &str, what: &str) -> bool {
    let word = |c: Option<char>| c.is_some_and(|c| c.is_alphanumeric() || c == '_');
    let (first, last) = (word(what.chars().next()), word(what.chars().next_back()));
    line.match_indices(what).any(|(at, _)| {
        let (before, after) = (line[..at].chars().next_back(), line[at + what.len()..].chars().next());
        !(first && word(before) || last && word(after))
    })
}

/// Every path of the tree of a `use`, whole, with the other name it is given.
fn paths(tree: &str) -> Vec<String> {
    let tree = tree.split_whitespace().collect::<Vec<_>>().join(" ");
    let Some((head, names)) = tree.split_once('{') else { return vec![tree] };
    let names = names.trim_end().strip_suffix('}').unwrap_or(names);
    let (mut out, mut depth) = (vec![String::new()], 0);
    for c in names.chars() {
        depth += i32::from(c == '{') - i32::from(c == '}');
        match out.last_mut() {
            Some(name) if c != ',' || depth > 0 => name.push(c),
            _ => out.push(String::new()),
        }
    }
    out.iter().filter(|name| !name.trim().is_empty()).flat_map(|name| paths(name)).map(|name| format!("{}{name}", head.trim())).collect()
}

/// The names of what reaches the system that a `use` of `code` gives another name, or takes out of their module: under
/// either, nothing here would be recognised. Each with what it reaches.
fn renamed(code: &str) -> Vec<(String, &'static str)> {
    const WATCHED: [&str; 21] = [
        "arboard",
        "rfd",
        "craft_print",
        "rgb",
        "ureq",
        "Http",
        "TcpStream",
        "TcpListener",
        "UnixListener",
        "HKEY",
        "storage_dir",
        "Paths",
        "Command",
        "process",
        "Updater",
        "run_native",
        "net",
        "open",
        "app_dirs",
        "services",
        "AsyncFileDialog",
    ];
    const TAKEN_OUT: [&str; 23] = [
        "craft_print::printers",
        "craft_print::submit",
        "craft_print::*",
        "rgb::printers",
        "rgb::print",
        "rgb::default_printer",
        "rgb::default_settings",
        "rgb::page",
        "rgb::settings_dialog",
        "rgb::*",
        "open::that",
        "open::*",
        "eframe::run_native",
        "eframe::storage_dir",
        "eframe::*",
        "app_dirs::config_dir",
        "app_dirs::recovery_dir",
        "app_dirs::current",
        "app_dirs::*",
        "services::config_dir",
        "services::recovery_dir",
        "services::prefs_file",
        "services::presets_dir",
    ];
    let mut found = Vec::new();
    for (at, _) in code.match_indices("use ") {
        // Only a statement: nothing before it on its line but a `pub`.
        let before = code[..at].rsplit('\n').next().unwrap_or_default().trim();
        if !(before.is_empty() || before.starts_with("pub")) {
            continue;
        }
        for path in paths(code[at + 4..].split(';').next().unwrap_or_default()) {
            let (from, to) = path.split_once(" as ").unwrap_or((&path, "_"));
            if to != "_" {
                found.extend(WATCHED.iter().filter(|name| from.split("::").any(|part| part == **name)).map(|name| (path.clone(), *name)));
            }
            let taken = |what: &&&str| from.strip_suffix(**what).is_some_and(|before| before.is_empty() || before.ends_with("::"));
            found.extend(TAKEN_OUT.iter().filter(taken).map(|what| (path.clone(), *what)));
        }
    }
    found
}

/// Whether the whole of the file `name` is tests.
fn only_tests(name: &str) -> bool {
    let file = name.rsplit('/').next().unwrap_or(name);
    name.contains("/tests/") || file == "tests.rs" || file.ends_with("_tests.rs")
}

/// The part of `text`, the source of `name`, that is tests: all of a file of tests, and what follows the first test
/// module of the others.
pub(crate) fn tests_of<'a>(name: &str, text: &'a str) -> &'a str {
    if only_tests(name) {
        return text;
    }
    text.match_indices("#[cfg(test)]\n")
        .find(|(at, all)| {
            let next = text[at + all.len()..].trim_start();
            next.starts_with("mod ") && next.lines().next().is_some_and(|line| line.ends_with('{'))
        })
        .map_or("", |(at, _)| &text[at..])
}

/// What `text`, the source of `name`, reaches that it may not.
fn reached(name: &str, text: &str) -> Vec<String> {
    let code: String = text.lines().filter(|l| !l.trim_start().starts_with("//")).flat_map(|line| [line, "\n"]).collect();
    let all = squeezed(text);
    let tests = squeezed(tests_of(name, text));
    // A file that may do a thing may also name it its way.
    let listed_for = |why: &str| REACHES.iter().any(|(what, by)| by.contains(&name) && says(what, why));
    let names = renamed(&code).into_iter().filter(|(_, why)| !listed_for(why));
    let mut found: Vec<String> = names.map(|(path, _)| format!("{name}: another name, {path}")).collect();
    for (what, by) in &REACHES {
        let said = squeezed(what);
        if !by.contains(&name) {
            found.extend(says(&all, &said).then(|| format!("{name}: {what}")));
        } else if !only_tests(name) && !IN_ITS_TESTS_TOO.contains(what) {
            // The list lets the app's code through, not the tests at the end of the same file.
            found.extend(says(&tests, &said).then(|| format!("the tests of {name}: {what}")));
        }
    }
    if says(&all, "Command::new") && !STARTS.contains(&name) {
        found.push(format!("{name}: starts a program"));
    }
    found.extend(NOT_IN_TESTS.iter().filter(|what| says(&tests, &squeezed(what))).map(|what| format!("the tests of {name}: {what}")));
    found
}

#[test]
fn only_these_files_reach_the_system_and_no_test_calls_them() {
    let names = sources();
    assert!(names.len() > 500, "the scan found only {} files", names.len());
    let found: Vec<_> = names.iter().flat_map(|name| reached(name, &source(name))).collect();
    assert!(found.is_empty(), "reaches the system:\n{}", found.join("\n"));
}

/// The scan itself: another name for a crate, or a test file without a `mod tests`, does not get past it.
#[test]
fn the_scan_sees_other_names_and_every_test_file() {
    const VIEW: &str = "crates/ui-egui/src/view.rs";
    let missed: Vec<_> = [
        (VIEW, "let mut c = arboard::Clipboard::new();"),
        (VIEW, "use arboard as paste;"),
        (VIEW, "use {arboard as paste};"),
        (VIEW, "use rfd::{AsyncFileDialog as Panel};"),
        (VIEW, "use craft_print::{\n    submit,\n};"),
        (VIEW, "use craft_print::rgb as gdi;"),
        (VIEW, "use craft_print::{\n    Printer,\n    rgb::{self, print},\n};"),
        (VIEW, "use craft_print::rgb::*;"),
        // A file may do what it is listed for, and only that.
        (SERVICES, "use craft_print::submit;"),
        (PRINT, "use arboard as paste;"),
        (PRINT, "#[cfg(test)]\nmod tests {\n    let list = craft_print::printers();"),
        (SERVICES, "#[cfg(test)]\nmod tests {\n    let mut c = arboard::Clipboard::new();"),
        (VIEW, "let list = craft_print ::\n    printers();"),
        (VIEW, "let pick = dialog\n    .pick_file\n    ();"),
        (VIEW, "Services { system_printers:\n    true, ..Default::default() }"),
        (VIEW, "open::that(url)"),
        (VIEW, "std::process::Command::new(\"explorer.exe\")"),
        (VIEW, "std::process::Command::\n    // The browser.\n    new(\"explorer.exe\")"),
        (VIEW, "use std::process::Command as Run;"),
        ("crates/ui-egui/tests/it/any.rs", "eframe::storage_dir(\"LocalRaster\")"),
        ("apps/localraster/tests/it/any.rs", "Command::new(env!(\"CARGO_BIN_EXE_localraster\"))"),
        (MAIN, "#[cfg(test)]\nmod tests {\n    let dir = super::services::config_dir();"),
        (MAIN, "#[cfg(test)]\nmod more_tests {\n    let dir = app_dirs::current\n    ();"),
        (SERVICES, "#[cfg(test)]\nmod tests {\n    let dir = recovery_dir();"),
        ("apps/localraster/src/services/tests.rs", "let dir = prefs_file();"),
        ("apps/localraster/src/services/recovery_tests.rs", "show_file_dialog(request, None, reply);"),
    ]
    .into_iter()
    .filter(|(name, text)| reached(name, text).is_empty())
    .collect();
    assert!(missed.is_empty(), "not seen: {missed:#?}");
    let clean = "use std::fmt::Write as _;\n// arboard::\nlet a = craft_print::printers_parsed(q, None);\nlet b = my_config_dir();";
    assert_eq!(reached(VIEW, clean), Vec::<String>::new());
    let types = "use craft_print::{Printer, rgb::{Primitive, Shape}};";
    assert_eq!(reached(VIEW, types), Vec::<String>::new(), "names that reach nothing");
    let listed = "use craft_print::rgb::{print, printers};\nlet list = craft_print::printers();";
    assert_eq!(reached(PRINT, listed), Vec::<String>::new());
}

/// The services of the desktop app are made by `main`; its tests may make them without folders.
#[test]
fn the_services_of_a_test_have_no_folders() {
    for name in sources().into_iter().filter(|name| name.starts_with("apps/localraster/")) {
        let text = squeezed(&source(&name));
        for (at, _) in text.match_indices("native(") {
            let call = &text[at..];
            let ours = text[..at].ends_with("services::") || name.starts_with("apps/localraster/src/services");
            if ours && !text[..at].ends_with("fn ") {
                assert!(name == MAIN || call.starts_with("native(None,Folders::default())"), "{name}: {}", call.split(';').next().unwrap_or_default());
            }
        }
    }
}

/// An updater with neither a stand-in for the network nor its own folders takes the person's `window.lock`, and calls
/// off an update that waits for their window.
#[test]
fn every_updater_but_the_desktop_apps_has_its_own_source_or_folders() {
    let mut real = Vec::new();
    for name in sources() {
        let text = squeezed(&source(&name));
        for (at, _) in text.match_indices("Updater::new(") {
            let statement = text[at..].split([';', '}']).next().unwrap_or_default();
            if !statement.contains(".with_source(") && !statement.contains(".with_paths(") {
                real.push(name.clone());
            }
        }
    }
    assert_eq!(real, [MAIN], "the real updater is made here");
}

/// An app made by a test has no updater and no printer, and refuses to print rather than use the system's default.
#[test]
fn an_app_made_by_a_test_has_no_access_to_the_system() {
    let services = crate::Services::default();
    assert!(!services.system_printers && services.updater.is_none());
    let mut app = LocalRasterApp::new(localraster_engine::Session::new(), services);
    let answer = app.run("file.printers", serde_json::json!({})).unwrap();
    assert_eq!(answer["printers"], serde_json::json!([]));
    app.run("file.new", serde_json::json!({"width": 8, "height": 8})).unwrap();
    // Nothing is sent even if the refusal is gone.
    localraster_engine::print_cmds::disable_printing();
    let refused = app.run("file.print", serde_json::json!({})).unwrap_err();
    assert!(refused.contains("stand-in printers"), "{refused}");
}
