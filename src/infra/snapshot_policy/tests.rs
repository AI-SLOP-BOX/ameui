use super::*;

fn scene(theme: &str, width: u32, height: u32, scale: f32) -> SceneParams {
    SceneParams::new(theme, width, height, scale).with_item(SceneItem::new(
        "title",
        SceneItemKind::Text,
        [8.0, 12.0, 200.0, 24.0],
        0xff00_0000,
    ))
}

/// PIN (REQ-551 completion condition, determinism): the same scene inputs,
/// built as distinct values in distinct allocations, must produce
/// byte-identical digests on every call. An implementation that uses a
/// random seed, a clock, pointer identity or map iteration order fails.
#[test]
fn identical_inputs_produce_byte_identical_digests() {
    let first = scene("light", 1280, 720, 1.5);
    let second = scene("light", 1280, 720, 1.5); // separate Strings/Vec/items
    assert_eq!(first, second, "the fixture itself must be equivalent");

    let baseline = capture_digest(&first);
    for _ in 0..16 {
        let again = capture_digest(&second);
        assert_eq!(again.as_bytes(), baseline.as_bytes());
        assert_eq!(again.to_hex(), baseline.to_hex());
        assert_eq!(again, SnapshotDigest::from_hex(&baseline.to_hex()).unwrap());
    }

    // No state leaks between calls: hashing a different scene in between
    // must not perturb a repeat capture of the original.
    let other = capture_digest(&scene("dark", 1280, 720, 1.5));
    assert_ne!(other, baseline);
    assert_eq!(capture_digest(&first), baseline);

    let diff = diff_report(baseline, capture_digest(&second));
    assert!(diff.equal());
    assert_eq!(diff.differing_bits, 0);
    assert!(snapshots_match(baseline, capture_digest(&second)));
    assert!(diff.summary().contains("0 differing bits"));
    assert_eq!(baseline.to_hex().len(), 32);
}

/// PIN (REQ-551 completion condition, sensitivity): changing the theme or
/// the size must yield a *different* digest, with a non-zero bit distance.
/// An implementation that hashes only pixel dimensions (theme-blind) or
/// only a palette name (size-blind) fails one of these assertions.
#[test]
fn theme_and_size_changes_produce_different_digests() {
    let baseline = capture_digest(&scene("light", 1280, 720, 1.0));

    let cases: [(&str, SceneParams); 5] = [
        ("theme", scene("dark", 1280, 720, 1.0)),
        ("width", scene("light", 1440, 720, 1.0)),
        ("height", scene("light", 1280, 900, 1.0)),
        ("scale", scene("light", 1280, 720, 2.0)),
        (
            "item",
            scene("light", 1280, 720, 1.0).with_item(SceneItem::new(
                "card",
                SceneItemKind::Rect,
                [0.0, 0.0, 40.0, 40.0],
                0xff11_2233,
            )),
        ),
    ];
    for (label, params) in cases {
        let digest = capture_digest(&params);
        let diff = diff_report(baseline, digest);
        assert_ne!(digest, baseline, "{label} change must alter the digest");
        assert!(!diff.equal(), "{label}: diff_report must report changed");
        assert!(
            diff.differing_bits > 0,
            "{label}: bit distance must be non-zero"
        );
        assert!(!snapshots_match(baseline, digest));
        assert!(diff.summary().contains("changed"));
    }

    // A palette-only change (item color) is visible too: same geometry and
    // theme, different paint, so a baseline cannot mask a theme regression.
    let mut recolored = scene("light", 1280, 720, 1.0);
    recolored.items[0].color = 0xff00_ff00;
    assert_ne!(capture_digest(&recolored), baseline);
}

