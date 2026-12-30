//! Autosave and crash recovery (architecture §9): the same incremental writer
//! saves a document *snapshot* into a recovery directory on a background
//! thread, so the UI never blocks.
//!
//! Layout: `<recovery_dir>/<key>.pcraft/` (directory bundles, so repeated
//! autosaves write only changed tiles) plus `<key>.json` with
//! [`RecoveryInfo`]. Native targets only (threads and a filesystem).
//!
//! [`RecoveryStore`] is the app-facing lifecycle: an entry is only deleted once
//! the document is saved or closed, never just because it was recovered.
//!
//! Several processes may share the directory, and one that crashed may still be writing its last
//! copies when the app is started again. Each holds `<key>.lock` (an OS lock, which ends with the
//! process) for every entry it writes or opened, and leaves the entries of the others alone.

use std::collections::BTreeSet;
use std::collections::HashMap;
use std::fs::{File, OpenOptions, TryLockError};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;
use std::time::{SystemTime, UNIX_EPOCH};

use localraster_doc::Document;
use serde::{Deserialize, Serialize};

use crate::{FormatError, PcraftWriter, Result, SaveOptions, SaveStats};

/// Sidecar describing an autosave.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RecoveryInfo {
    pub key: String,
    pub document_name: String,
    /// Where the user last saved the document, if anywhere.
    pub original_path: Option<String>,
    /// Seconds since the Unix epoch.
    pub saved_at: u64,
    pub revision: u64,
}

/// One recoverable document found by [`list_recovery`].
#[derive(Debug, Clone, PartialEq)]
pub struct RecoveryEntry {
    pub info: RecoveryInfo,
    pub bundle: PathBuf,
}

struct Job {
    snapshot: Arc<Document>,
    info: RecoveryInfo,
    opts: SaveOptions,
}

/// One completed revision's disk-write outcome (distinct from enqueue success).
type SaveOutcome = (u64, std::result::Result<(), String>);
type CompletedWrites = Arc<Mutex<Vec<SaveOutcome>>>;

/// The snapshot to write next. A newer one takes its place, so a disk that does not answer holds
/// one snapshot being written and one waiting, however many are asked for.
type Waiting = Arc<Mutex<Option<Job>>>;

/// Background autosaver for one document. Requests are coalesced: if saves
/// arrive faster than they complete, only the newest snapshot is written.
pub struct Autosaver {
    dir: PathBuf,
    key: String,
    waiting: Waiting,
    /// Tells the worker to look at `waiting`.
    tx: Option<Sender<()>>,
    handle: Option<JoinHandle<()>>,
    last: Arc<Mutex<Option<Result<SaveStats>>>>,
    /// Per-request write outcomes, delivered to the desktop without blocking its frame.
    completed: CompletedWrites,
}

fn sanitize(key: &str) -> String {
    let s: String = key.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' || c == '_' { c } else { '_' }).collect();
    if s.is_empty() { "untitled".into() } else { s }
}

impl Autosaver {
    /// `key` identifies the document across autosaves (e.g. its DocId).
    pub fn new(recovery_dir: impl Into<PathBuf>, key: &str) -> Self {
        let dir = recovery_dir.into();
        let key = sanitize(key);
        let (bundle, sidecar) = (dir.join(format!("{key}.pcraft")), dir.join(format!("{key}.json")));
        let mut kept = None;
        Self::with_writer(dir, key, move |job| {
            std::fs::create_dir_all(&bundle)?;
            // Out of its place while it writes: what it knows of the bundle may be wrong after a panic, so the next copy
            // starts with a new one.
            let mut writer = kept.take().unwrap_or_else(PcraftWriter::new);
            let stats = writer.save_dir(&job.snapshot, &bundle, &job.opts);
            kept = Some(writer);
            let stats = stats?;
            write_sidecar(&sidecar, &serde_json::to_vec_pretty(&job.info)?)?;
            Ok(stats)
        })
    }

    /// `write` runs on the worker thread, once for each snapshot written, and again after it panicked.
    fn with_writer(dir: PathBuf, key: String, write: impl FnMut(&Job) -> Result<SaveStats> + Send + 'static) -> Self {
        let (tx, rx) = mpsc::channel::<()>();
        let waiting = Waiting::default();
        let last = Arc::new(Mutex::new(None));
        let completed = Arc::new(Mutex::new(Vec::new()));
        let last2 = last.clone();
        let completed2 = completed.clone();
        let waiting2 = waiting.clone();
        // A thread that never started must not look like a working autosave: record the
        // failure where `last_result`/`flush` report it, so recovery health checks see it.
        let spawned = std::thread::Builder::new().name(format!("autosave-{key}")).spawn(move || worker(rx, waiting2, write, last2, completed2));
        let handle = match spawned {
            Ok(h) => Some(h),
            Err(e) => {
                note(&last, Err(FormatError::Io(std::io::Error::other(format!("the autosave thread could not start: {e}")))));
                None
            }
        };
        Autosaver { dir, key, waiting, tx: Some(tx), handle, last, completed }
    }

    pub fn bundle_path(&self) -> PathBuf {
        self.dir.join(format!("{}.pcraft", self.key))
    }

    /// Queue a snapshot for saving (returns immediately). Existing callers that only
    /// need best-effort autosaving can use this; the app uses `request_checked`.
    pub fn request(&self, snapshot: Arc<Document>, revision: u64, original_path: Option<String>, opts: SaveOptions) {
        let _ = self.request_checked(snapshot, revision, original_path, opts);
    }

