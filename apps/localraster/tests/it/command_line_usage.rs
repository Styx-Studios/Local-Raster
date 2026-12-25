//! `localraster --help` and unknown options must not open the window (#6431): before the fix,
//! any argument the loop didn't know was taken as a file, so `--help` or a typo such as
//! `--safegpu` launched the GUI and logged "Couldn't open --help".
//!
//! These run the real binary, and every case must exit before the window opens: Windows and
//! macOS runners have a desktop, so a launch that gets that far is ended and fails its test.
//! Cases whose arguments are valid add a usage error before them: `--control-token` with
//! `--control-token-file` is only checked once every argument is read (and only with `--control`),
//! so stderr shows how the other arguments were taken.

/// A usage error found only after every argument is read.
const LATE_ERROR: [&str; 6] = ["--control", "0", "--control-token", "abcd", "--control-token-file", "token"];

/// How a run of `localraster` ended.
struct Run {
    status: std::process::ExitStatus,
    stdout: String,
    stderr: String,
}

/// Run `localraster` with `args` and `vars` in folders of its own.
fn run_with(args: &[&str], vars: &[(&str, &str)]) -> Run {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let home = crate::test_temp::temp_dir().join(n.to_string());
    let output = crate::finish(crate::localraster(&home).args(args).envs(vars.iter().copied()));
    assert!(!home.join("settings").exists(), "{args:?}: ended after the settings folder was touched");
    Run { status: output.status, stdout: String::from_utf8_lossy(&output.stdout).into_owned(), stderr: String::from_utf8_lossy(&output.stderr).into_owned() }
}

fn run_localraster(args: &[&str]) -> Run {
    run_with(args, &[])
}

/// [`LATE_ERROR`] then `args`: exit 2, and the stderr.
fn late_error(args: &[&str], vars: &[(&str, &str)]) -> String {
    let Run { status, stdout, stderr } = run_with(&[&LATE_ERROR[..], args].concat(), vars);
    assert_eq!(status.code(), Some(2), "{args:?}: {stderr}");
    assert!(stderr.contains("cannot be used with"), "{args:?}: {stderr}");
    assert!(stdout.is_empty(), "{args:?}: {stdout}");
    stderr
}

#[test]
fn help_prints_usage_and_exits_0() {
    for flag in ["--help", "-h"] {
        let Run { status, stdout, stderr } = run_localraster(&[flag]);
        assert_eq!(status.code(), Some(0), "{flag} must exit 0, stderr: {stderr}");
        assert!(stdout.contains("Usage: localraster"), "{flag} stdout: {stdout}");
        for option in ["--safe-gpu", "--new-instance", "--control <PORT>", "--version", "`--`", "LOCALRASTER_AUTOMATION_READ_ROOT", "LOCALRASTER_NEW_INSTANCE"]
        {
            assert!(stdout.contains(option), "{flag} usage must list {option}: {stdout}");
        }
        assert!(!stderr.contains("Couldn't open"), "{flag} was taken as a file: {stderr}");
    }
}

#[test]
fn help_wins_over_later_arguments() {
    let Run { status, stdout, .. } = run_localraster(&["--help", "picture.psd", "--safegpu"]);
    assert_eq!(status.code(), Some(0));
    assert!(stdout.contains("Usage: localraster"), "stdout: {stdout}");
}

#[test]
fn version_prints_the_long_version() {
    let Run { status, stdout, .. } = run_localraster(&["--version", "--safegpu"]);
    assert_eq!(status.code(), Some(0));
    assert_eq!(stdout, format!("localraster {}\n", localraster_engine::build_info::long_version()));
}

#[test]
fn unknown_options_exit_2_naming_them() {
    for (args, named) in [
        (&["--safegpu"][..], "unexpected argument '--safegpu'"),
        (&["-x"][..], "unexpected argument '-x'"),
        (&["--help=yes"][..], "unexpected value 'yes' for '--help'"),
        // An unknown flag after a bad value is reported first: clap drops the pending value's error.
        (&["--control", "nope", "--safegpu"][..], "unexpected argument '--safegpu'"),
        (&["--control", "nope"][..], "invalid value 'nope' for '--control <PORT>'"),
    ] {
        let Run { status, stdout, stderr } = run_localraster(args);
        assert_eq!(status.code(), Some(2), "{args:?} must be a usage error, stderr: {stderr}");
        assert!(stderr.contains(named), "stderr: {stderr}");
        assert!(stderr.contains("--help"), "stderr should point at --help: {stderr}");
        assert!(stdout.is_empty(), "stdout: {stdout}");
    }
}

#[test]
fn arguments_after_double_dash_are_files() {
    // `--` ends the options: `--help` and `-x` after it are file names, so neither prints usage
    // nor is an unknown option; only the late error is reported.
    let stderr = late_error(&["--", "--help", "-x"], &[]);
    assert!(!stderr.contains("unexpected"), "stderr: {stderr}");
}

#[test]
fn macos_process_serial_number_is_still_ignored() {
    // Old macOS passes `-psn_<n>` when launching from Finder; it is neither a file nor an error.
    let stderr = late_error(&["-psn_0_12345"], &[]);
    assert!(!stderr.contains("unexpected"), "stderr: {stderr}");
}

#[test]
fn new_instance_is_a_known_option() {
    let stderr = late_error(&["--new-instance"], &[]);
    assert!(!stderr.contains("unexpected"), "stderr: {stderr}");
}

/// The variables stand in for their flags: a flag wins, an empty variable counts as unset, a bad
/// value is a usage error naming the variable, and a flag without its value is still an error
/// when its variable is set (#6429).
#[test]
fn variables_are_the_flags_fallbacks() {
    let Run { status, stderr, .. } = run_with(&[], &[("LOCALRASTER_CONTROL_PORT", "nope")]);
    assert_eq!(status.code(), Some(2), "stderr: {stderr}");
    assert!(stderr.contains("invalid value 'nope' for 'LOCALRASTER_CONTROL_PORT'"), "stderr: {stderr}");
    // With the flag (in LATE_ERROR), the variable is never read.
    let stderr = late_error(&[], &[("LOCALRASTER_CONTROL_PORT", "nope")]);
    assert!(!stderr.contains("LOCALRASTER_CONTROL_PORT"), "stderr: {stderr}");
    // The variable turns the control server on as the flag does, so the token pair is checked.
    let Run { status, stderr, .. } = run_with(&LATE_ERROR[2..], &[("LOCALRASTER_CONTROL_PORT", "0")]);
    assert_eq!(status.code(), Some(2), "stderr: {stderr}");
    assert!(stderr.contains("cannot be used with"), "stderr: {stderr}");
    let Run { status, stderr, .. } = run_with(&["--automation-read-root"], &[("LOCALRASTER_AUTOMATION_READ_ROOT", "/env/read")]);
    assert_eq!(status.code(), Some(2), "stderr: {stderr}");
    assert!(stderr.contains("a value is required for '--automation-read-root <DIR>'"), "stderr: {stderr}");
    // The other half of the token pair from a variable is the same either/or error, naming it
    // but never showing the token.
    let token = "a".repeat(64);
    let Run { status, stderr, .. } = run_with(&["--control", "0", "--control-token-file", "token"], &[("LOCALRASTER_CONTROL_TOKEN", token.as_str())]);
    assert_eq!(status.code(), Some(2), "stderr: {stderr}");
    assert!(stderr.contains("LOCALRASTER_CONTROL_TOKEN") && stderr.contains("cannot be used with") && !stderr.contains(&token), "stderr: {stderr}");
}
