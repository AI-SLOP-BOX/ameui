//! MEASUREMENT pins for the three newest launcher modules:
//! `launcher_app_icons`, `launcher_clipboard_host` and `launcher_pill_anim`.
//!
//! Everything goes through the public `ame_ui::...` API. Every pin first asserts
//! a fixture/control property (distinct inputs, a planted 2x2 pixel buffer, a
//! live capture path, a nonzero starting offset, ...) so an implementation that
//! fails closed, snaps, or silently matches nothing cannot pass vacuously.

use ame_ui::{
    asset::{AssetKey, AssetStore},
    launcher_app_icons::{fill_asset_store, icon_key, normalize_rgba},
    launcher_clipboard::{CaptureResult, ClipboardBackend, ClipboardHistory, is_redacted},
    launcher_clipboard_host::{OsClipboardBackend, capture_from},
    launcher_pill_anim::{FramePill, PillAnimator, REST_ALPHA, paint_offset_with_clock},
    interaction_feedback::PillClock,
};

// ---------------------------------------------------------------------------
// launcher_app_icons
// ---------------------------------------------------------------------------

/// Ids must be deterministic, namespaced and path-sensitive. Fixture property:
/// the two paths really are different strings before we assert different ids.
#[test]
fn icons_icon_key_stable_and_distinct() {
    let safari = "/Applications/Safari.app";
    let firefox = "/Applications/Firefox.app";
    assert!(!safari.is_empty() && safari != firefox, "fixture: distinct paths");

    let a = icon_key(safari);
    let b = icon_key(safari);
    assert_eq!(a, b, "same path must hash identically across calls");
    assert!(a.starts_with("appicon-"), "icon ids live in their own namespace");
    assert_eq!(a.len(), "appicon-".len() + 16, "16 hex digits of hash");
    assert!(a["appicon-".len()..].bytes().all(|byte| byte.is_ascii_hexdigit()));
    assert_ne!(a, icon_key(firefox), "different paths must yield different ids");
    assert_ne!(icon_key("Name=Firefox"), icon_key(" Firefox.desktop"));
    assert!(!icon_key("").is_empty(), "even an empty path has a valid id");
}

/// A 2x2 RGBA fixture with deliberately varied alpha must be copied exactly
/// byte-for-byte; padding/truncation stays bounded at w*h*4. Fixture property:
/// the four planted alpha bytes are genuinely distinct.
#[test]
fn icons_normalize_rgba_length_and_alpha_preserved() {
    let fixture: [u8; 16] = [
        10, 20, 30, 0,    //
        40, 50, 60, 64,   //
        70, 80, 90, 200,  //
        100, 110, 120, 255, //
    ];
    let alphas = [fixture[3], fixture[7], fixture[11], fixture[15]];
    assert_eq!(alphas, [0, 64, 200, 255], "fixture: four distinct alpha values");

    let exact = normalize_rgba(&fixture, 2, 2);
    assert_eq!(exact.len(), 2 * 2 * 4, "buffer is exactly w*h*4 bytes");
    assert_eq!(exact, fixture, "every channel, including alpha, is preserved");
    assert_eq!(exact[3], 0);
    assert_eq!(exact[7], 64);
    assert_eq!(exact[11], 200);
    assert_eq!(exact[15], 255, "opaque alpha 255 survives unchanged");

    let short = normalize_rgba(&fixture[..4], 2, 2);
    assert_eq!(short.len(), 16, "short input is still w*h*4");
    assert_eq!(&short[..4], &fixture[..4], "planted first pixel kept");
    assert_eq!(short[7], 0, "padding is transparent black");
    assert_eq!(short[15], 0);

    let mut long = fixture.to_vec();
    long.extend_from_slice(&[9, 9, 9, 9]);
    assert_eq!(normalize_rgba(&long, 2, 2), fixture, "extra bytes truncated");
}

/// Hostile / corrupt dimensions must fail closed to an empty buffer instead of
/// a giant allocation or a panic, while an at-cap width still normalises.
/// Fixture property: a benign 1x1 input is known to normalise first.
#[test]
fn icons_normalize_rgba_caps_hostile_dimensions() {
    let pixel = [1, 2, 3, 4];
    let control = normalize_rgba(&pixel, 1, 1);
    assert_eq!(control, pixel, "fixture: normaliser works on a small input");

    assert!(normalize_rgba(&pixel, 0, 2).is_empty());
    assert!(normalize_rgba(&pixel, 2, 0).is_empty());
    assert!(normalize_rgba(&pixel, u32::MAX, u32::MAX).is_empty());
    assert!(normalize_rgba(&pixel, u32::MAX, 1).is_empty());
    assert!(normalize_rgba(&pixel, 1025, 1).is_empty(), "width above 1024 is capped");
    assert!(normalize_rgba(&pixel, 1, 1025).is_empty(), "height above 1024 is capped");

    let at_cap = normalize_rgba(&pixel, 1024, 1);
    assert_eq!(at_cap.len(), 1024 * 4, "at-cap width is bounded to 4 KiB");
    assert_eq!(&at_cap[..4], &pixel, "at-cap path still copies real data");
}