    /// Queue a snapshot, reporting a worker that could not start or has stopped.
    /// Success here means queued, not written: use `take_completed` for write outcomes.
    pub fn request_checked(&self, snapshot: Arc<Document>, revision: u64, original_path: Option<String>, opts: SaveOptions) -> std::result::Result<(), String> {
        let info = RecoveryInfo {
            key: self.key.clone(),
            document_name: snapshot.name.clone(),
            original_path,
            saved_at: SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0),
            revision,
        };
        let tx = self.tx.as_ref().ok_or_else(|| "autosave worker is stopped".to_string())?;
        let older = self.waiting.lock().unwrap_or_else(PoisonError::into_inner).replace(Job { snapshot, info, opts });
        drop(older);
        tx.send(()).map_err(|_| self.last_result().and_then(std::result::Result::err).unwrap_or_else(|| "autosave worker is unavailable".to_string()))
    }

    /// Drain completed write results without waiting for the worker.
    pub fn take_completed(&self) -> Vec<(u64, std::result::Result<(), String>)> {
        self.completed.lock().map(|mut results| std::mem::take(&mut *results)).unwrap_or_default()
    }

    /// Result of the most recent completed save.
    pub fn last_result(&self) -> Option<std::result::Result<SaveStats, String>> {
        let g = self.last.lock().ok()?;
        g.as_ref().map(|r| r.as_ref().map(|s| *s).map_err(|e| e.to_string()))
    }

    /// Finish pending saves and stop the thread.
    pub fn flush(mut self) -> Option<std::result::Result<SaveStats, String>> {
        self.shutdown();
        self.last_result()
    }

    /// The document was saved normally or closed: drop its recovery data.
    pub fn discard(mut self) -> Result<()> {
        self.shutdown();
        remove_entry(&self.dir, &self.key)
    }

    /// Whether nothing asked for from now on would be written: the thread never started, or ended.
    fn stopped(&self) -> bool {
        self.tx.is_none() || self.handle.as_ref().is_none_or(JoinHandle::is_finished)
    }

    fn shutdown(&mut self) {
        self.tx.take();
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl Drop for Autosaver {
    fn drop(&mut self) {
        self.shutdown();
    }
}

fn worker(
    rx: Receiver<()>,
    waiting: Waiting,
    mut write: impl FnMut(&Job) -> Result<SaveStats>,
    last: Arc<Mutex<Option<Result<SaveStats>>>>,
    completed: CompletedWrites,
) {
    while rx.recv().is_ok() {
        let job = waiting.lock().unwrap_or_else(PoisonError::into_inner).take();
        // A newer request replaced this one, and was written already.
        let Some(job) = job else { continue };
        // A panic in the writer is a failed write, or whoever waits for the outcome would wait for nothing. The copy on the
        // disk is the one before, whose manifest is replaced last. The worker goes on: one that ended here would refuse every
        // later copy of the document, or take one that nobody writes.
        let written = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| write(&job)));
        let r = written.unwrap_or_else(|_| Err(FormatError::Io(std::io::Error::other("internal error (logged)"))));
        if let Ok(mut results) = completed.lock() {
            results.push((job.info.revision, r.as_ref().map(|_| ()).map_err(ToString::to_string)));
        }
        if let Ok(mut g) = last.lock() {
            *g = Some(r);
        }
    }
}

/// Publish a recovery sidecar atomically: a flushed temporary file renamed over the old one.
///
/// The replacing step is a plain rename on every platform, never `ReplaceFileW` (what
/// [`crate::atomic::RealFs`] uses on Windows to keep a user file's ACL and named streams). That
/// call first moves the old file to a backup name and only then moves the new one in, so for a
/// moment `<key>.json` does not exist: a listing in between took the entry for a sidecar-less
/// bundle and listed it twice, or not at all (#9034). A rename swaps the name in one step, and
/// recovery data is private to the app, so there is no metadata to keep.
fn write_sidecar(path: &Path, bytes: &[u8]) -> Result<()> {
    struct SidecarFs;
    impl crate::atomic::AtomicFs for SidecarFs {
        // As before: Windows refuses a read-only sidecar up front, Unix replaces it.
        #[cfg(not(unix))]
        fn is_readonly(&self, path: &Path) -> bool {
            crate::atomic::RealFs.is_readonly(path)
        }
        fn write_new(&self, tmp: &Path, bytes: &[u8]) -> std::io::Result<()> {
            #[cfg(unix)]
            {
                use std::io::Write;
                use std::os::unix::fs::OpenOptionsExt;
                let mut f = std::fs::OpenOptions::new().write(true).create_new(true).mode(0o600).open(tmp)?;
                f.write_all(bytes)?;
                crate::atomic::sync_file(&f)
            }
            #[cfg(not(unix))]
            {
                crate::atomic::RealFs.write_new(tmp, bytes)
            }
        }
        fn rename(&self, from: &Path, to: &Path) -> std::io::Result<()> {
            crate::atomic::RealFs.rename(from, to)
        }
        // `replace_existing` keeps the trait's default: this same one-step rename.
        fn remove(&self, path: &Path) -> std::io::Result<()> {
            crate::atomic::RealFs.remove(path)
        }
        fn sync_dir(&self, dir: &Path) -> std::io::Result<()> {
            crate::atomic::RealFs.sync_dir(dir)
        }
        fn copy_metadata(&self, from: &Path, to: &Path) -> std::io::Result<()> {
            crate::atomic::RealFs.copy_metadata(from, to)
        }
    }
    crate::atomic::atomic_write_with(&SidecarFs, crate::atomic::RenameRetry::platform(), path, bytes)?;
    Ok(())
}

