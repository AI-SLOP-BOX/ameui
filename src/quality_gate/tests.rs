//! Pins split from src/quality_gate.rs for the 800-line budget.

use super::*;

mod tests {
    use super::*;

    fn baseline() -> CoverageBaseline {
        CoverageBaseline::new(80.0, DEFAULT_COVERAGE_TOLERANCE_PP)
    }

    fn bench_baselines() -> Vec<BenchBaseline> {
        vec![
            BenchBaseline::new("layout_1000_rows", 1_000, DEFAULT_BENCH_TOLERANCE_RATIO)
                .expect("valid"),
            BenchBaseline::new("svg_raster_512", 2_000, 0.0).expect("valid"),
        ]
    }

    fn gate() -> QualityGate {
        QualityGate::new(
            FuzzTargetRegistry::known_targets(),
            baseline(),
            bench_baselines(),
        )
    }

    fn healthy_benches() -> Vec<BenchResult> {
        vec![
            BenchResult::new("layout_1000_rows", 1_050).expect("valid"),
            BenchResult::new("svg_raster_512", 2_000).expect("valid"),
        ]
    }

    /// PIN (REQ-576, fuzz registry): registration is by unique exact name,
    /// disabled targets stay registered but leave the rotation, and a prefix
    /// of a registered name is not a match. A Vec-push registry or a
    /// `starts_with` lookup fails one of these assertions.
    #[test]
    fn fuzz_registry_rejects_duplicates_and_schedules_only_enabled() {
        let mut registry = FuzzTargetRegistry::known_targets();
        assert_eq!(registry.targets().len(), 11);
        assert_eq!(registry.scheduled().len(), 11);

        assert_eq!(
            registry.get("ame_source").map(FuzzTarget::name),
            Some("ame_source")
        );
        assert!(registry.get("ame_source_extra").is_none());
        assert!(registry.get("missing").is_none());

        let duplicate = FuzzTarget::new("ame_source", "other/corpus", 30).expect("valid");
        assert!(registry.register(duplicate).is_err());
        assert_eq!(
            registry.targets().len(),
            11,
            "a duplicate must not be stored"
        );
        assert_eq!(
            registry.get("ame_source").unwrap().corpus(),
            "fuzz/corpus/ame_source"
        );

        let names: Vec<_> = registry.scheduled().iter().map(|t| t.name()).collect();
        assert_eq!(
            names,
            vec![
                "ame_source",
                "svg_markup",
                "amec_pack",
                "deep_link",
                "rich_clipboard",
                "locale_tags",
                "incoming_share",
                "pdf_info",
                "markdown_lite",
                "rich_text_html",
                "gradle_kts",
            ]
        );
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        for target in registry.targets() {
            assert!(
                root.join("fuzz/fuzz_targets")
                    .join(format!("{}.rs", target.name()))
                    .is_file(),
                "registered fuzz target `{}` has no source file",
                target.name()
            );
            assert!(
                root.join(target.corpus()).is_dir(),
                "registered fuzz target `{}` has no corpus directory",
                target.name()
            );
        }

        // Disabling is reversible and preserves the description.
        let disabled = FuzzTarget::new("slow_proto", "fuzz/corpus/slow_proto", 300)
            .expect("valid")
            .with_enabled(false);
        registry.register(disabled).expect("unique name");
        assert_eq!(
            registry.scheduled().len(),
            11,
            "disabled target is not scheduled"
        );
        assert_eq!(
            registry.targets().len(),
            12,
            "disabled target stays registered"
        );
        assert!(!registry.get("slow_proto").unwrap().enabled());
        assert_eq!(
            registry.get("slow_proto").unwrap().max_total_time_secs(),
            300
        );

        assert!(FuzzTarget::new("", "corpus", 60).is_err());
        assert!(FuzzTarget::new("zero", "corpus", 0).is_err());
        assert!(FuzzTargetRegistry::new().is_empty());
    }

    /// PIN (REQ-576, coverage tolerance): the tolerance is in percentage
    /// points, not relative percent. At a 50% baseline a 1.5pp drop passes a
    /// 2pp tolerance; a relative-percent implementation computes 2% of 50
    /// (1.0pp) and would wrongly fail this case.
    #[test]
    fn coverage_tolerance_is_percentage_points_not_relative() {
        let low = CoverageBaseline::new(50.0, 2.0);
        let comparison = low.compare(48.5);
        assert_eq!(comparison.verdict, CoverageVerdict::Pass);
        assert!(comparison.passed());
        assert_eq!(comparison.delta_pp, -1.5);
        assert_eq!(low.allowed_floor_pct(), 48.0);

        // The same absolute tolerance at a different baseline behaves the
        // same way — a relative tolerance would change with the baseline.
        let high = CoverageBaseline::new(90.0, 2.0);
        assert!(high.compare(88.5).passed());
    }