/// An empty path list inserts nothing and leaves the store untouched.
/// Fixture property: the key we later probe is genuinely absent at the start.
#[test]
fn icons_fill_asset_store_empty_paths_returns_zero() {
    let mut store = AssetStore::default();
    let key = AssetKey::new(icon_key("/Applications/Safari.app"), 1).unwrap();
    assert!(store.get(&key).is_none(), "fixture: store starts empty");

    let paths: Vec<String> = Vec::new();
    assert!(paths.is_empty(), "fixture: nothing to load");
    assert_eq!(fill_asset_store(&paths, &mut store, 64), 0);
    assert!(store.get(&key).is_none(), "no phantom entry after a no-op fill");

    // Unloadable real-looking paths also fail softly without inserting.
    let missing = vec!["/definitely/not/an/app.app".to_owned(), String::new()];
    assert_eq!(missing.len(), 2, "fixture: two bogus paths");
    assert_eq!(fill_asset_store(&missing, &mut store, 64), 0);
    let missing_key = AssetKey::new(icon_key(&missing[0]), 1).unwrap();
    assert!(store.get(&missing_key).is_none());
}

// ---------------------------------------------------------------------------
// launcher_clipboard_host
// ---------------------------------------------------------------------------

/// A local `ClipboardBackend` test double, deliberately independent of the
/// model's own mock, so the capture seam is exercised from the outside.
#[derive(Debug, Default)]
struct LocalMockClipboard {
    current: std::cell::RefCell<Option<String>>,
    writes: std::cell::RefCell<Vec<String>>,
}

impl LocalMockClipboard {
    fn with_current(text: Option<&str>) -> Self {
        Self {
            current: std::cell::RefCell::new(text.map(str::to_owned)),
            ..Self::default()
        }
    }
}

impl ClipboardBackend for LocalMockClipboard {
    fn current(&self) -> Option<String> {
        self.current.borrow().clone()
    }
    fn set(&self, text: &str) -> Result<(), String> {
        self.writes.borrow_mut().push(text.to_owned());
        *self.current.borrow_mut() = Some(text.to_owned());
        Ok(())
    }
}

/// `capture_from` stores plain text verbatim but scrubs credentials, reporting
/// the redaction via `CaptureResult`. Fixture property: the planted strings are
/// classified correctly by `is_redacted` *before* capture runs.
#[test]
fn clip_capture_from_stores_text_and_scrubs_secrets() {
    let plain_text = "a short note";
    let secret_text = "password=hunter2";
    assert!(!is_redacted(plain_text), "fixture: plain note is not a credential");
    assert!(is_redacted(secret_text), "fixture: 'password=' is detected");

    let plain = LocalMockClipboard::with_current(Some(plain_text));
    assert_eq!(plain.current().as_deref(), Some(plain_text), "fixture: backend serves text");
    let mut history = ClipboardHistory::new();
    assert_eq!(
        capture_from(&plain, &mut history, 42),
        CaptureResult::Stored { id: 1, redacted: false }
    );
    assert_eq!(history.recents()[0].text, plain_text, "text stored verbatim");
    assert_eq!(history.recents()[0].copied_at_ms, 42);
    assert!(!history.recents()[0].is_redacted());

    let secret = LocalMockClipboard::with_current(Some(secret_text));
    assert_eq!(secret.current().as_deref(), Some(secret_text), "fixture: secret served");
    assert_eq!(
        capture_from(&secret, &mut history, 43),
        CaptureResult::Stored { id: 2, redacted: true }
    );
    let freshest = &history.recents()[0];
    assert!(freshest.is_redacted(), "credential entry marked redacted");
    assert!(freshest.text.is_empty(), "secret bytes never retained");
    assert_eq!(freshest.copied_at_ms, 43);
}