fn read_sidecar_bounded(path: &Path, max: usize) -> Option<Vec<u8>> {
    use std::io::Read;
    #[cfg(unix)]
    let mut file = {
        use rustix::fs::{Mode, OFlags, open};
        let fd = open(path, OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::NONBLOCK | OFlags::CLOEXEC, Mode::empty()).ok()?;
        let file = std::fs::File::from(fd);
        if !file.metadata().ok()?.is_file() {
            return None;
        }
        let _ = rustix::fs::fcntl_setfl(&file, OFlags::empty());
        file
    };
    #[cfg(not(unix))]
    let mut file = {
        if !std::fs::symlink_metadata(path).ok()?.file_type().is_file() {
            return None;
        }
        let file = std::fs::File::open(path).ok()?;
        if !file.metadata().ok()?.is_file() {
            return None;
        }
        file
    };
    let mut bytes = Vec::new();
    (&mut file).take((max as u64).saturating_add(1)).read_to_end(&mut bytes).ok()?;
    if bytes.len() > max {
        return None;
    }
    Some(bytes)
}

/// Recoverable documents in `recovery_dir`, newest first. A sidecar must be named after its own
/// (sanitized) key, so a stray or hand-edited one can never point outside the directory.
///
/// Each key is looked at once, after the directory has been read: an autosave may publish a
/// document's first sidecar while the listing runs, and judging the bundle and the sidecar as
/// each name came up listed that bundle twice, or not at all.
pub fn list_recovery(recovery_dir: &Path) -> Vec<RecoveryEntry> {
    let Ok(rd) = std::fs::read_dir(recovery_dir) else {
        return Vec::new();
    };
    let keys: BTreeSet<String> = rd
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            name.strip_suffix(".json").or_else(|| name.strip_suffix(".pcraft")).map(str::to_string)
        })
        .collect();
    let mut out: Vec<RecoveryEntry> = keys.iter().filter_map(|key| recovery_entry(recovery_dir, key)).collect();
    out.sort_by(|a, b| b.info.saved_at.cmp(&a.info.saved_at).then(a.info.key.cmp(&b.info.key)));
    out
}

/// `key`'s entry. The sidecar is tried again last: it can appear after the first look, once the
/// bundle it describes is committed, and is never removed by a save.
fn recovery_entry(recovery_dir: &Path, key: &str) -> Option<RecoveryEntry> {
    let bundle = recovery_dir.join(format!("{key}.pcraft"));
    sidecar_entry(recovery_dir, key, &bundle).or_else(|| sidecarless_entry(recovery_dir, &bundle)).or_else(|| sidecar_entry(recovery_dir, key, &bundle))
}

fn sidecar_entry(recovery_dir: &Path, key: &str, bundle: &Path) -> Option<RecoveryEntry> {
    let bytes = read_sidecar_bounded(&recovery_dir.join(format!("{key}.json")), 1 << 20)?;
    let info = serde_json::from_slice::<RecoveryInfo>(&bytes).ok()?;
    (sanitize(&info.key) == info.key && info.key == key && bundle.join(crate::store::MANIFEST).is_file())
        .then(|| RecoveryEntry { info, bundle: bundle.to_path_buf() })
}

/// A committed `<key>.pcraft` bundle (its manifest is written last) whose sidecar was never
/// published, e.g. a crash during a document's first autosave. The metadata is rebuilt from the
/// manifest (read like a load reads it) and its modification time. Incomplete bundles (no
/// readable manifest) and bundles with anything at the sidecar's path are not entries.
fn sidecarless_entry(recovery_dir: &Path, bundle: &Path) -> Option<RecoveryEntry> {
    let key = bundle.file_name()?.to_str()?.strip_suffix(".pcraft")?;
    if !std::fs::symlink_metadata(bundle).is_ok_and(|m| m.is_dir())
        || key.is_empty()
        || sanitize(key) != key
        || std::fs::symlink_metadata(recovery_dir.join(format!("{key}.json"))).is_ok()
    {
        return None;
    }
    let meta = std::fs::symlink_metadata(bundle.join(crate::store::MANIFEST)).ok().filter(|m| m.is_file())?;
    let source = crate::store::DirSource { root: bundle.to_path_buf() };
    let manifest = crate::store::read_manifest(&source, &crate::LoadOptions::default()).ok()?;
    let saved_at = meta.modified().ok().and_then(|t| t.duration_since(UNIX_EPOCH).ok()).map_or(0, |d| d.as_secs());
    let info = RecoveryInfo { key: key.to_string(), document_name: manifest.document.name, original_path: None, saved_at, revision: 0 };
    Some(RecoveryEntry { info, bundle: bundle.to_path_buf() })
}

/// Load a recovered document.
pub fn recover(entry: &RecoveryEntry) -> Result<Document> {
    crate::load_path(&entry.bundle)
}

/// Delete a recovery entry.
pub fn discard_recovery(recovery_dir: &Path, entry: &RecoveryEntry) -> Result<()> {
    remove_entry(recovery_dir, &entry.info.key)
}

