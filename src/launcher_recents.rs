//! Persistent recent-command history for the launcher.
//!
//! [`RecentStore`] is the pure core: a bounded, most-recent-first list of
//! command ids. Touching an id promotes it to the front, collapses any earlier
//! occurrence (no duplicates) and evicts the least recently used id once the
//! cap is exceeded. Serialization is a compact JSON array of ids in exactly
//! that order, so equal histories always produce byte-identical JSON.
//!
//! [`FileRecentStore`] is the thin host adapter: it holds a caller-supplied
//! path plus a cap policy, saves through a temp-file + rename cycle (so a
//! crashed process cannot leave a half-written history), and degrades to an
//! empty store when the file is missing, unreadable or corrupt. Loading never
//! fails and never rewrites a damaged file.
//!
//! # HONEST SCOPE / RESIDUAL
//!
//! * The store remembers ids only. It does not know about commands, titles,
//!   scoring, or whether an id still exists in the current palette; a host must
//!   filter stale ids when it renders.
//! * The cap is host policy, not persisted data. [`RecentStore::to_json`]
//!   writes only ids, and [`RecentStore::from_json`] rebuilds with
//!   [`DEFAULT_CAP`]. [`FileRecentStore::with_cap`] supplies the cap used on
//!   load instead; a byte-for-byte roundtrip of a *custom* cap is therefore not
//!   part of the JSON format.
//! * Atomicity relies on [`crate::atomic_file::replace_file`] and
//!   [`crate::atomic_file::sync_directory`]. Directory fsync is a no-op on
//!   platforms without a portable primitive, so crash durability there rests
//!   on the filesystem's rename semantics rather than an explicit sync.
//! * No clocks, threads, timers, locks (beyond a temp-name counter), or UI
//!   wiring. This module performs file I/O only inside `FileRecentStore`.

use std::{
    fs::{self, OpenOptions},
    io::Write,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

/// Default number of recent command ids retained when no cap is specified.
pub const DEFAULT_CAP: usize = 20;

/// Counter used to keep concurrent atomic writes on distinct temporary files.
static TEMP_FILE_ID: AtomicU64 = AtomicU64::new(1);

/// A JSON decoding or atomic-save failure.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentStoreError(String);

impl RecentStoreError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl std::fmt::Display for RecentStoreError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for RecentStoreError {}

/// Where a [`FileRecentStore::load`] obtained its value. Useful for hosts that
/// want to report a first launch or a recovered corruption, while `load`
/// itself still always succeeds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LoadSource {
    /// A valid history was read from the file.
    Loaded,
    /// The file did not exist; an empty store was returned.
    Missing,
    /// The file existed but was unreadable or corrupt; an empty store was
    /// returned and the file was left untouched.
    Corrupt,
}

/// A bounded, most-recent-first list of command ids. Pure data: no I/O.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RecentStore {
    ids: Vec<String>,
    cap: usize,
}

impl Default for RecentStore {
    fn default() -> Self {
        Self::with_cap(DEFAULT_CAP)
    }
}

impl RecentStore {
    /// An empty store with the [`DEFAULT_CAP`] capacity.
    pub fn new() -> Self {
        Self::default()
    }

    /// An empty store with an explicit capacity. A cap of `0` disables history:
    /// every `touch` leaves the store empty.
    pub fn with_cap(cap: usize) -> Self {
        Self {
            ids: Vec::new(),
            cap,
        }
    }

    /// Maximum number of ids retained.
    pub fn cap(&self) -> usize {
        self.cap
    }

    /// Ids in most-recent-first order.
    pub fn ids(&self) -> &[String] {
        &self.ids
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }

    pub fn is_empty(&self) -> bool {
        self.ids.is_empty()
    }

    /// Whether `id` is currently in the history.
    pub fn contains(&self, id: &str) -> bool {
        self.ids.iter().any(|recent| recent == id)
    }

    /// Forget every id. The cap is unchanged.
    pub fn clear(&mut self) {
        self.ids.clear();
    }

    /// Record `id` as the most recently used command.
    ///
    /// An existing occurrence is removed before the id is inserted at the
    /// front, so the list never contains duplicates and promotion does not grow
    /// it. Excess ids beyond `cap` are evicted from the tail. Returns `true`
    /// when `id` was already present (a promotion), `false` when it was new.
    pub fn touch(&mut self, id: impl Into<String>) -> bool {
        let id = id.into();
        let promoted = if let Some(position) = self.ids.iter().position(|recent| recent == &id) {
            self.ids.remove(position);
            true
        } else {
            false
        };
        self.ids.insert(0, id);
        self.ids.truncate(self.cap);
        promoted
    }

