//! The crate's integration tests, linked into one test binary.

mod command_line_usage;
mod control_exit_code;
mod startup_without_display;
#[path = "../../../../crates/ui-egui/src/test_temp.rs"]
mod test_temp;

use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

/// The desktop program, with every folder it could keep something in under `home`, and none of the variables that change
/// its start. Its arguments must end it before a window.
fn localraster(home: &Path) -> Command {
    let temp = home.join("temp");
    std::fs::create_dir_all(&temp).unwrap();
    let mut command = Command::new(binary());
    for (name, _) in std::env::vars_os() {
        let known = name.to_str().is_some_and(|n| n.starts_with("LOCALRASTER_") || n.starts_with("LOCALPAINT_") || n.starts_with("CRAFT_"));
        if known {
            command.env_remove(name);
        }
    }
    for name in ["DISPLAY", "WAYLAND_DISPLAY", "WAYLAND_SOCKET", "WGPU_BACKEND"] {
        command.env_remove(name);
    }
    for name in ["APPDATA", "LOCALAPPDATA", "USERPROFILE", "HOME", "XDG_CONFIG_HOME", "XDG_DATA_HOME", "XDG_STATE_HOME", "XDG_CACHE_HOME", "XDG_RUNTIME_DIR"] {
        command.env(name, home);
    }
    for name in ["TEMP", "TMP", "TMPDIR"] {
        command.env(name, &temp);
    }
    command.env("LOCALRASTER_CONFIG_DIR", home.join("settings")).stdin(Stdio::null());
    command
}

/// Runs `command` to its end, or ends it: a start that gets as far as a window must not stay open on somebody's screen.
fn finish(command: &mut Command) -> Output {
    let mut child = command.stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().expect("the desktop program");
    // Both pipes are read meanwhile, so a full one can't hold the program back.
    let read = |mut pipe: Box<dyn std::io::Read + Send>| {
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = pipe.read_to_end(&mut bytes);
            bytes
        })
    };
    let (out, err) = (read(Box::new(child.stdout.take().unwrap())), read(Box::new(child.stderr.take().unwrap())));
    let deadline = Instant::now() + Duration::from_secs(30);
    let ended = loop {
        if let Some(status) = child.try_wait().unwrap() {
            break Some(status);
        }
        if Instant::now() >= deadline {
            child.kill().unwrap();
            child.wait().unwrap();
            break None;
        }
        std::thread::sleep(Duration::from_millis(20));
    };
    let (stdout, stderr) = (out.join().unwrap(), err.join().unwrap());
    let Some(status) = ended else { panic!("Local Raster did not exit: {}", String::from_utf8_lossy(&stderr)) };
    Output { status, stdout, stderr }
}

/// Nextest archives relocate binaries; plain Cargo keeps the compile-time path valid.
fn binary() -> std::ffi::OsString {
    std::env::var_os("NEXTEST_BIN_EXE_localraster").unwrap_or_else(|| env!("CARGO_BIN_EXE_localraster").into())
}