/// Constructing the OS backend is fallible but must never panic, even on a
/// headless host. Fixture property: the pure capture path is demonstrably live
/// first, so this test cannot pass simply because nothing ran.
#[test]
fn clip_os_backend_new_does_not_panic() {
    let control = LocalMockClipboard::with_current(Some("control note"));
    let mut history = ClipboardHistory::new();
    assert_eq!(
        capture_from(&control, &mut history, 1),
        CaptureResult::Stored { id: 1, redacted: false },
        "fixture: capture seam is live"
    );

    // Ok (a clipboard service exists) and Err (headless/unsupported) are both
    // acceptable outcomes; reaching the match at all proves there was no panic.
    match OsClipboardBackend::new() {
        Ok(_backend) => {}
        Err(message) => assert!(!message.is_empty(), "an Err still carries a reason"),
    }
}

/// An empty or absent clipboard snapshot leaves history completely unchanged.
/// Fixture property: both backend states and the fresh history are verified.
#[test]
fn clip_capture_from_empty_backend_leaves_history_empty() {
    let empty = LocalMockClipboard::with_current(None);
    assert_eq!(empty.current(), None, "fixture: no clipboard content");
    let mut history = ClipboardHistory::new();
    assert!(history.is_empty(), "fixture: history starts empty");
    assert_eq!(capture_from(&empty, &mut history, 10), CaptureResult::Empty);
    assert!(history.is_empty());

    let blank = LocalMockClipboard::with_current(Some(""));
    assert_eq!(blank.current().as_deref(), Some(""), "fixture: explicit empty string");
    assert_eq!(capture_from(&blank, &mut history, 11), CaptureResult::Empty);
    assert!(history.is_empty(), "empty string is not a snapshot");
}

/// Repasting the same text promotes the existing entry instead of duplicating.
/// Fixture property: the mock keeps serving one stable value across two reads.
#[test]
fn clip_capture_from_dedupes_on_repaste() {
    let repeat = LocalMockClipboard::with_current(Some("repeat"));
    assert_eq!(repeat.current().as_deref(), Some("repeat"));
    assert_eq!(repeat.current(), repeat.current(), "fixture: stable backend value");

    let mut history = ClipboardHistory::new();
    let first = capture_from(&repeat, &mut history, 1);
    let second = capture_from(&repeat, &mut history, 2);
    assert_eq!(first, CaptureResult::Stored { id: 1, redacted: false });
    assert_eq!(second, first, "same id returned on repaste");
    assert_eq!(history.len(), 1, "no duplicate entry");
    assert_eq!(history.recents()[0].copied_at_ms, 2, "timestamp refreshed");
}

// ---------------------------------------------------------------------------
// launcher_pill_anim
// ---------------------------------------------------------------------------

const EPS: f64 = 1e-4;
const FRAME_MS: f64 = 1000.0 / 60.0;
const ROW: f64 = 44.0;

fn animator() -> PillAnimator {
    PillAnimator::new(ROW)
}

/// Advance with fixed simulated frames until settled; returns frames consumed.
fn advance_until_settled(anim: &mut PillAnimator) -> u32 {
    for frame in 1..=30 {
        anim.advance_ms(FRAME_MS);
        if anim.settled() {
            return frame;
        }
    }
    30
}

/// The pill glides to the target instead of snapping in one frame or freezing.
/// Fixture property: an index-2 jump at 44px is an 88px move, far larger than
/// the ~0.5px rest threshold, so snap/frozen stubs are clearly distinguishable.
#[test]
fn pill_glides_toward_target_not_snap() {
    let mut anim = animator();
    anim.set_target_index(2);
    let distance = 2.0 * ROW;
    assert!(distance > 16.0 && distance > 10.0 * 0.5, "fixture: 88px jump is significant");
    assert_eq!(anim.current_y(), -distance, "starting offset is target-relative");
    assert_ne!(anim.current_y(), 0.0, "a snap stub would already be settled");

    let before = anim.current_y();
    anim.advance_ms(FRAME_MS);
    let after = anim.current_y();
    assert!(after.abs() > EPS, "must NOT snap to target in a single frame");
    assert!((after - before).abs() > EPS, "must actually move");
    assert!(after > before && after < 0.0, "monotonic glide toward 0, no overshoot");

    let mut previous = after;
    while !anim.settled() {
        anim.advance_ms(FRAME_MS);
        let now = anim.current_y();
        assert!(now >= previous - 1e-9, "no backward motion mid-glide");
        assert!(now <= 1e-9, "no overshoot past the target");
        previous = now;
    }
}