/// PIN (REQ-551 completion condition, perf record): the measurement report
/// carries frame timing (and cache statistics), not just a pass/fail flag.
/// Serialization is asserted field-by-field so a report that drops timing
/// fails even if its counters still look plausible.
#[test]
fn perf_report_carries_frame_timing_and_cache_stats() {
    let mut report = PerfReport::new("amec measure --inspect");
    report.push(PerfRecord::new(8.25, 9, 1).with_budget(16.67));
    report.push(PerfRecord::new(12.5, 4, 6).with_budget(16.67));

    assert_eq!(report.frame_count(), 2);
    assert_eq!(report.frame_timings(), vec![8.25, 12.5]);
    assert_eq!(report.worst_frame_ms(), 12.5);
    assert_eq!(report.mean_frame_ms(), 10.375);
    assert_eq!(report.total_cache_hits(), 13);
    assert_eq!(report.total_cache_misses(), 7);
    assert!((report.cache_hit_rate() - 13.0 / 20.0).abs() < 1e-12);
    assert!(report.all_within_budget());
    assert_eq!(report.exceeded_budgets(), 0);

    // The text form mentions the measurement explicitly.
    let text = report.summary();
    assert!(text.contains("frame_ms="), "{text}");
    assert!(text.contains("8.250"), "{text}");

    // The serialized report really carries the timing and cache fields.
    let value = serde_json::to_value(&report).expect("report serializes");
    assert_eq!(value["records"][0]["frame_ms"].as_f64(), Some(8.25));
    assert_eq!(value["records"][1]["frame_ms"].as_f64(), Some(12.5));
    assert_eq!(value["records"][0]["cache_hits"].as_u64(), Some(9));
    assert_eq!(value["records"][0]["cache_misses"].as_u64(), Some(1));
}

#[test]
fn budget_checks_flag_over_budget_frames_only() {
    let ok = PerfRecord::new(10.0, 8, 2).with_budget(16.67);
    assert_eq!(ok.budget_status(), BudgetStatus::Within);
    assert!(ok.within_budget());
    assert_eq!(ok.cache_requests(), 10);
    assert!((ok.cache_hit_rate() - 0.8).abs() < 1e-12);

    let slow = PerfRecord::new(20.0, 0, 0).with_budget(16.67);
    assert_eq!(slow.budget_status(), BudgetStatus::Exceeded);
    assert!(!slow.within_budget());

    // No budget is not a failure, but it is not reported as "Within".
    let unbounded = PerfRecord::new(20.0, 1, 0);
    assert_eq!(unbounded.budget_status(), BudgetStatus::NoBudget);
    assert!(unbounded.within_budget());
    assert_eq!(
        unbounded.with_budget(-1.0).budget_status(),
        BudgetStatus::NoBudget
    );

    let mut report = PerfReport::default();
    report.push(ok);
    report.push(slow);
    assert_eq!(report.exceeded_budgets(), 1);
    assert!(!report.all_within_budget());
    assert_eq!(report.cache_hit_rate(), 0.8);
}

#[test]
fn pathological_inputs_are_sanitized() {
    // NaN payloads must not split an otherwise identical baseline.
    let a = SceneParams::new("light", 100, 100, f32::NAN);
    let b = SceneParams::new("light", 100, 100, f32::NAN);
    assert_eq!(capture_digest(&a), capture_digest(&b));

    let half = u64::MAX / 2;
    let record = PerfRecord::new(f64::NAN, half, half);
    assert_eq!(record.frame_ms, 0.0);
    assert_eq!(record.cache_requests(), u64::MAX - 1);
    assert!((record.cache_hit_rate() - 0.5).abs() < 1e-12);
    // Saturating totals never wrap a counter around to zero.
    assert_eq!(
        PerfRecord::new(0.0, u64::MAX, u64::MAX).cache_requests(),
        u64::MAX
    );
    assert!(record.with_budget(f64::NAN).frame_budget_ms.is_none());
    assert!(PerfReport::new("empty").frame_timings().is_empty());
    assert_eq!(PerfReport::new("empty").mean_frame_ms(), 0.0);
}