    /// PIN (REQ-576, coverage decision): a drop beyond tolerance regresses,
    /// equality at the floor is inclusive, and an increase always passes.
    /// A strict `<` at the boundary, or a rule that treats any change as a
    /// regression, fails these assertions.
    #[test]
    fn coverage_regression_floor_is_inclusive_and_increases_pass() {
        let floor = baseline();
        let regression = floor.compare(77.5);
        assert_eq!(regression.verdict, CoverageVerdict::Regression);
        assert!(!regression.passed());
        assert_eq!(regression.delta_pp, -2.5);

        let at_floor = floor.compare(78.0);
        assert_eq!(at_floor.verdict, CoverageVerdict::Pass);
        assert!(at_floor.passed());

        let improved = floor.compare(95.0);
        assert_eq!(improved.verdict, CoverageVerdict::Pass);
        assert_eq!(improved.delta_pp, 15.0);

        // A zero tolerance is strict equality with the baseline.
        let strict = CoverageBaseline::new(80.0, 0.0);
        assert!(strict.compare(80.0).passed());
        assert!(!strict.compare(79.999).passed());
    }

    /// PIN (REQ-576, coverage fail-closed): NaN, infinities and percentages
    /// outside 0..=100 are `Invalid` and never pass, and a nonsensical
    /// baseline/tolerance is normalized rather than widening the floor.
    /// Treating NaN as "no data, skip" would let a broken coverage job go
    /// green.
    #[test]
    fn invalid_coverage_fails_closed_and_bad_baselines_are_normalized() {
        for measured in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY, -0.1, 100.1] {
            let comparison = baseline().compare(measured);
            assert_eq!(comparison.verdict, CoverageVerdict::Invalid);
            assert!(!comparison.passed());
            assert_eq!(comparison.delta_pp, 0.0);
        }

        let normalized = CoverageBaseline::new(f64::NAN, -5.0);
        assert_eq!(normalized.baseline_pct(), 0.0);
        assert_eq!(normalized.tolerance_pp(), 0.0);
        assert_eq!(normalized.allowed_floor_pct(), 0.0);
        assert!(normalized.compare(0.0).passed());