/// Whose an entry is.
enum Claim {
    /// This process's, for as long as it keeps the file. `None` where files can't be locked: nobody can tell there.
    Ours(Option<File>),
    /// Another process has it.
    Elsewhere,
}

fn lock_path(dir: &Path, key: &str) -> PathBuf {
    dir.join(format!("{key}.lock"))
}

fn claim(dir: &Path, key: &str) -> Claim {
    let file = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(lock_path(dir, key));
    match file.map(|file| (file.try_lock(), file)) {
        Ok((Ok(()), file)) => Claim::Ours(Some(file)),
        Ok((Err(TryLockError::WouldBlock), _)) => Claim::Elsewhere,
        Ok((Err(TryLockError::Error(_)), _)) | Err(_) => Claim::Ours(None),
    }
}

/// Whether a process, this one included, holds `key`'s entry.
fn is_held(dir: &Path, key: &str) -> bool {
    let file = OpenOptions::new().read(true).write(true).open(lock_path(dir, key));
    file.is_ok_and(|file| matches!(file.try_lock(), Err(TryLockError::WouldBlock)))
}

/// The keys that have a lock file.
fn lock_keys(dir: &Path) -> Vec<String> {
    let names = std::fs::read_dir(dir).into_iter().flatten().flatten().filter_map(|e| e.file_name().into_string().ok());
    names.filter_map(|name| name.strip_suffix(".lock").map(str::to_string)).collect()
}

/// The crash-recovery autosaves of one app session, keyed by document id (the `DocId` value).
///
/// New documents save under `doc-<session>-<id>`, with a `<session>` unique to this store: ids
/// restart every launch, so a new document must never overwrite an entry an earlier launch left.
/// A recovered document [adopts](Self::adopt) the entry it was loaded from. Its autosaves replace
/// that entry in place (each save is atomic, so the old copy stays loadable until the new one is
/// complete), and saving or closing it removes the entry. Nothing is deleted just because it was
/// recovered, so a second crash before the next autosave loses nothing.
pub struct RecoveryStore {
    dir: PathBuf,
    session: String,
    savers: HashMap<u64, Autosaver>,
    adopted: HashMap<u64, String>,
    /// The entries of this process, by key.
    locks: HashMap<String, Option<File>>,
    elsewhere: bool,
}

impl RecoveryStore {
    pub fn new(recovery_dir: impl Into<PathBuf>) -> Self {
        use std::sync::atomic::{AtomicU64, Ordering};
        static STORES: AtomicU64 = AtomicU64::new(0);
        let t = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
        let session = format!("{t:x}_{:x}_{:x}", std::process::id(), STORES.fetch_add(1, Ordering::Relaxed));
        let dir = recovery_dir.into();
        sweep_orphans(&dir, ORPHAN_AGE);
        RecoveryStore { dir, session, savers: HashMap::new(), adopted: HashMap::new(), locks: HashMap::new(), elsewhere: false }
    }

    /// Load every recoverable document, newest first, with the entry it came from. Nothing is
    /// deleted: [`adopt`](Self::adopt) each document the app opens. Entries that fail to load stay
    /// on disk untouched.
    pub fn recover(&self) -> Vec<(RecoveryEntry, Document)> {
        list_recovery(&self.dir).into_iter().filter_map(|e| recover(&e).ok().map(|doc| (e, doc))).collect()
    }

    /// The entries that no process has, newest first. From here on they are this one's, and not listed again.
    /// [`Self::elsewhere`] tells whether there are others.
    pub fn recoverable(&mut self) -> Vec<RecoveryEntry> {
        // Before the list: an entry being written for the first time is not in it yet, only its lock is there.
        self.elsewhere = lock_keys(&self.dir).iter().any(|key| !self.locks.contains_key(key) && is_held(&self.dir, key));
        let mut found = Vec::new();
        for RecoveryEntry { info: RecoveryInfo { key, .. }, .. } in list_recovery(&self.dir) {
            if self.locks.contains_key(&key) {
                continue;
            }
            match claim(&self.dir, &key) {
                Claim::Elsewhere => self.elsewhere = true,
                // Read again: whoever had it may have ended since the list, after a newer copy.
                Claim::Ours(lock) => {
                    if let Some(entry) = recovery_entry(&self.dir, &key) {
                        self.locks.insert(key, lock);
                        found.push(entry);
                    }
                }
            }
        }
        found
    }

    /// Whether the last [`Self::recoverable`] left entries out because another process has them: it is open, or is still
    /// writing its last copies. They can be asked for again once it ends.
    pub fn elsewhere(&self) -> bool {
        self.elsewhere
    }

    /// Takes `key`'s entry for this process, if it isn't yet.
    fn hold(&mut self, key: &str) {
        if self.locks.contains_key(key) {
            return;
        }
        // Without the folder the copy fails too, and says so.
        let _ = std::fs::create_dir_all(&self.dir);
        if let Claim::Ours(lock) = claim(&self.dir, key) {
            self.locks.insert(key.to_string(), lock);
        }
    }

    /// Document `doc_id` was opened from the recovery entry `key`: its autosaves now replace that
    /// entry, and [`discard`](Self::discard) removes it.
    pub fn adopt(&mut self, doc_id: u64, key: &str) {
        let key = sanitize(key);
        self.hold(&key);
        self.adopted.insert(doc_id, key);
    }

