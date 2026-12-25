//! The temporary folder of a test, for this crate's unit tests and, by its path, for `tests/it` and the desktop app's.

use std::path::{Path, PathBuf};

/// A folder that goes when the thread of its test ends, passed or failed: the tests run one to a thread.
struct Folder(PathBuf);

impl Drop for Folder {
    fn drop(&mut self) {
        // A worker the test started may still be closing a file: Windows does not delete an open one.
        for _ in 0..40 {
            if std::fs::remove_dir_all(&self.0).is_ok() || !self.0.exists() {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        eprintln!("left behind: {}", self.0.display());
    }
}

/// In the place of [`std::env::temp_dir`]: a folder of the test that asks, the same each time it does. Not for a thread
/// the test starts, whose folder would go with that thread.
pub fn temp_dir() -> PathBuf {
    static NEXT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    thread_local! {
        static FOLDER: Folder = {
            let n = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
            // Short: a Unix socket's whole path has to fit in about a hundred bytes.
            let folder = std::env::temp_dir().join(format!("lr-test-{}-{n}", std::process::id()));
            std::fs::create_dir_all(&folder).expect("the temporary folder of a test");
            Folder(folder)
        };
    }
    FOLDER.with(|folder| Path::to_path_buf(&folder.0))
}

#[test]
fn the_folder_of_a_test_goes_with_it_even_when_it_fails() {
    let (send, folder) = std::sync::mpsc::channel();
    let failed = std::thread::spawn(move || {
        std::fs::write(temp_dir().join("a file"), b"x").expect("written");
        send.send(temp_dir()).expect("sent");
        // A failure without the message of a panic.
        std::panic::resume_unwind(Box::new(()));
    })
    .join();
    let folder = folder.recv().expect("the folder");
    assert!(failed.is_err() && folder != temp_dir() && !folder.exists());
}
