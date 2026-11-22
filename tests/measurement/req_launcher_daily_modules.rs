//! Measurement pins for the four newest pure launcher modules:
//! `launcher_filesystem`, `launcher_frecency`, `launcher_clipboard` and
//! `launcher_calculator`.
//!
//! Everything here goes through the public `ame_ui::...` API. Each pin first
//! asserts a *fixture property* (a control expression, a precondition on the
//! planted files, a non-matching query, a known tier gap, ...) so a matcher that
//! silently matches nothing — or an evaluator that fails closed on everything —
//! cannot make the subsequent assertions pass vacuously.

use std::sync::atomic::{AtomicU64, Ordering};

use ame_ui::launcher_clipboard as clipboard;
use ame_ui::{
    launcher_calculator::{self, CalcError},
    launcher_clipboard::{
        ClipboardHistory, MockClipboardBackend, PASTE_PROGRAM, REDACTED_PLACEHOLDER,
        SCORE_PINNED, capture_into,
    },
    launcher_filesystem::{self, merge_into, parse_desktop_entry, scan_recent_files, stable_command_id},
    launcher_frecency::{self, FrecencyStore, boost_model},
    launcher_model::{ActionKind, Command, LauncherModel},
};

// ---------------------------------------------------------------------------
// launcher_filesystem
// ---------------------------------------------------------------------------

/// The tolerant `.desktop` parser must pick the unlocalised `[Desktop Entry]`
/// fields, derive the program from `Exec` (skipping `env` wrappers / field
/// codes), ignore other groups, and reject a file with no `Name`.
#[test]
fn fs_parse_desktop_entry_extracts_name_exec_icon() {
    let fixture = "\
[Desktop Entry]
Type=Application
# comment
Name=Firefox Web Browser
Name[ja]=ファイアーフォックス
Exec=env MOZ_DISABLE=1 /usr/bin/firefox --new-window %U
Icon=firefox
Terminal=false

[Desktop Action new]
Name=New Window
Exec=/bin/other
";
    // Fixture property: the lines we expect to be read are actually present,
    // and the secondary group really does carry a *different* name.
    assert!(fixture.contains("Name=Firefox Web Browser"));
    assert!(fixture.lines().any(|line| line.starts_with("Exec=env ")));
    assert!(fixture.contains("[Desktop Action new]"));

    let entry = parse_desktop_entry(fixture).expect("valid desktop entry");
    assert_eq!(entry.name, "Firefox Web Browser", "unlocalised Name wins");
    assert_eq!(entry.icon, "firefox");
    assert_eq!(entry.program, "/usr/bin/firefox", "env wrapper + %U stripped");
    assert_eq!(entry.exec, "env MOZ_DISABLE=1 /usr/bin/firefox --new-window %U");

    // Quoted program paths survive as one keyword; a missing Name fails.
    let quoted = parse_desktop_entry("Name=My App\nExec=\"/opt/My App/bin/app\" %f\n")
        .expect("quoted program");
    assert_eq!(quoted.program, "/opt/My App/bin/app");
    assert!(parse_desktop_entry("[Desktop Entry]\nExec=/bin/no-name\n").is_none());

    // A group-less minimal fixture still parses in the main group.
    assert_eq!(parse_desktop_entry("Name=Bare\nExec=foo\n").unwrap().name, "Bare");
}