    /// Queue an autosave of `doc` (returns immediately; see [`Autosaver::request`]).
    pub fn autosave(&mut self, doc: &Arc<Document>, revision: u64, original_path: Option<String>) {
        let _ = self.autosave_checked(doc, revision, original_path);
    }

    /// Queue a snapshot, reporting enqueue failures to the application.
    pub fn autosave_checked(&mut self, doc: &Arc<Document>, revision: u64, original_path: Option<String>) -> std::result::Result<(), String> {
        let id = doc.id.0;
        // One that can't write would refuse every later copy of the document: a new one goes on with the same entry.
        if let Some(stopped) = self.savers.get(&id).filter(|saver| saver.stopped()) {
            self.adopted.entry(id).or_insert(stopped.key.clone());
            self.savers.remove(&id);
        }
        let key = self.adopted.get(&id).cloned().unwrap_or_else(|| format!("doc-{}-{id}", self.session));
        // Before every copy: another process that only looked had the lock for a moment, and this one goes without until then.
        self.hold(&key);
        let saver = self.savers.entry(id).or_insert_with(|| Autosaver::new(&self.dir, &key));
        saver.request_checked(doc.clone(), revision, original_path, SaveOptions::default())
    }

    /// Return completed write outcomes as (document id, revision, outcome), without blocking.
    pub fn take_completed(&mut self) -> Vec<(u64, u64, std::result::Result<(), String>)> {
        self.savers.iter().flat_map(|(&id, saver)| saver.take_completed().into_iter().map(move |(revision, result)| (id, revision, result))).collect()
    }

    /// Finish every queued autosave and wait for it, then return the outcomes as
    /// [`take_completed`](Self::take_completed) does. For a session that ends without asking,
    /// e.g. because the window's graphics device was lost (#3438). The workers stop; a later
    /// autosave of the same document starts a new one on the same entry, so a failed write can be
    /// tried again.
    pub fn flush(&mut self) -> Vec<(u64, u64, std::result::Result<(), String>)> {
        for saver in self.savers.values_mut() {
            saver.shutdown();
        }
        let done = self.take_completed();
        // Keep each entry's key, so a later autosave writes the same entry and a discard (the
        // document was saved or closed meanwhile) still removes it.
        for (id, saver) in self.savers.drain() {
            self.adopted.entry(id).or_insert(saver.key.clone());
        }
        done
    }

    /// Document `doc_id` was saved or closed: remove its recovery data, both its own autosaves
    /// and the entry it adopted. Data that could not be removed is still known, so this can be
    /// called again.
    pub fn discard(&mut self, doc_id: u64) -> Result<()> {
        let own = self.savers.remove(&doc_id).map(|mut saver| {
            saver.shutdown();
            saver.key.clone()
        });
        let adopted = self.adopted.remove(&doc_id);
        let mut result = Ok(());
        for key in own.into_iter().chain(adopted) {
            if let Err(e) = remove_entry(&self.dir, &key) {
                self.adopted.insert(doc_id, key);
                result = Err(e);
            } else if let Some(lock) = self.locks.remove(&key) {
                // Best effort: a lock with no entry is swept later.
                let _ = std::fs::remove_file(lock_path(&self.dir, &key));
                drop(lock);
            }
        }
        result
    }
}

/// How long recovery data must have been left untouched before [`sweep_orphans`] may remove
/// it. Far longer than any save takes, so another running instance's in-progress first
/// autosave (bundle written, sidecar not yet) is never mistaken for an orphan.
const ORPHAN_AGE: std::time::Duration = std::time::Duration::from_secs(24 * 60 * 60);

/// Best-effort removal of recovery data nothing can ever load or clean up:
/// - `<key>.pcraft` bundle folders with no `<key>.json` sidecar and no readable manifest (a
///   crash in the middle of a document's first autosave). A sidecar-less bundle whose manifest
///   was committed is complete and listed by `list_recovery`, so it is kept;
/// - `*.pcsave.tmp` files left by an interrupted atomic write (see [`crate::atomic::temp_name`])
///   that another process created;
/// - `<key>.lock` files with no entry.
///
/// Only entries untouched for at least `min_age`, and that no process holds, are removed. Bundles with a sidecar, symlinks,
/// and anything outside `recovery_dir` are never touched; errors are ignored.
fn sweep_orphans(recovery_dir: &Path, min_age: std::time::Duration) {
    let Ok(rd) = std::fs::read_dir(recovery_dir) else { return };
    let mut bundles = Vec::new();
    for e in rd.flatten() {
        let Ok(ft) = e.file_type() else { continue };
        let path = e.path();
        if ft.is_file() {
            sweep_temp_file(&path, min_age);
            continue;
        }
        if !ft.is_dir() {
            continue;
        }
        let name = e.file_name();
        let Some(key) = name.to_str().and_then(|n| n.strip_suffix(".pcraft")) else { continue };
        if key.is_empty() || sanitize(key) != key {
            continue;
        }
        // Anything at the sidecar's path (even a broken one) keeps the bundle.
        let has_sidecar = std::fs::symlink_metadata(recovery_dir.join(format!("{key}.json"))).is_ok();
        let parts = [path.clone(), path.join("tiles"), path.join("blobs")];
        // A committed bundle is recoverable work: keep exactly what `list_recovery` lists.
        if !has_sidecar
            && !is_held(recovery_dir, key)
            && sidecarless_entry(recovery_dir, &path).is_none()
            && parts.iter().all(|p| untouched_for(p, min_age, true))
        {
            let _ = std::fs::remove_dir_all(&path);
        } else {
            bundles.extend(parts);
        }
    }
    for key in lock_keys(recovery_dir) {
        let path = lock_path(recovery_dir, &key);
        let missing = |extension: &str| std::fs::symlink_metadata(recovery_dir.join(format!("{key}.{extension}"))).is_err();
        if missing("pcraft") && missing("json") && untouched_for(&path, min_age, false) && !is_held(recovery_dir, &key) {
            let _ = std::fs::remove_file(path);
        }
    }
    for dir in bundles {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        for e in rd.flatten() {
            if e.file_type().is_ok_and(|ft| ft.is_file()) {
                sweep_temp_file(&e.path(), min_age);
            }
        }
    }
}

