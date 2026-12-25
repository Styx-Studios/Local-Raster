//! The control server's credential: the token and the line that tells the user where it is.

use std::path::Path;

use localraster_automation::AutomationError;
use localraster_automation::args::ControlArgs;
use localraster_automation::security;

/// The token for the control server on `port`, and the line to print on standard error, which
/// never holds the token. With no token or token file given, a fresh token is kept in a private
/// file in `generated_dir` ([`security::generated_token_dir`]) and the line names that file; a
/// token that cannot be kept is an error, so no one is left without a way to read it.
pub(crate) fn control_auth(port: u16, auth: ControlArgs, generated_dir: Option<&Path>) -> Result<(String, String), AutomationError> {
    let (supplied, token_file) = (auth.control_token, auth.control_token_file);
    if supplied.is_none() && token_file.is_none() {
        let token = security::generate_token()?;
        let path = security::keep_generated_token(generated_dir, port, &token)?;
        return Ok((token, format!("localraster: control token file: {}", path.display())));
    }
    let token = security::server_token(supplied.as_deref(), token_file.as_deref())?;
    let notice = match token_file {
        Some(path) => format!("localraster: control token file: {}", path.display()),
        None => "localraster: using supplied control token".to_owned(),
    };
    Ok((token, notice))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_dir(name: &str) -> std::path::PathBuf {
        let dir = crate::test_temp::temp_dir().join(format!("localraster-control-auth-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        dir
    }

    fn generated() -> ControlArgs {
        ControlArgs { control_token: None, control_token_file: None }
    }

    /// A generated token goes to a private file named after the port; standard error names the
    /// file and never shows the token.
    #[test]
    fn a_generated_token_is_written_to_a_file_and_never_printed() {
        let dir = temp_dir("generated");
        let (token, notice) = control_auth(47_001, generated(), Some(&dir)).unwrap();
        let path = dir.join("control-47001.token");
        let written = std::fs::read_to_string(&path).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(written.trim(), token, "the file holds the token");
        assert_eq!(notice, format!("localraster: control token file: {}", path.display()));
        assert!(!notice.contains(&token), "the token must not reach standard error: {notice}");
    }

    /// A client reads the generated file with `--control-token-file`.
    #[test]
    fn a_client_reads_the_generated_token_file() {
        let dir = temp_dir("client");
        let (token, _) = control_auth(47_002, generated(), Some(&dir)).unwrap();
        let client = security::client_token(None, Some(&dir.join("control-47002.token")));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(client.unwrap(), token);
    }

    /// No folder to keep a generated token in, or one that cannot be written: an error, never
    /// a token only this process knows (or one printed instead).
    #[test]
    fn a_generated_token_that_cannot_be_kept_is_an_error() {
        assert!(control_auth(47_003, generated(), None).is_err(), "no folder");
        let dir = temp_dir("blocked");
        std::fs::create_dir_all(&dir).unwrap();
        // A file where the folder should be.
        let blocked = dir.join("not-a-folder");
        std::fs::write(&blocked, "x").unwrap();
        let result = control_auth(47_004, generated(), Some(&blocked));
        let _ = std::fs::remove_dir_all(&dir);
        assert!(result.is_err(), "an unwritable folder");
    }

    /// A supplied token is used as given and never printed.
    #[test]
    fn a_supplied_token_is_not_printed_and_writes_no_file() {
        let dir = temp_dir("supplied");
        let token = "0123456789abcdef".repeat(4);
        let (used, notice) = control_auth(47_005, ControlArgs { control_token: Some(token.clone()), control_token_file: None }, Some(&dir)).unwrap();
        assert_eq!(used, token);
        assert_eq!(notice, "localraster: using supplied control token");
        assert!(!dir.exists(), "no file for a supplied token");
    }

    #[cfg(unix)]
    #[test]
    fn the_generated_token_file_and_its_folder_are_private() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("mode");
        control_auth(47_006, generated(), Some(&dir)).unwrap();
        let file = std::fs::metadata(dir.join("control-47006.token")).unwrap().permissions().mode() & 0o777;
        let folder = std::fs::metadata(&dir).unwrap().permissions().mode() & 0o777;
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(file, 0o600);
        assert_eq!(folder, 0o700);
    }

    /// A world-readable leftover is replaced by an owner-only file, not reused with its mode.
    #[cfg(unix)]
    #[test]
    fn a_loose_leftover_is_replaced_by_a_private_file() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("loose");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("control-47008.token");
        std::fs::write(&path, "stale").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o644)).unwrap();
        let (token, _) = control_auth(47_008, generated(), Some(&dir)).unwrap();
        let meta = std::fs::symlink_metadata(&path).unwrap();
        let written = std::fs::read_to_string(&path).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(meta.file_type().is_file());
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        assert_eq!(written.trim(), token);
    }

    /// A leftover that is a link to a file elsewhere is replaced by a regular file; the link's
    /// target is neither written nor removed.
    #[cfg(unix)]
    #[test]
    fn a_linked_leftover_is_replaced_and_its_target_left_alone() {
        use std::os::unix::fs::PermissionsExt;
        let dir = temp_dir("linked");
        let outside = temp_dir("linked-target");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        let target = outside.join("victim.txt");
        std::fs::write(&target, "keep me").unwrap();
        let path = dir.join("control-47009.token");
        std::os::unix::fs::symlink(&target, &path).unwrap();
        let (token, _) = control_auth(47_009, generated(), Some(&dir)).unwrap();
        let meta = std::fs::symlink_metadata(&path).unwrap();
        let written = std::fs::read_to_string(&path).unwrap_or_default();
        let victim = std::fs::read_to_string(&target).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        let _ = std::fs::remove_dir_all(&outside);
        assert!(meta.file_type().is_file(), "a regular file, not the link");
        assert_eq!(meta.permissions().mode() & 0o777, 0o600);
        assert_eq!(written.trim(), token);
        assert_eq!(victim, "keep me");
    }

    /// A file left by an earlier run (possibly with looser permissions) is replaced.
    #[test]
    fn a_leftover_token_file_is_replaced() {
        let dir = temp_dir("leftover");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("control-47007.token"), "stale").unwrap();
        let (token, _) = control_auth(47_007, generated(), Some(&dir)).unwrap();
        let written = std::fs::read_to_string(dir.join("control-47007.token")).unwrap_or_default();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(written.trim(), token);
    }
}