/// Ids are deterministic, namespaced and key-sensitive. The fixture check
/// establishes that the two keys really differ before we assert their ids do.
#[test]
fn fs_stable_command_id_is_deterministic_and_key_sensitive() {
    let app_key = "/Applications/Safari.app";
    let other_key = "/Applications/Chrome.app";
    // Fixture property.
    assert!(!app_key.is_empty() && app_key != other_key);

    let a = stable_command_id("app", app_key);
    let b = stable_command_id("app", app_key);
    assert_eq!(a, b, "same (kind, key) must hash identically every call");
    assert!(a.starts_with("app-"));
    assert_eq!(a.len(), "app-".len() + 16, "16 lowercase hex digits");
    assert!(a["app-".len()..].bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert_ne!(a, stable_command_id("app", other_key), "different key → different id");
    assert_ne!(a, stable_command_id("file", app_key), "different namespace → different id");
}

static FS_DIR_ID: AtomicU64 = AtomicU64::new(1);

struct TempDir(std::path::PathBuf);

impl TempDir {
    fn new(name: &str) -> Self {
        let id = FS_DIR_ID.fetch_add(1, Ordering::Relaxed);
        let directory = std::env::temp_dir().join(format!(
            "ame-ui-req-launcher-fs-{}-{id}-{name}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&directory);
        std::fs::create_dir_all(&directory).expect("create temp dir");
        Self(directory)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// Real directory walking: visible files across two levels only, hidden entries
/// skipped, a hard cap honoured, duplicate roots deduped by id, and bogus paths
/// tolerated without panicking.
#[test]
fn fs_scan_recent_files_hidden_cap_and_bogus_paths() {
    let dir = TempDir::new("recent");
    let root = dir.0.clone();
    let visible_a = root.join("a.txt");
    let visible_b = root.join("b.md");
    let hidden = root.join(".secret.txt");
    let sub = root.join("sub");
    let visible_child = sub.join("c.rs");
    let hidden_child = sub.join(".private");
    std::fs::write(&visible_a, "a").expect("a.txt");
    std::fs::write(&visible_b, "b").expect("b.md");
    std::fs::write(&hidden, "s").expect(".secret.txt");
    std::fs::create_dir(&sub).expect("sub dir");
    std::fs::write(&visible_child, "c").expect("c.rs");
    std::fs::write(&hidden_child, "p").expect(".private");

    // Fixture property: every planted file exists as a regular file, including
    // the two hidden ones — so "hidden skipped" is a real filtering result.
    for path in [&visible_a, &visible_b, &hidden, &visible_child, &hidden_child] {
        assert!(path.is_file(), "fixture file missing: {}", path.display());
    }

    let all = scan_recent_files(std::slice::from_ref(&root), 10);
    assert_eq!(all.len(), 3, "three visible regular files across two levels");
    assert!(all.iter().all(|cmd| cmd.action == ActionKind::OpenFile));
    assert!(all.iter().all(|cmd| cmd.category == "Recent Files"));
    assert!(all.iter().all(|cmd| !cmd.title.starts_with('.')));
    let titles: Vec<&str> = all.iter().map(|cmd| cmd.title.as_str()).collect();
    assert!(titles.contains(&"a.txt") && titles.contains(&"b.md") && titles.contains(&"c.rs"));

    let capped = scan_recent_files(std::slice::from_ref(&root), 2);
    assert_eq!(capped.len(), 2, "cap must truncate the three visible files");
    assert!(scan_recent_files(std::slice::from_ref(&root), 0).is_empty());
    assert_eq!(scan_recent_files(&[root.clone(), root.clone()], 10).len(), 3,
        "same root twice must not duplicate ids");

    // Nonexistent paths and a path that is a file (not a dir) are tolerated.
    let bogus = root.join("does-not-exist");
    assert!(!bogus.exists() && visible_a.is_file(), "fixture property");
    assert!(scan_recent_files(&[bogus, visible_a.clone()], 5).is_empty());

    launcher_filesystem::scan_applications(); // real host scan must not panic
}

/// Merging dedupes by id, synthesises deterministic ids for id-less commands,
/// and a second merge only appends genuinely new ids. Fixture property first:
/// the "duplicate" really shares the first command's id.
#[test]
fn fs_merge_into_dedupes_by_id_and_fills_missing_ids() {
    let first = Command::new("fixed", "First").category("Tools");
    let duplicate = Command::new("fixed", "Duplicate").category("Tools");
    let unnamed = Command::new("", "Untitled").category("Tools");
    let unnamed_twin = Command::new("", "Untitled").category("Tools");
    assert_eq!(first.id, duplicate.id, "fixture: explicit duplicate id");
    assert_eq!(unnamed.id, unnamed_twin.id, "fixture: both id-less");

    let mut model = LauncherModel::new(Vec::new());
    merge_into(&mut model, vec![first, duplicate, unnamed, unnamed_twin]);
    assert_eq!(model.len(), 2, "duplicate id and duplicate empty id both collapse");
    let ids: Vec<String> = model.commands().map(|cmd| cmd.id.clone()).collect();
    assert_eq!(ids[0], "fixed");
    assert!(ids[1].starts_with("cmd-"), "id-less command gets a synthesised id");
    assert_eq!(ids[1], stable_command_id("cmd", "Tools\u{0}Untitled"));

    merge_into(&mut model, vec![Command::new("fixed", "Again"), Command::new("new", "New")]);
    assert_eq!(model.len(), 3, "only the fresh id is appended");
    assert_eq!(model.commands().last().unwrap().title, "New");
}

// ---------------------------------------------------------------------------
// launcher_frecency
// ---------------------------------------------------------------------------

const FRECENCY_DAY: i64 = 24 * 60 * 60 * 1000;
const FRECENCY_NOW: i64 = 1_700_000_000_000;

/// A freshly used entry outranks a stale one even at identical use counts.
/// Fixture property: both entries have the same `uses`, so age is the only
/// differing input.
#[test]
fn frecency_fresh_beats_stale() {
    let mut store = FrecencyStore::default();
    store.record("fresh", FRECENCY_NOW - FRECENCY_DAY);
    store.record("stale", FRECENCY_NOW - 14 * FRECENCY_DAY);
    assert_eq!(store.get("fresh").unwrap().uses, 1);
    assert_eq!(store.get("stale").unwrap().uses, 1, "fixture: equal use counts");
    assert_eq!(
        store.get("fresh").unwrap().last_used_ms,
        FRECENCY_NOW - FRECENCY_DAY
    );
    assert!(store.score("fresh", FRECENCY_NOW) > store.score("stale", FRECENCY_NOW));
    assert_eq!(store.ranking().first().unwrap().0, "fresh");

    // One half-life roughly halves the score (log-frequency term held equal).
    let mut at_half_life = FrecencyStore::default();
    let mut right_now = FrecencyStore::default();
    at_half_life.record("hl", FRECENCY_NOW - launcher_frecency::DEFAULT_HALF_LIFE_MS);
    right_now.record("hl", FRECENCY_NOW);
    let decayed = at_half_life.score("hl", FRECENCY_NOW);
    let fresh = right_now.score("hl", FRECENCY_NOW);
    assert!(decayed > 0 && fresh > decayed, "half-life must reduce but not zero the score");
    assert!((decayed * 2 - fresh).abs() <= 2, "{decayed} should be ~half of {fresh}");
}

/// At equal timestamps, the higher use count wins (log frequency breaks ties).
/// Fixture property: identical `last_used_ms` for both entries.
#[test]
fn frecency_frequency_breaks_ties() {
    let mut store = FrecencyStore::default();
    store.record("rare", FRECENCY_NOW);
    for _ in 0..10 {
        store.record("often", FRECENCY_NOW);
    }
    assert_eq!(store.get("rare").unwrap().uses, 1);
    assert_eq!(store.get("often").unwrap().uses, 10);
    assert_eq!(
        store.get("rare").unwrap().last_used_ms,
        store.get("often").unwrap().last_used_ms,
        "fixture: equal timestamps"
    );
    assert!(store.score("often", FRECENCY_NOW) > store.score("rare", FRECENCY_NOW));
    assert_eq!(store.ranking_at(FRECENCY_NOW).first().unwrap().0, "often");

    // Cached score is refreshed by record() and matches the live score.
    assert_eq!(store.get("often").unwrap().boosted_score, store.score("often", FRECENCY_NOW));
}

/// JSON is deterministic and losslessly round-trips every field, corrupt roots
/// error / fall back to empty, and invalid or duplicate entries are tolerated.
#[test]
fn frecency_json_roundtrip_and_corrupt_fallback() {
    let mut store = FrecencyStore::default();
    store.record("a\"quote", FRECENCY_NOW);
    store.record("line\nbreak", FRECENCY_NOW - FRECENCY_DAY);
    let json = store.to_json();
    // Fixture property: the serialised bytes really contain both ids and the
    // header, so a "roundtrip" of an empty document cannot look successful.
    assert!(json.starts_with("{\"version\":"));
    assert!(json.contains("a\\\"quote") && json.contains("line\\nbreak"));
    assert_eq!(json, store.to_json(), "serialisation is deterministic");

    let restored = FrecencyStore::from_json(&json).expect("valid JSON");
    assert_eq!(restored.len(), 2);
    for entry in store.entries() {
        assert_eq!(restored.get(&entry.id), Some(entry), "field lost in roundtrip: {}", entry.id);
    }
    assert_eq!(restored.half_life_ms(), store.half_life_ms());
    assert_eq!(FrecencyStore::from_json(&restored.to_json()).unwrap().to_json(), json);

    assert!(FrecencyStore::from_json("{not json").is_err());
    assert!(FrecencyStore::from_json("[]").is_err(), "root must be an object");
    assert!(FrecencyStore::from_json_or_empty("{not json").is_empty());

    let mixed = r#"{"version":1,"half_life_ms":604800000,"entries":[
        {"id":"ok","uses":3,"last_used_ms":100,"boosted_score":10},
        {"id":"bad","uses":0,"last_used_ms":100,"boosted_score":1},
        {"id":"missing"},
        {"id":"ok","uses":99,"last_used_ms":200,"boosted_score":99}]}"#;
    let tolerant = FrecencyStore::from_json(mixed).expect("tolerant reader");
    assert_eq!(tolerant.len(), 1);
    assert_eq!(tolerant.get("ok").unwrap().uses, 3, "first duplicate occurrence wins");
}

/// The policy hook reorders a real `LauncherModel`: highest frecency first in
/// both scored search and the empty-query recents. Fixture property: the model
/// starts in registration order and the control search proves it is searchable.
#[test]
fn frecency_boost_model_reorders_launcher_model() {
    let mut model = LauncherModel::new(vec![
        Command::new("a", "alpha"),
        Command::new("b", "alpine"),
        Command::new("c", "altar"),
    ]);
    let initial: Vec<String> = model.search("al").into_iter().map(|r| r.id().into()).collect();
    assert_eq!(initial, ["a", "b", "c"], "fixture: registration order before boost");

    let mut store = FrecencyStore::default();
    store.record("c", FRECENCY_NOW);
    store.record("c", FRECENCY_NOW + 1);
    store.record("b", FRECENCY_NOW + 2);
    assert!(store.score("c", FRECENCY_NOW + 3) > 0, "fixture: stored entries have live score");

    boost_model(&store, &mut model, FRECENCY_NOW + 3);
    let after: Vec<String> = model.search("al").into_iter().map(|r| r.id().into()).collect();
    assert_eq!(after, ["c", "b", "a"], "frecency must reorder equal-prefix peers");
    assert_eq!(model.recent_ids(), &["c", "b"]);
    let empty: Vec<String> = model.search("").into_iter().map(|r| r.id().into()).collect();
    assert_eq!(empty, ["c", "b"]);
}

// ---------------------------------------------------------------------------
// launcher_clipboard
// ---------------------------------------------------------------------------

fn clip_texts(history: &ClipboardHistory) -> Vec<&str> {
    history.recents().iter().map(|entry| entry.text.as_str()).collect()
}

/// Repasting identical text promotes it (same id, refreshed timestamp, no
/// duplicate) while cap eviction drops the oldest *unpinned* entry only.
#[test]
fn clip_push_dedupe_promote_and_cap_keeps_pins() {
    let mut history = ClipboardHistory::with_cap(3);
    for index in 0..5 {
        history.push(&format!("v{index}"), index as u64);
    }
    // Fixture property: the cap has genuinely been exceeded and the visible
    // window is the three newest items.
    assert_eq!(history.len(), 3);
    assert_eq!(clip_texts(&history), ["v4", "v3", "v2"]);

    let first_v4 = history
        .recents()
        .iter()
        .find(|entry| entry.text == "v4")
        .unwrap()
        .id;
    assert_eq!(history.push("v4", 100), first_v4, "repaste returns the same id");
    assert_eq!(clip_texts(&history), ["v4", "v3", "v2"], "promoted, never duplicated");
    assert_eq!(history.get(first_v4).unwrap().copied_at_ms, 100, "timestamp refreshed");

    let pinned = history
        .recents()
        .iter()
        .find(|entry| entry.text == "v3")
        .unwrap()
        .id;
    assert!(history.pin(pinned));
    // Fixture property: pinning promotes to the front of recents.
    assert_eq!(history.recents().first().unwrap().id, pinned);
    history.push("v5", 101);
    assert_eq!(history.recents().first().unwrap().text, "v5", "newest takes the front");
    assert_eq!(history.len(), 3);
    assert!(history.get(pinned).is_some(), "pinned entry survives eviction");
    assert!(!clip_texts(&history).contains(&"v2"), "oldest unpinned was evicted");
    assert_eq!(clip_texts(&history), ["v5", "v3", "v4"]);
}

/// Credentials are never retained verbatim: `is_redacted` discriminates, push
/// stores empty text + the safe preview, distinct secrets stay distinct, and
/// serialisation omits the `text` key entirely.
#[test]
fn clip_redaction_never_retains_secret_text() {
    let secret_a = format!("token={}", "AbCxyz0123456789".repeat(4));
    let secret_b = format!("password={}", "ZyX9876543210abc".repeat(4));
    // Fixture property: both secrets trip the detector, a plain note does not.
    assert!(clipboard::is_redacted(&secret_a));
    assert!(clipboard::is_redacted(&secret_b));
    assert!(!clipboard::is_redacted("a short note"));
    assert_ne!(secret_a, secret_b, "fixture: two distinct secrets");

    let mut history = ClipboardHistory::new();
    let a = history.push(&secret_a, 7);
    let b = history.push(&secret_b, 8);
    assert_ne!(a, b, "redacted entries are never de-duplicated");
    assert_eq!(history.len(), 2);
    let entry = history.get(a).unwrap();
    assert!(entry.text.is_empty() && entry.is_redacted());
    assert_eq!(entry.preview, REDACTED_PLACEHOLDER);
    assert_eq!(entry.display_text(), REDACTED_PLACEHOLDER);

    let json = history.to_json();
    assert!(!json.contains("\"text\""), "redacted JSON omits the text key");
    assert!(json.contains(REDACTED_PLACEHOLDER));
    assert!(ClipboardHistory::from_json(&json).unwrap().recents()[0].is_redacted());

    // The backend seam reports redaction at capture time too.
    let backend = MockClipboardBackend::with_current("my private key goes here");
    let mut captured = ClipboardHistory::new();
    match capture_into(&mut captured, &backend, 9) {
        clipboard::CaptureResult::Stored { redacted, .. } => assert!(redacted),
        other => panic!("expected a redacted snapshot, got {other:?}"),
    }
}

/// Search orders pinned above exact above prefix above substring, with recency
/// breaking ties inside a tier; a non-matching query proves the matcher is live.
#[test]
fn clip_search_ranks_pins_then_match_tiers() {
    let mut history = ClipboardHistory::new();
    history.push("the alpha suffix", 1); // substring
    history.push("alpha prefix", 2);     // prefix
    history.push("alpha", 3);            // exact
    let pin = history.push("alpha pinned", 4); // prefix + pinned
    history.pin(pin);
    // Fixture property: four distinct entries, and a query with no hits yields
    // nothing (so a matcher returning "everything" or "nothing" would fail).
    assert_eq!(history.len(), 4);
    assert!(history.search("zzz-not-present").is_empty());

    let results = history.search("alpha");
    let ids: Vec<u64> = results.iter().map(|ranked| ranked.id()).collect();
    let exact_id = history.recents()[1].id;
    let prefix_id = history.recents()[2].id;
    let substring_id = history.recents()[3].id;
    assert_eq!(ids, [pin, exact_id, prefix_id, substring_id]);
    for pair in results.windows(2) {
        assert!(pair[0].score > pair[1].score, "scores must be strictly descending");
    }
    assert!(results[0].score >= SCORE_PINNED, "pin dominates the score");

    let empty: Vec<u64> = history.search("").into_iter().map(|ranked| ranked.id()).collect();
    assert_eq!(empty.first(), Some(&pin), "empty query is pinned-first");
}

/// JSON round-trips every field deterministically, and `as_commands` maps
/// pinned entries before recents with the paste placeholder attached.
#[test]
fn clip_json_roundtrip_and_as_commands_ordering() {
    let mut history = ClipboardHistory::new();
    history.push("first", 1);
    let pinned = history.push("pinned", 2);
    history.pin(pinned);
    history.push("third", 3);

    let json = history.to_json();
    // Fixture property: the document is deterministic and carries visible text.
    assert_eq!(json, history.to_json());
    assert!(json.contains("\"text\":\"first\"") && json.contains("\"text\":\"third\""));
    let restored = ClipboardHistory::from_json(&json).expect("roundtrip");
    assert_eq!(restored, history);
    assert_eq!(restored.recents()[1].copied_at_ms, 2);
    assert!(restored.get(pinned).unwrap().pinned);

    let commands = history.as_commands(2);
    assert_eq!(commands.len(), 2);
    assert_eq!(commands[0].id, format!("clipboard-{pinned}"), "pinned comes first");
    assert_eq!(commands[0].action, ActionKind::Custom);
    assert_eq!(commands[0].category, "Clipboard");
    assert_eq!(commands[0].title, history.get(pinned).unwrap().preview);
    assert!(commands[0].subtitle.contains(PASTE_PROGRAM));
    assert!(commands[0].keywords.iter().any(|word| word == PASTE_PROGRAM));
    assert!(commands[0].weight > commands[1].weight);
    assert!(history.as_commands(0).is_empty());
}

// ---------------------------------------------------------------------------
// launcher_calculator
// ---------------------------------------------------------------------------

fn calc_close(actual: f64, expected: f64) {
    assert!((actual - expected).abs() < 1e-9, "expected {expected}, got {actual}");
}

/// Operator precedence, associativity and unary/exponent binding are pinned,
/// and division/modulo by zero returns the typed error — not a panic or NaN.
#[test]
fn calc_precedence_and_division_by_zero() {
    // Fixture property: the evaluator works on a benign expression, so a
    // broken evaluator that always errors cannot pass the error assertions.
    calc_close(launcher_calculator::eval("2 + 3").unwrap().value, 5.0);
    calc_close(launcher_calculator::eval("2 + 3 * 4").unwrap().value, 14.0);
    calc_close(launcher_calculator::eval("(2 + 3) * 4").unwrap().value, 20.0);
    calc_close(launcher_calculator::eval("2 ^ 3 ^ 2").unwrap().value, 512.0);
    calc_close(launcher_calculator::eval("8 / 4 / 2").unwrap().value, 1.0);
    calc_close(launcher_calculator::eval("-2 ^ 2").unwrap().value, -4.0);
    calc_close(launcher_calculator::eval("7 % 4").unwrap().value, 3.0);

    assert_eq!(launcher_calculator::eval("1 / 0"), Err(CalcError::DivisionByZero));
    assert_eq!(launcher_calculator::eval("5 % 0"), Err(CalcError::DivisionByZero));
    assert_eq!(launcher_calculator::eval("1 / (2 - 2)"), Err(CalcError::DivisionByZero));
    assert_eq!(launcher_calculator::eval("0 ^ -1"), Err(CalcError::DivisionByZero));
    assert_eq!(launcher_calculator::eval("").unwrap_err(), CalcError::EmptyExpression);
}

/// Every unit family round-trips through its base, temperature uses the affine
/// offset, and decimal vs binary data sizes stay distinct.
#[test]
fn calc_unit_families_and_temperature_offset() {
    // Fixture property: a canonical conversion works before checking the rest.
    let control = launcher_calculator::convert("100 cm to m").expect("control conversion");
    assert_eq!((control.from.as_str(), control.to.as_str()), ("cm", "m"));
    calc_close(control.value, 1.0);

    // Length.
    calc_close(launcher_calculator::convert("1 km to m").unwrap().value, 1000.0);
    calc_close(launcher_calculator::convert("1 in to cm").unwrap().value, 2.54);
    calc_close(launcher_calculator::convert("3 ft to in").unwrap().value, 36.0);
    // Mass.
    calc_close(launcher_calculator::convert("1 kg to g").unwrap().value, 1000.0);
    calc_close(launcher_calculator::convert("16 oz to lb").unwrap().value, 1.0);
    // Data (decimal KB vs binary KiB).
    calc_close(launcher_calculator::convert("1 KB to B").unwrap().value, 1_000.0);
    calc_close(launcher_calculator::convert("1 KiB to B").unwrap().value, 1_024.0);
    calc_close(launcher_calculator::convert("1 MiB to KiB").unwrap().value, 1_024.0);
    // Temperature offset.
    calc_close(launcher_calculator::convert("100 °C to °F").unwrap().value, 212.0);
    calc_close(launcher_calculator::convert("32 F to C").unwrap().value, 0.0);
    calc_close(launcher_calculator::convert("0 C to K").unwrap().value, 273.15);
    calc_close(launcher_calculator::convert("98.6 F to C").unwrap().value, 37.0);
    assert_ne!(
        launcher_calculator::convert("100 C to F").unwrap().value,
        launcher_calculator::convert("100 C to K").unwrap().value
    );

    // Cross-family and malformed requests fail closed.
    assert!(launcher_calculator::convert("1 m to kg").is_none());
    assert!(launcher_calculator::convert("1 furlong to m").is_none());
}

/// Over-deep and over-long inputs are rejected while moderate ones still work.
#[test]
fn calc_deep_and_long_rejection() {
    // Fixture property: moderate nesting and length evaluate correctly.
    calc_close(launcher_calculator::eval("((((1))))").unwrap().value, 1.0);
    let moderate = format!("{}1", "1+".repeat(49));
    calc_close(launcher_calculator::eval(&moderate).unwrap().value, 50.0);

    let deep = format!("{}1{}", "(".repeat(100), ")".repeat(100));
    assert!(matches!(
        launcher_calculator::eval(&deep),
        Err(CalcError::NestingTooDeep { .. })
    ));
    let long = "1+".repeat(1_000);
    assert!(matches!(
        launcher_calculator::eval(&long),
        Err(CalcError::ExpressionTooLong { .. })
    ));
    assert!(matches!(
        launcher_calculator::eval("NaN + 1"),
        Err(CalcError::InvalidToken { .. })
    ));
}

/// `quick_answer` returns a display answer for math-like queries and nothing
/// for ordinary text. Fixture property: the conversion path it delegates to
/// works before we assert on the returned string.
#[test]
fn calc_quick_answer_math_vs_plain_text() {
    assert!(launcher_calculator::convert("100 cm to m").is_some(), "fixture: conversion works");
    assert_eq!(launcher_calculator::quick_answer("2+2").as_deref(), Some("4"));
    assert_eq!(launcher_calculator::quick_answer("100 cm to m").as_deref(), Some("1 m"));
    assert_eq!(launcher_calculator::quick_answer("2 + 2"), Some("4".to_owned()));
    assert_eq!(launcher_calculator::quick_answer("what is the weather"), None);
    assert_eq!(launcher_calculator::quick_answer("hello world to there"), None);
    assert_eq!(launcher_calculator::quick_answer("2 + 2 apples"), None);
    assert_eq!(launcher_calculator::quick_answer(""), None);
}