/// Remove `path` if it is an atomic-write temp file of another process, untouched for `min_age`.
fn sweep_temp_file(path: &Path, min_age: std::time::Duration) {
    let Some(name) = path.file_name().and_then(|n| n.to_str()) else { return };
    // `.{stem}.{pid}-{n}.pcsave.tmp`
    let Some(rest) = name.strip_prefix('.').and_then(|n| n.strip_suffix(".pcsave.tmp")) else { return };
    let Some((_, owner)) = rest.rsplit_once('.') else { return };
    let Some(pid) = owner.split_once('-').and_then(|(pid, _)| pid.parse::<u32>().ok()) else { return };
    if pid != std::process::id() && untouched_for(path, min_age, false) {
        let _ = std::fs::remove_file(path);
    }
}

/// Whether `path` was last modified at least `min_age` ago. Unreadable times count as recent;
/// a missing path counts as untouched only when `missing_ok`.
fn untouched_for(path: &Path, min_age: std::time::Duration, missing_ok: bool) -> bool {
    match std::fs::symlink_metadata(path) {
        Ok(m) => m.modified().ok().and_then(|t| SystemTime::now().duration_since(t).ok()).is_some_and(|age| age >= min_age),
        Err(e) => missing_ok && e.kind() == std::io::ErrorKind::NotFound,
    }
}

fn remove_entry(dir: &Path, key: &str) -> Result<()> {
    if sanitize(key) != key {
        return Err(FormatError::corrupt("recovery entry key contains path components"));
    }
    let bundle = dir.join(format!("{key}.pcraft"));
    if bundle.exists() {
        std::fs::remove_dir_all(bundle)?;
    }
    let sidecar = dir.join(format!("{key}.json"));
    if sidecar.exists() {
        std::fs::remove_file(sidecar)?;
    }
    Ok(())
}