    /// Serialize as a compact JSON array of ids, most recent first. Field-less
    /// and clock-free, so identical histories always serialize identically.
    pub fn to_json(&self) -> String {
        // Serializing a Vec<String> cannot fail.
        serde_json::to_string(&self.ids).expect("recent ids are always serializable")
    }

    /// Parse ids produced by [`Self::to_json`] with the [`DEFAULT_CAP`] cap.
    ///
    /// For tolerance this also accepts an object of the shape `{"ids":[...]}`.
    /// Any other JSON shape, or a non-string element, is an error. Duplicates
    /// are collapsed and entries beyond the cap are evicted in the same way as
    /// repeated [`Self::touch`] calls, so even "valid but sloppy" files cannot
    /// smuggle an oversized or duplicated history into memory.
    pub fn from_json(text: &str) -> Result<Self, RecentStoreError> {
        Self::from_json_with_cap(text, DEFAULT_CAP)
    }

    /// Like [`Self::from_json`], but bounds the restored list with `cap`.
    /// [`FileRecentStore`] uses this to reapply the host's cap on load.
    pub fn from_json_with_cap(text: &str, cap: usize) -> Result<Self, RecentStoreError> {
        let value: serde_json::Value = serde_json::from_str(text).map_err(|error| {
            RecentStoreError::new(format!("invalid recent-history JSON: {error}"))
        })?;
        let elements = match value {
            serde_json::Value::Array(items) => items,
            serde_json::Value::Object(mut object) => object
                .remove("ids")
                .and_then(|value| match value {
                    serde_json::Value::Array(items) => Some(items),
                    _ => None,
                })
                .ok_or_else(|| {
                    RecentStoreError::new("recent-history JSON object has no `ids` array")
                })?,
            _ => {
                return Err(RecentStoreError::new(
                    "recent-history JSON must be an array of strings",
                ));
            }
        };
        // `touch` promotes to the front, so walk the array back-to-front to
        // preserve the file's most-recent-first order. This fold also collapses
        // duplicates (keeping the newest occurrence) and evicts the oldest
        // entries once `cap` is exceeded.
        let mut store = Self::with_cap(cap);
        for element in elements.into_iter().rev() {
            let id = element
                .as_str()
                .ok_or_else(|| RecentStoreError::new("recent id must be a JSON string"))?;
            store.touch(id);
        }
        Ok(store)
    }
}

/// Host-side adapter that persists a [`RecentStore`] at a caller-supplied path.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileRecentStore {
    path: PathBuf,
    cap: usize,
}

impl FileRecentStore {
    /// Adapt `path` with the [`DEFAULT_CAP`] load policy.
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self::with_cap(path, DEFAULT_CAP)
    }

    /// Adapt `path` and enforce `cap` whenever the file is loaded.
    pub fn with_cap(path: impl Into<PathBuf>, cap: usize) -> Self {
        Self {
            path: path.into(),
            cap,
        }
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Cap applied to histories read from disk.
    pub fn cap(&self) -> usize {
        self.cap
    }

    /// Load the history, falling back to an empty store with this adapter's
    /// cap on a missing, unreadable or corrupt file. Never rewrites the file.
    pub fn load(&self) -> RecentStore {
        self.load_detailed().0
    }

    /// [`Self::load`] plus the reason for the result, so a host can distinguish
    /// a first launch from a recovered corruption.
    pub fn load_detailed(&self) -> (RecentStore, LoadSource) {
        let bytes = match fs::read(&self.path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                return (RecentStore::with_cap(self.cap), LoadSource::Missing);
            }
            Err(_) => return (RecentStore::with_cap(self.cap), LoadSource::Corrupt),
        };
        let text = match std::str::from_utf8(&bytes) {
            Ok(text) => text,
            Err(_) => return (RecentStore::with_cap(self.cap), LoadSource::Corrupt),
        };
        match RecentStore::from_json_with_cap(text, self.cap) {
            Ok(store) => (store, LoadSource::Loaded),
            Err(_) => (RecentStore::with_cap(self.cap), LoadSource::Corrupt),
        }
    }

    /// Persist the history with a temp-file + rename cycle. The destination is
    /// replaced only after the full JSON body has been written and flushed; a
    /// failure before the rename leaves the previous file intact and removes
    /// the temporary file. Missing parent directories are created.
    pub fn save(&self, store: &RecentStore) -> Result<(), RecentStoreError> {
        write_atomically(&self.path, &store.to_json())
    }
}