        // An infinite tolerance must collapse to zero slack, not to 100pp —
        // otherwise a broken config would let any coverage number pass.
        let normalized = CoverageBaseline::new(150.0, f64::INFINITY);
        assert_eq!(normalized.baseline_pct(), 100.0);
        assert_eq!(normalized.tolerance_pp(), 0.0);
        assert_eq!(normalized.allowed_floor_pct(), 100.0);
    }

    /// PIN (REQ-576, bench decision): only a slower result beyond the
    /// tolerance regresses; equality passes, faster passes, and a zero
    /// baseline still rejects any positive time. A two-sided "any change"
    /// check, or an implementation that ignores the bench name, fails here.
    #[test]
    fn bench_regression_is_one_sided_named_and_bounded() {
        let baseline = BenchBaseline::new("layout_1000_rows", 1_000, 0.10).expect("valid");
        let at_limit = BenchResult::new("layout_1000_rows", 1_100).expect("valid");
        let comparison = at_limit.regression_check(&baseline);
        assert_eq!(
            comparison.verdict,
            BenchVerdict::Pass,
            "equality is within tolerance"
        );
        assert!(comparison.passed());
        assert_eq!(comparison.ratio, Some(1.1));
        assert_eq!(comparison.allowed_ns, 1_100.0);

        let slower = BenchResult::new("layout_1000_rows", 1_101).expect("valid");
        assert_eq!(
            slower.regression_check(&baseline).verdict,
            BenchVerdict::Regression
        );
        let faster = BenchResult::new("layout_1000_rows", 800).expect("valid");
        assert_eq!(
            faster.regression_check(&baseline).verdict,
            BenchVerdict::Pass
        );

        let wrong_name = BenchResult::new("svg_raster_512", 50).expect("valid");
        let incomparable = wrong_name.regression_check(&baseline);
        assert_eq!(incomparable.verdict, BenchVerdict::Incomparable);
        assert!(
            !incomparable.passed(),
            "a different bench must not silently pass"
        );

        let zero = BenchBaseline::new("zero", 0, 0.5).expect("valid");
        assert_eq!(
            BenchResult::new("zero", 1)
                .expect("valid")
                .regression_check(&zero)
                .verdict,
            BenchVerdict::Regression
        );
        let zero_result = BenchResult::new("zero", 0)
            .expect("valid")
            .regression_check(&zero);
        assert!(zero_result.passed());
        assert!(
            zero_result.ratio.is_none(),
            "a zero baseline has no finite ratio"
        );

        assert!(BenchBaseline::new("", 1, 0.1).is_err());
        assert!(BenchResult::new("", 1).is_err());
    }

    /// PIN (REQ-576, gate pass/fail): the gate is green only when every
    /// component is green. Each individual failure — coverage regression,
    /// invalid coverage, bench regression, missing measurement, or an empty
    /// fuzz rotation — must flip the same decision to red with a blocker.
    #[test]
    fn quality_gate_passes_only_when_every_check_passes() {
        let green = gate().evaluate(80.0, &healthy_benches());
        assert!(green.passed(), "{:?}", green.blockers());
        assert!(green.blockers().is_empty());
        assert_eq!(green.fuzz_target_count(), 11);
        assert!(green.coverage().passed());
        assert_eq!(green.benches().len(), 2);
        assert!(green.benches().iter().all(BenchComparison::passed));

        let coverage_regression = gate().evaluate(70.0, &healthy_benches());
        assert!(!coverage_regression.passed());
        assert!(
            coverage_regression
                .blockers()
                .iter()
                .any(|b| b.contains("coverage"))
        );

        let invalid = gate().evaluate(f64::NAN, &healthy_benches());
        assert!(!invalid.passed());
        assert!(invalid.coverage().verdict == CoverageVerdict::Invalid);

        let mut slow = healthy_benches();
        slow[0] = BenchResult::new("layout_1000_rows", 2_000).expect("valid");
        let bench_regression = gate().evaluate(80.0, &slow);
        assert!(!bench_regression.passed());
        assert!(
            bench_regression
                .blockers()
                .iter()
                .any(|b| b.contains("layout_1000_rows"))
        );

        let missing = gate().evaluate(80.0, &healthy_benches()[..1]);
        assert!(!missing.passed());
        assert!(
            missing
                .blockers()
                .iter()
                .any(|b| b.contains("missing bench"))
        );

        let ambiguous = gate().evaluate(
            80.0,
            &[
                healthy_benches()[0].clone(),
                healthy_benches()[0].clone(),
                healthy_benches()[1].clone(),
            ],
        );
        assert!(!ambiguous.passed());
        assert!(ambiguous.blockers().iter().any(|b| b.contains("ambiguous")));

        let empty_fuzz = QualityGate::new(FuzzTargetRegistry::new(), baseline(), bench_baselines());
        let no_fuzz = empty_fuzz.evaluate(80.0, &healthy_benches());
        assert!(!no_fuzz.passed());
        assert_eq!(no_fuzz.fuzz_target_count(), 0);
        assert!(no_fuzz.blockers().iter().any(|b| b.contains("fuzz")));
    }

    /// PIN (REQ-576, evidence): serializing the decision keeps the measured
    /// values and blockers, so a CI log can explain a red gate instead of
    /// only reporting a boolean.
    #[test]
    fn gate_decision_serializes_measured_evidence() {
        let value = serde_json::to_value(gate().evaluate(78.0, &healthy_benches()))
            .expect("decision serializes");
        assert_eq!(value["passed"], true);
        assert_eq!(value["coverage"]["measured_pct"], 78.0);
        assert_eq!(value["coverage"]["delta_pp"], -2.0);
        assert_eq!(value["coverage"]["verdict"], "Pass");
        assert_eq!(value["benches"][0]["verdict"], "Pass");
        assert_eq!(value["blockers"].as_array().unwrap().len(), 0);

        let failed = serde_json::to_value(gate().evaluate(70.0, &healthy_benches()))
            .expect("decision serializes");
        assert_eq!(failed["passed"], false);
        assert_eq!(failed["coverage"]["verdict"], "Regression");
        assert!(
            failed["blockers"].as_array().unwrap()[0]
                .as_str()
                .unwrap()
                .contains("coverage")
        );
    }

    /// Rendered visual-snapshot outcomes participate in the decision: a clean
    /// frame passes and a real pixel diff blocks, with serializable evidence.
    #[test]
    fn visual_snapshot_outcomes_block_the_gate_on_real_diffs() {
        use crate::visual_regression::{
            ImageSize, SnapshotCase, Tolerance, case_digest, compare_snapshots_cpu,
        };

        let case = SnapshotCase::new("panel", ImageSize::new(2, 2), "light");
        let tolerance = Tolerance::exact();
        let baseline = vec![10_u8; 16];
        let clean_diff = compare_snapshots_cpu(&baseline, &baseline, 2, &tolerance);
        let clean = VisualSnapshotOutcome::new("panel", case_digest(&case), tolerance, clean_diff);
        let clean_decision = gate().evaluate_with_visuals(80.0, &healthy_benches(), &[clean]);
        assert!(clean_decision.passed());
        assert_eq!(clean_decision.visuals().len(), 1);
        assert!(clean_decision.visuals()[0].passed);

        let mut broken = baseline.clone();
        broken[0] = 11;
        let diff = compare_snapshots_cpu(&baseline, &broken, 2, &tolerance);
        assert_eq!(diff.changed_pixels, 1);
        let outcome = VisualSnapshotOutcome::new("panel", case_digest(&case), tolerance, diff);
        let failed = gate().evaluate_with_visuals(80.0, &healthy_benches(), &[outcome]);
        assert!(!failed.passed());
        assert!(!failed.visuals()[0].passed);
        assert!(
            failed
                .blockers()
                .iter()
                .any(|blocker| blocker.contains("visual snapshot `panel`"))
        );
        let value = serde_json::to_value(&failed).expect("decision serializes");
        assert_eq!(value["visuals"][0]["passed"], false);
        assert_eq!(value["visuals"][0]["changed_pixels"], 1);
    }
}