/// Record the outcome of the last save attempt where `last_result`/`flush` report it. A
/// poisoned lock keeps the previous result rather than panicking in a crash-recovery path.
fn note(last: &Arc<Mutex<Option<Result<SaveStats>>>>, r: Result<SaveStats>) {
    if let Ok(mut g) = last.lock() {
        *g = Some(r);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_spawn_failure_is_reported_not_silent() {
        // What the spawn-failure arm of `Autosaver::new` records: recovery health checks
        // read this through `last_result`/`flush` instead of seeing a working autosave.
        let last = Arc::new(Mutex::new(None));
        note(&last, Err(FormatError::Io(std::io::Error::other("the autosave thread could not start: resources"))));
        let g = last.lock().expect("lock");
        let err = g.as_ref().and_then(|r| r.as_ref().err()).expect("the failure is recorded");
        let msg = err.to_string();
        assert!(msg.contains("could not start"), "{msg}");
    }

    /// With a disk that does not answer, each autosave interval brings a newer snapshot: only the newest waits, or the
    /// memory of every one of them would be held.
    #[test]
    fn a_disk_that_does_not_answer_keeps_only_the_newest_snapshot_waiting() {
        let (started, start) = mpsc::channel();
        let (release, wait) = mpsc::channel::<()>();
        let write = move |job: &Job| {
            let _ = started.send(job.info.revision);
            let _ = wait.recv_timeout(std::time::Duration::from_secs(20));
            Err(FormatError::Io(std::io::Error::other("the disk went away")))
        };
        let saver = Autosaver::with_writer(PathBuf::new(), "stuck".into(), write);
        let size = localraster_doc::Size { width: 4, height: 4 };
        let doc = || Arc::new(Document::new("Kept", size, localraster_color::ColorMode::Rgb, localraster_color::SampleType::U8));
        let docs = [doc(), doc(), doc(), doc()];
        let ask = |i: usize| saver.request_checked(docs[i].clone(), i as u64, None, SaveOptions::default()).unwrap();
        ask(0);
        assert_eq!(start.recv_timeout(std::time::Duration::from_secs(20)), Ok(0));
        (1..4).for_each(ask);
        let held = docs.each_ref().map(|doc| Arc::strong_count(doc) - 1);
        drop(release);
        assert_eq!(held, [1, 0, 0, 1], "the one being written and the newest");
        assert!(saver.flush().is_some_and(|last| last.is_err()));
        assert_eq!(start.try_iter().collect::<Vec<_>>(), [3], "the newest is written once the disk answers");
    }

    /// The outcome of a write whose writer panics is a failure, so nobody waits for it for good, and the copy from before
    /// stays what is recovered, however far the new one got. What is asked for next is written, at once or later.
    #[test]
    fn a_writer_that_panics_is_a_failed_write_and_leaves_the_copy_from_before() {
        let dir = std::env::temp_dir().join(format!("pcraft-panic-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let size = localraster_doc::Size { width: 300, height: 300 };
        let doc = |name, color| Arc::new(Document::with_background(name, size, localraster_color::ColorMode::Rgb, localraster_color::SampleType::U8, color));
        let before = doc("Before", localraster_color::Color::WHITE);
        let first = Autosaver::new(&dir, "kept");
        first.request(before.clone(), 1, None, SaveOptions::default());
        assert!(first.flush().is_some_and(|written| written.is_ok()));
        let bundle = dir.join("kept.pcraft");
        let saver = Autosaver::with_writer(dir.clone(), "kept".into(), move |job| {
            if job.info.revision == 2 {
                // A tile of the new document is there already when the panic comes.
                std::fs::write(bundle.join("tiles").join("half.zst"), b"half a tile")?;
                panic!("the writer");
            }
            PcraftWriter::new().save_dir(&job.snapshot, &bundle, &job.opts)
        });
        let after = doc("After", localraster_color::Color::BLACK);
        let outcome = |revision| {
            saver.request_checked(after.clone(), revision, None, SaveOptions::default()).unwrap();
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
            loop {
                let done = saver.take_completed();
                if !done.is_empty() || std::time::Instant::now() >= deadline {
                    return done;
                }
                std::thread::yield_now();
            }
        };
        let copy = || list_recovery(&dir).iter().map(|entry| recover(entry).unwrap()).collect::<Vec<_>>();
        let (failed, kept) = (outcome(2), copy());
        let (written, new) = (outcome(3), copy());
        drop(saver);
        std::fs::remove_dir_all(&dir).ok();
        assert!(matches!(failed.as_slice(), [(2, Err(_))]), "{failed:?}");
        assert_eq!(kept, [(*before).clone()]);
        assert!(matches!(written.as_slice(), [(3, Ok(()))]), "{written:?}");
        assert_eq!(new, [(*after).clone()]);
    }

    /// A thread that is gone, or never started, does not refuse the document's copies for the rest of the session.
    #[test]
    fn a_worker_that_is_gone_is_replaced_on_the_same_entry() {
        let dir = std::env::temp_dir().join(format!("pcraft-gone-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let mut store = RecoveryStore::new(&dir);
        let size = localraster_doc::Size { width: 4, height: 4 };
        let doc = Arc::new(Document::new("Kept", size, localraster_color::ColorMode::Rgb, localraster_color::SampleType::U8));
        store.autosave_checked(&doc, 1, None).unwrap();
        store.savers.values_mut().for_each(Autosaver::shutdown);
        let asked = store.autosave_checked(&doc, 2, None);
        let written = store.flush();
        let revisions: Vec<_> = list_recovery(&dir).iter().map(|entry| entry.info.revision).collect();
        std::fs::remove_dir_all(&dir).ok();
        assert_eq!(asked, Ok(()));
        assert!(matches!(written.as_slice(), [(_, 2, Ok(()))]), "{written:?}");
        assert_eq!(revisions, [2], "the same entry");
    }

    /// A process that crashed writes its last copies after its window is gone, for up to two minutes, and the app is started
    /// again in the meantime. The copy from before is not opened, replaced or deleted under it: the new one is, once written.
    #[test]
    fn an_entry_is_recovered_by_one_process_once_its_writer_ended() {
        let dir = std::env::temp_dir().join(format!("pcraft-elsewhere-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let size = localraster_doc::Size { width: 4, height: 4 };
        let doc = |name| Document::new(name, size, localraster_color::ColorMode::Rgb, localraster_color::SampleType::U8);
        let (old, mut new) = (doc("Old"), doc("New"));
        new.id = old.id;
        let mut looks = Vec::new();
        let mut look = |store: &mut RecoveryStore| {
            let names: Vec<_> = store.recoverable().into_iter().map(|entry| entry.info.document_name).collect();
            looks.push((names, store.elsewhere()));
        };
        let (mut first, mut second) = (RecoveryStore::new(&dir), RecoveryStore::new(&dir));
        // Its first copy is not complete yet: there is only the lock.
        first.adopt(old.id.0, "kept");
        look(&mut second);
        first.autosave_checked(&Arc::new(old.clone()), 1, None).unwrap();
        assert!(first.flush().iter().all(|(_, _, written)| written.is_ok()));
        look(&mut second);
        look(&mut first);
        sweep_orphans(&dir, std::time::Duration::ZERO);
        first.autosave_checked(&Arc::new(new.clone()), 2, None).unwrap();
        drop(first);
        look(&mut second);
        let mut third = RecoveryStore::new(&dir);
        look(&mut third);
        look(&mut second);
        second.adopt(7, "kept");
        let discarded = second.discard(7);
        look(&mut third);
        let left = std::fs::read_dir(&dir).unwrap().count();
        std::fs::remove_dir_all(&dir).ok();
        let new = vec!["New".to_string()];
        let nothing = Vec::new;
        assert_eq!(looks, [(nothing(), true), (nothing(), true), (nothing(), false), (new, false), (nothing(), true), (nothing(), false), (nothing(), false)]);
        assert!(discarded.is_ok());
        assert_eq!(left, 0, "no lock is left behind");
    }

    /// A recovery entry that could not be deleted is still known: asking again deletes it.
    #[test]
    fn a_refused_deletion_can_be_asked_for_again() {
        let dir = std::env::temp_dir().join(format!("pcraft-discard-{}", std::process::id()));
        let mut store = RecoveryStore::new(&dir);
        let size = localraster_doc::Size { width: 4, height: 4 };
        let doc = Arc::new(Document::new("Kept", size, localraster_color::ColorMode::Rgb, localraster_color::SampleType::U8));
        store.autosave(&doc, 1, None);
        assert!(store.flush().iter().all(|(_, _, written)| written.is_ok()));
        let sidecar = list_recovery(&dir).pop().map(|e| dir.join(format!("{}.json", e.info.key))).expect("an entry");
        // A folder in the place of the file is refused on every system.
        std::fs::remove_file(&sidecar).unwrap();
        std::fs::create_dir(&sidecar).unwrap();
        let refused = store.discard(doc.id.0);
        std::fs::remove_dir(&sidecar).unwrap();
        std::fs::write(&sidecar, "{}").unwrap();
        let again = store.discard(doc.id.0);
        let left = sidecar.exists();
        std::fs::remove_dir_all(&dir).ok();
        assert!(refused.is_err() && again.is_ok());
        assert!(!left, "the entry was forgotten with its deletion refused");
    }

    #[test]
    fn sweep_removes_orphaned_bundles_and_foreign_temp_files_only() {
        let dir = std::env::temp_dir().join(format!(
            "pcraft-sweep-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
        ));
        let doc = Arc::new(Document::new(
            "Kept",
            localraster_doc::Size { width: 4, height: 4 },
            localraster_color::ColorMode::Rgb,
            localraster_color::SampleType::U8,
        ));
        let saver = Autosaver::new(&dir, "kept");
        saver.request(doc.clone(), 1, None, SaveOptions::default());
        assert!(saver.flush().is_some_and(|r| r.is_ok()));
        // A first autosave that crashed before its sidecar was written.
        let orphan = dir.join("doc-crashed-1.pcraft");
        std::fs::create_dir_all(orphan.join("tiles")).unwrap();
        std::fs::write(orphan.join("tiles/abc.zst"), b"partial").unwrap();
        // Stale temp files: another process's (swept) and this process's (kept, may be in flight).
        let foreign = [dir.join(".kept.json.4294967294-3.pcsave.tmp"), dir.join("kept.pcraft/.manifest.json.4294967294-0.pcsave.tmp")];
        let own = dir.join(format!(".kept.json.{}-9.pcsave.tmp", std::process::id()));
        for p in foreign.iter().chain([&own]) {
            std::fs::write(p, b"tmp").unwrap();
        }
        // Not ours to judge: unparsable temp names, unrelated files.
        let other = dir.join("notes.txt");
        std::fs::write(&other, b"user file").unwrap();

        // Fresh data is never swept.
        sweep_orphans(&dir, std::time::Duration::from_secs(3600));
        assert!(orphan.is_dir() && foreign.iter().all(|p| p.is_file()));

        sweep_orphans(&dir, std::time::Duration::ZERO);
        assert!(!orphan.exists(), "a bundle without a sidecar is swept");
        assert!(foreign.iter().all(|p| !p.exists()), "another process's temp files are swept");
        assert!(own.is_file(), "this process's temp files are kept");
        assert!(other.is_file());
        let entries = list_recovery(&dir);
        assert_eq!(entries.len(), 1, "the complete entry survives");
        assert_eq!(recover(&entries[0]).unwrap(), *doc);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn a_committed_bundle_without_a_sidecar_is_listed_and_survives_the_sweep() {
        let dir = std::env::temp_dir().join(format!(
            "pcraft-nosidecar-{}-{}",
            std::process::id(),
            SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0)
        ));
        let doc = Arc::new(Document::new(
            "Lost",
            localraster_doc::Size { width: 4, height: 4 },
            localraster_color::ColorMode::Rgb,
            localraster_color::SampleType::U8,
        ));
        let saver = Autosaver::new(&dir, "first");
        saver.request(doc.clone(), 1, None, SaveOptions::default());
        assert!(saver.flush().is_some_and(|r| r.is_ok()));
        // The crash: the bundle was committed, the sidecar never published.
        std::fs::remove_file(dir.join("first.json")).unwrap();

        let entries = list_recovery(&dir);
        assert_eq!(entries.len(), 1, "the committed bundle is discoverable");
        assert_eq!((entries[0].info.key.as_str(), entries[0].info.document_name.as_str()), ("first", "Lost"));
        assert_eq!(recover(&entries[0]).unwrap(), *doc);

        sweep_orphans(&dir, std::time::Duration::ZERO);
        assert!(dir.join("first.pcraft").is_dir(), "aged cleanup keeps a committed bundle");

        // Incomplete bundles (no manifest, or one that does not read) are neither listed nor kept.
        let partial = dir.join("partial.pcraft");
        std::fs::create_dir_all(partial.join("tiles")).unwrap();
        let broken = dir.join("broken.pcraft");
        std::fs::create_dir_all(&broken).unwrap();
        std::fs::write(broken.join("manifest.json"), b"{").unwrap();
        assert_eq!(list_recovery(&dir).len(), 1);
        sweep_orphans(&dir, std::time::Duration::ZERO);
        assert!(!partial.exists() && !broken.exists());
        assert!(dir.join("first.pcraft").is_dir());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