/// The glide lands exactly on target in ~0.08 s of simulated time.
/// Fixture property: the starting offset is nonzero, so an always-settled stub
/// cannot satisfy the settle assertions.
#[test]
fn pill_settles_exactly_near_80ms() {
    let mut anim = animator();
    anim.set_target_index(2);
    assert_eq!(anim.current_y(), -88.0, "fixture: travelling at the start");
    assert!(!anim.settled(), "fixture: not settled before any frame");

    let frames = advance_until_settled(&mut anim);
    let settle_s = frames as f64 * FRAME_MS / 1000.0;
    assert!((0.05..=0.12).contains(&settle_s), "settle time ~0.08s, got {settle_s:.3}s");
    assert!(anim.settled(), "must report settled");
    assert_eq!(anim.current_y(), 0.0, "exact rest: zero residual offset");
    assert_eq!(anim.index(), 2, "nearest row is the target row");
}

/// Retargeting mid-flight changes the target but preserves the live position
/// and momentum, so the glide continues from where it was. Fixture property:
/// the pill is demonstrably still travelling with a negative offset first.
#[test]
fn pill_retarget_mid_flight_preserves_motion() {
    let mut anim = animator();
    anim.set_target_index(4);
    for _ in 0..3 {
        anim.advance_ms(FRAME_MS);
    }
    assert!(!anim.settled(), "fixture: still travelling before retarget");
    let before = anim.current_y();
    assert!(before < 0.0 && before.abs() > EPS, "fixture: mid-glide offset is negative");

    // target moves from 4*44=176 to 0; current_y = position - target, so a
    // position-preserving retarget shifts the offset by exactly +176 px.
    anim.set_target_index(0);
    let after = anim.current_y();
    assert!(
        (after - (before + 176.0)).abs() < 1e-6,
        "retarget must keep the current position, not snap to the new target"
    );
    assert!(after > 0.0, "offset is now measured against the nearer row 0");

    advance_until_settled(&mut anim);
    assert!(anim.settled(), "settles at the new target");
    assert_eq!(anim.current_y(), 0.0);
    assert_eq!(anim.index(), 0);
}

/// Positions scale linearly with row height, stay finite under hostile input,
/// and the frame descriptor mirrors the animator (travelling alpha -> 1.0 on
/// rest). Fixture property: two different row heights give different targets.
#[test]
fn pill_row_height_scaling_finite_and_frame_pill() {
    let mut tall = PillAnimator::new(44.0);
    tall.set_target_index(2);
    let mut short = PillAnimator::new(22.0);
    short.set_target_index(2);
    assert_eq!(tall.row_height(), 44.0);
    assert_eq!(short.row_height(), 22.0, "fixture: distinct row heights");
    assert_eq!(tall.current_y(), -88.0, "index 2 at 44px targets 88px");
    assert_eq!(short.current_y(), -44.0, "same index at 22px targets 44px");
    assert!(tall.current_y().is_finite() && short.current_y().is_finite());

    // FramePill mirrors the animator while travelling: y == current_y and alpha
    // eases from REST_ALPHA up to 1.0 as the pill closes the gap.
    let travelling = FramePill::from_animator(&tall);
    assert_eq!(travelling.y, tall.current_y(), "descriptor carries the animator y");
    assert!((0.0..=1.0).contains(&travelling.alpha));
    assert_eq!(travelling.alpha, REST_ALPHA, "a full row away sits at REST_ALPHA");

    advance_until_settled(&mut tall);
    let landed = FramePill::from_animator(&tall);
    assert_eq!(landed.y, 0.0);
    assert_eq!(landed.alpha, 1.0, "alpha reaches full opacity on landing");
    assert_eq!(landed, FramePill::identity());
    assert_eq!(tall.index(), 2);
    assert_eq!(tall.current_y(), 0.0);

    // Hostile geometry/clock inputs must resolve to a finite offset.
    let mut hostile = PillAnimator::new(f64::NAN);
    assert!(hostile.current_y().is_finite(), "non-finite row height collapses safely");
    assert_eq!(hostile.index(), 0);
    hostile.set_target_index(usize::MAX);
    assert!(hostile.current_y().is_finite(), "clamped huge index stays finite");
    for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, f64::MAX, -1.0] {
        hostile.advance_ms(bad);
        assert!(hostile.current_y().is_finite(), "hostile dt must not poison the spring");
    }

    let mut clocked = animator();
    let mut clock = PillClock::new(0.0);
    let y0 = paint_offset_with_clock(&mut clocked, &mut clock, 16.0, 2);
    assert!(y0.is_finite(), "clock helper offset is finite");
    let y1 = paint_offset_with_clock(&mut clocked, &mut clock, 16.0, 2);
    assert_eq!(y0, y1, "repeated timestamp is idempotent");
}