fn write_atomically(path: &Path, contents: &str) -> Result<(), RecentStoreError> {
    let parent = match path.parent() {
        Some(parent) if parent.as_os_str().is_empty() => Path::new("."),
        Some(parent) => parent,
        None => Path::new("."),
    };
    fs::create_dir_all(parent)
        .map_err(|error| RecentStoreError::new(format!("{}: {error}", parent.display())))?;

    let (temporary, mut file) = loop {
        let id = TEMP_FILE_ID.fetch_add(1, Ordering::Relaxed);
        let temporary = parent.join(format!(".ame-recent-{}-{id}.tmp", std::process::id()));
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary)
        {
            Ok(file) => break (temporary, file),
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => {
                return Err(RecentStoreError::new(format!(
                    "{}: {error}",
                    temporary.display()
                )));
            }
        }
    };

    let result = (|| {
        file.write_all(contents.as_bytes())?;
        file.sync_all()?;
        drop(file);
        crate::atomic_file::replace_file(&temporary, path)?;
        crate::atomic_file::sync_directory(parent)
    })();
    if let Err(error) = result {
        let _ = fs::remove_file(&temporary);
        return Err(RecentStoreError::new(format!("{}: {error}", path.display())));
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    static TEST_DIR_ID: AtomicU64 = AtomicU64::new(1);

    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let id = TEST_DIR_ID.fetch_add(1, Ordering::Relaxed);
            let directory = std::env::temp_dir().join(format!(
                "ame-launcher-recents-{}-{id}-{name}",
                std::process::id()
            ));
            let _ = fs::create_dir_all(&directory);
            Self(directory)
        }

        fn path(&self) -> &Path {
            &self.0
        }

        fn file(&self) -> PathBuf {
            self.0.join("recents.json")
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn ids(store: &RecentStore) -> Vec<&str> {
        store.ids().iter().map(String::as_str).collect()
    }

    #[test]
    fn touch_promotes_existing_id_to_front_without_duplicates() {
        let mut store = RecentStore::new();
        assert!(!store.touch("a"));
        assert!(!store.touch("b"));
        assert!(!store.touch("c"));
        assert_eq!(ids(&store), ["c", "b", "a"]);

        assert!(store.touch("a"));
        assert_eq!(ids(&store), ["a", "c", "b"]);
        assert_eq!(store.len(), 3);
        assert_eq!(store.ids().iter().filter(|id| *id == "a").count(), 1);

        assert!(!store.touch("new"));
        assert_eq!(ids(&store), ["new", "a", "c", "b"]);
        assert!(store.contains("b"));
        assert!(!store.contains("missing"));

        store.clear();
        assert!(store.is_empty());
        assert_eq!(store.cap(), DEFAULT_CAP);
    }

    #[test]
    fn cap_eviction_drops_least_recently_used() {
        let mut store = RecentStore::with_cap(3);
        assert_eq!(store.cap(), 3);
        for id in ["a", "b", "c", "d", "e"] {
            store.touch(id);
        }
        assert_eq!(ids(&store), ["e", "d", "c"]);

        // Promoting an older survivor reorders without growing the list.
        assert!(store.touch("d"));
        assert_eq!(ids(&store), ["d", "e", "c"]);
        assert_eq!(store.len(), 3);

        // A new id evicts the current least-recently-used tail.
        assert!(!store.touch("new"));
        assert_eq!(ids(&store), ["new", "d", "e"]);
    }

    #[test]
    fn zero_cap_disables_history() {
        let mut store = RecentStore::with_cap(0);
        store.touch("a");
        store.touch("b");
        assert!(store.is_empty());
        assert!(store.to_json() == "[]");
    }

    #[test]
    fn json_roundtrip_and_deterministic_serialization() {
        let mut store = RecentStore::new();
        store.touch("alpha");
        store.touch("日本語");
        store.touch("🚀 launch");

        let json = store.to_json();
        assert_eq!(json, store.to_json(), "serialization must be deterministic");
        assert_eq!(json, r#"["🚀 launch","日本語","alpha"]"#);

        let restored = RecentStore::from_json(&json).expect("roundtrip");
        assert_eq!(restored, store);
        assert_eq!(ids(&restored), ["🚀 launch", "日本語", "alpha"]);

        // A different touch order yields a different, but still stable, order.
        let mut reordered = RecentStore::new();
        reordered.touch("日本語");
        reordered.touch("alpha");
        reordered.touch("🚀 launch");
        assert_eq!(reordered.to_json(), r#"["🚀 launch","alpha","日本語"]"#);
        assert_eq!(reordered.to_json(), reordered.to_json());
    }

    #[test]
    fn from_json_folds_duplicates_and_rejects_corrupt_shapes() {
        let folded = RecentStore::from_json(r#"["a","b","a"]"#).expect("array");
        assert_eq!(ids(&folded), ["a", "b"]);

        let object = RecentStore::from_json(r#"{"ids":["b","a"]}"#).expect("object form");
        assert_eq!(ids(&object), ["b", "a"]);

        for bad in [
            "",
            "{",
            "null",
            "42",
            r#""a""#,
            r#"["a", 3]"#,
            r#"{"ids":"a"}"#,
            r#"{}"#,
        ] {
            assert!(
                RecentStore::from_json(bad).is_err(),
                "expected `{bad}` to be rejected"
            );
        }
    }

    #[test]
    fn from_json_with_cap_enforces_larger_and_smaller_caps() {
        let all = RecentStore::from_json_with_cap(r#"["a","b","c"]"#, 10).expect("ten");
        assert_eq!(all.cap(), 10);
        assert_eq!(ids(&all), ["a", "b", "c"]);

        let few = RecentStore::from_json_with_cap(r#"["a","b","c"]"#, 2).expect("two");
        assert_eq!(few.cap(), 2);
        assert_eq!(ids(&few), ["a", "b"]);
    }

    #[test]
    fn file_load_falls_back_to_empty_on_missing_or_corrupt_without_rewriting() {
        let directory = TempDir::new("fallback");
        let file = directory.file();
        let adapter = FileRecentStore::new(&file);

        let (store, source) = adapter.load_detailed();
        assert!(store.is_empty());
        assert_eq!(source, LoadSource::Missing);
        assert_eq!(store.cap(), DEFAULT_CAP);

        fs::write(&file, "not json at all").expect("plant corrupt bytes");
        let (store, source) = adapter.load_detailed();
        assert!(store.is_empty());
        assert_eq!(source, LoadSource::Corrupt);
        assert_eq!(fs::read_to_string(&file).expect("still there"), "not json at all");
        assert_eq!(adapter.load().cap(), DEFAULT_CAP);

        fs::write(&file, [0xff, 0xfe, 0x00]).expect("plant non-UTF8 bytes");
        let (store, source) = adapter.load_detailed();
        assert!(store.is_empty());
        assert_eq!(source, LoadSource::Corrupt);
    }

    #[test]
    fn file_save_and_load_roundtrip_with_cap_and_non_ascii_ids() {
        let directory = TempDir::new("roundtrip");
        let file = directory.file();
        let adapter = FileRecentStore::with_cap(&file, 3);

        let mut store = RecentStore::with_cap(3);
        for id in ["一", "二", "三", "四"] {
            store.touch(id);
        }
        assert_eq!(ids(&store), ["四", "三", "二"]);

        adapter.save(&store).expect("atomic save");
        assert_eq!(fs::read_to_string(&file).expect("saved JSON"), store.to_json());

        let (loaded, source) = adapter.load_detailed();
        assert_eq!(source, LoadSource::Loaded);
        assert_eq!(loaded, store);
        assert_eq!(ids(&loaded), ["四", "三", "二"]);
        assert_eq!(loaded.cap(), 3);
    }

    #[test]
    fn file_load_reapplies_host_cap_to_a_longer_file() {
        let directory = TempDir::new("host-cap");
        let file = directory.file();
        let expected: Vec<String> = (0..25).rev().map(|index| format!("id-{index}")).collect();
        fs::write(&file, serde_json::to_string(&expected).expect("ids JSON")).expect("write");

        let adapter = FileRecentStore::with_cap(&file, 50);
        let loaded = adapter.load();
        assert_eq!(loaded.cap(), 50);
        assert_eq!(loaded.len(), 25);
        assert_eq!(loaded.ids().first().map(String::as_str), Some("id-24"));

        let clipped = FileRecentStore::with_cap(&file, 5).load();
        assert_eq!(clipped.cap(), 5);
        assert_eq!(clipped.len(), 5);
        assert_eq!(ids(&clipped), ["id-24", "id-23", "id-22", "id-21", "id-20"]);
    }

    #[test]
    fn save_creates_parent_directories_and_leaves_no_temporary_files() {
        let directory = TempDir::new("nested");
        let file = directory.path().join("deep/nested/recents.json");
        let adapter = FileRecentStore::new(&file);

        let mut store = RecentStore::new();
        store.touch("x");
        adapter.save(&store).expect("nested save");
        assert_eq!(fs::read_to_string(&file).expect("nested file"), store.to_json());
        assert_eq!(ids(&adapter.load()), ["x"]);

        let leftovers: Vec<_> = fs::read_dir(directory.path())
            .expect("read dir")
            .flatten()
            .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
            .collect();
        assert!(leftovers.is_empty(), "atomic save must clean up its temp file");
    }
}
