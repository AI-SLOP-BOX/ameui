//! Measurement pins for the persistent recent-command history (`launcher_recents`).
//!
//! Every assertion uses the PUBLIC `ame_ui::launcher_recents` API and combines
//! properties the inline unit tests keep separate:
//! * promotion, deduplication and cap eviction interact in one touch sequence;
//! * JSON serialisation is deterministic, round-trips unicode, accepts the
//!   object form and re-applies a host cap on load;
//! * a `FileRecentStore` degrades to an empty store (with the right provenance
//!   and cap) on missing/corrupt/non-UTF8/wrong-shape files without rewriting
//!   them, then correctly round-trips a real save;
//! * duplicate ids in a restored array collapse to the newest occurrence and
//!   cannot smuggle an oversized history past the cap.

use std::sync::atomic::{AtomicU64, Ordering};

use ame_ui::launcher_recents::{
    FileRecentStore, LoadSource, RecentStore, DEFAULT_CAP,
};

static DIR_ID: AtomicU64 = AtomicU64::new(1);

struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let id = DIR_ID.fetch_add(1, Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "ame-ui-req-recents-{}-{id}-{name}",
            std::process::id()
        ));
        let _ = std::fs::create_dir_all(&directory);
        Self(directory)
    }

    fn file(&self) -> std::path::PathBuf {
        self.0.join("recents.json")
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn ids(store: &RecentStore) -> Vec<&str> {
    store.ids().iter().map(String::as_str).collect()
}

/// Promotion returns `true`, new ids `false`; the list never duplicates and a
/// cap of three evicts the least-recently-used tail even when it is an older
/// survivor that was just re-promoted.
#[test]
fn promotion_order_dedupe_and_cap_eviction_interact() {
    let mut store = RecentStore::with_cap(3);
    assert_eq!(store.cap(), 3);
    assert!(!store.touch("a"));
    assert!(!store.touch("b"));
    assert!(!store.touch("c"));
    assert_eq!(ids(&store), ["c", "b", "a"]);

    // Re-touching "a" promotes (returns true) without growing or duplicating.
    assert!(store.touch("a"));
    assert_eq!(ids(&store), ["a", "c", "b"]);
    assert_eq!(store.ids().iter().filter(|id| *id == "a").count(), 1);

    // A new id evicts the current tail; a promoted survivor does not get evicted.
    assert!(!store.touch("d"));
    assert_eq!(ids(&store), ["d", "a", "c"]);
    assert!(!store.contains("b"));
    assert!(store.contains("c"));
    assert!(store.touch("c"));
    assert_eq!(ids(&store), ["c", "d", "a"]);
    assert_eq!(store.len(), 3);

    // A zero cap disables history entirely.
    let mut disabled = RecentStore::with_cap(0);
    disabled.touch("x");
    assert!(disabled.is_empty());
    assert_eq!(disabled.to_json(), "[]");
}

/// Serialisation is deterministic and byte-identical for equal histories,
/// round-trips non-ASCII ids, accepts the `{"ids":[...]}` form, and applies a
/// host cap on restore (a custom cap is load-time policy, not persisted data).
#[test]
fn json_roundtrip_is_deterministic_and_cap_aware() {
    let mut store = RecentStore::new();
    store.touch("alpha");
    store.touch("日本語");
    store.touch("🚀 launch");

    let json = store.to_json();
    assert_eq!(json, store.to_json());
    assert_eq!(json, r#"["🚀 launch","日本語","alpha"]"#);

    let restored = RecentStore::from_json(&json).expect("roundtrip");
    assert_eq!(restored, store);
    assert_eq!(ids(&restored), ["🚀 launch", "日本語", "alpha"]);
    assert_eq!(restored.to_json(), json);

    let object = RecentStore::from_json(r#"{"ids":["日本語","alpha"]}"#).expect("object form");
    assert_eq!(ids(&object), ["日本語", "alpha"]);

    // A different touch order yields a different but still stable order.
    let mut reordered = RecentStore::new();
    for id in ["日本語", "alpha", "🚀 launch"] {
        reordered.touch(id);
    }
    assert_eq!(reordered.to_json(), r#"["🚀 launch","alpha","日本語"]"#);
    assert_eq!(reordered.to_json(), reordered.to_json());

    // Cap is applied on load, both larger and smaller than the stored length.
    let wider = RecentStore::from_json_with_cap(&json, 10).expect("wider cap");
    assert_eq!(wider.cap(), 10);
    assert_eq!(ids(&wider), ids(&store));
    let narrower = RecentStore::from_json_with_cap(&json, 2).expect("narrower cap");
    assert_eq!(narrower.cap(), 2);
    assert_eq!(ids(&narrower), ["🚀 launch", "日本語"]);
}

/// Corrupt or missing files never fail a load: the adapter reports the exact
/// `LoadSource`, returns an empty store with its own cap, and leaves the bytes
/// untouched. A real save then round-trips through the atomic path.
#[test]
fn file_load_falls_back_on_corruption_and_roundtrips_a_save() {
    let directory = TempDir::new("fallback-and-save");
    let file = directory.file();
    let adapter = FileRecentStore::with_cap(&file, 4);

    let (empty, source) = adapter.load_detailed();
    assert!(empty.is_empty());
    assert_eq!(source, LoadSource::Missing);
    assert_eq!(empty.cap(), 4);

    for bad in ["not json at all", r#"["a", 3]"#, "{}", "null"] {
        std::fs::write(&file, bad).expect("plant corrupt bytes");
        let (empty, source) = adapter.load_detailed();
        assert!(empty.is_empty(), "{bad}");
        assert_eq!(source, LoadSource::Corrupt, "{bad}");
        assert_eq!(std::fs::read_to_string(&file).expect("still there"), bad);
    }
    std::fs::write(&file, [0xff, 0xfe, 0x00]).expect("plant non-UTF8 bytes");
    let (empty, source) = adapter.load_detailed();
    assert!(empty.is_empty());
    assert_eq!(source, LoadSource::Corrupt);
    assert_eq!(adapter.load().cap(), 4);

    // A valid save is loaded byte-for-byte with the adapter's cap reapplied.
    let mut store = RecentStore::with_cap(4);
    for id in ["一", "二", "三", "四", "五"] {
        store.touch(id);
    }
    assert_eq!(ids(&store), ["五", "四", "三", "二"]);
    adapter.save(&store).expect("atomic save");
    assert_eq!(std::fs::read_to_string(&file).expect("saved JSON"), store.to_json());
    let (loaded, source) = adapter.load_detailed();
    assert_eq!(source, LoadSource::Loaded);
    assert_eq!(loaded, store);
    assert_eq!(ids(&loaded), ["五", "四", "三", "二"]);
    assert_eq!(loaded.cap(), 4);

    // No temp files from the atomic write are left behind.
    let leftovers: Vec<_> = std::fs::read_dir(&directory.0)
        .expect("read dir")
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(".tmp"))
        .collect();
    assert!(leftovers.is_empty());
}

/// Restoring collapses duplicates to the newest occurrence and cannot smuggle
/// an oversized or duplicated history past the cap. `DEFAULT_CAP` is 20 and is
/// what plain `from_json` / a default adapter use.
#[test]
fn restored_duplicates_collapse_to_newest_and_respect_cap() {
    let folded = RecentStore::from_json(r#"["a","b","a","c","b"]"#).expect("array");
    // Parsed back-to-front via `touch`, so the list is a duplicate-free order.
    assert_eq!(ids(&folded), ["a", "b", "c"]);
    assert_eq!(folded.len(), folded.ids().iter().collect::<std::collections::HashSet<_>>().len());

    // Duplicates and eviction both apply: "b" appears twice but is kept once,
    // and the cap of two drops the least-recently-used survivor.
    let capped = RecentStore::from_json_with_cap(r#"["x","b","a","b"]"#, 2).expect("cap 2");
    assert_eq!(ids(&capped), ["x", "b"]);
    assert_eq!(capped.len(), 2);

    // Defaults: from_json uses DEFAULT_CAP, as does FileRecentStore::new.
    assert_eq!(RecentStore::new().cap(), DEFAULT_CAP);
    let dir = TempDir::new("default-cap");
    assert_eq!(FileRecentStore::new(dir.file()).cap(), DEFAULT_CAP);

    // Wrong shapes are rejected at parse time (not silently treated as empty).
    for bad in ["", "{", r#""a""#, r#"{"ids":"a"}"#, r#"["a",3]"#] {
        assert!(RecentStore::from_json(bad).is_err(), "expected `{bad}` to be rejected");
    }
}
