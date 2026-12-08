use super::*;


    fn close(actual: f64, expected: f64, what: &str) {
        assert!(
            (actual - expected).abs() <= 1e-9,
            "{what}: expected {expected}, got {actual}"
        );
    }

    /// PIN (REQ-438): a changing numeric value really rolls through the
    /// interval — interior samples are distinct, strictly between the two
    /// endpoints, and monotonic. A stub that only emits endpoints fails.
    #[test]
    fn roll_produces_intermediate_values_between_old_and_new() {
        let roll = NumberRoll::new(12.0, 87.0, 200);
        let samples: Vec<(i64, f64)> = [0, 50, 100, 150, 200]
            .into_iter()
            .map(|t| (t, roll.value_at(t)))
            .collect();

        close(samples[0].1, 12.0, "start value");
        close(samples[4].1, 87.0, "end value");
        for &(_, value) in &samples[1..4] {
            assert!(
                12.0 < value && value < 87.0,
                "interior sample must be strictly between endpoints: {value}"
            );
        }
        // Distinct, strictly increasing interior frames (not a two-value stub).
        let interior: Vec<f64> = samples[1..4].iter().map(|&(_, v)| v).collect();
        close(interior[0], 30.75, "quarter value");
        close(interior[1], 49.5, "mid value");
        close(interior[2], 68.25, "three-quarter value");
        assert!(interior.windows(2).all(|w| w[0] < w[1]), "{interior:?}");

        // Descending rolls interpolate the other way, still strictly inside.
        let down = NumberRoll::new(87.0, 12.0, 200);
        let mid = down.value_at(100);
        assert!(12.0 < mid && mid < 87.0, "descending interior: {mid}");
        close(mid, 49.5, "descending mid");
    }

    /// PIN (REQ-438): at an intermediate frame the clip-cell recipe carries
    /// *both* the old and new value, and the changed digit column has both
    /// glyphs partially visible (old sliding out, new sliding in). A frame
    /// that only swaps text at the boundary fails this.
    #[test]
    fn roll_frame_shows_old_and_new_vertical_slide_in_clip_cell() {
        let roll = NumberRoll::new(12.0, 87.0, 200);
        let mid = roll.frame_at(100);
        assert_eq!(mid.from_text, "12.0");
        assert_eq!(mid.to_text, "87.0");
        assert_eq!(mid.value_text, "49.5");
        close(mid.progress as f64, 0.5, "mid progress");

        let rolling: Vec<WheelFrame> = mid.wheels.iter().copied().filter(|w| w.changes()).collect();
        let pairs: Vec<(u8, u8)> = rolling.iter().map(|w| (w.from_digit, w.to_digit)).collect();
        assert!(
            pairs.contains(&(2, 7)),
            "the ones digit 2 -> 7 must roll: {pairs:?}"
        );
        assert!(
            pairs.contains(&(1, 8)),
            "the tens digit 1 -> 8 must roll: {pairs:?}"
        );
        for wheel in &rolling {
            assert!(
                wheel.offset > 0.0 && wheel.offset < 1.0,
                "mid-wheel must be mid-slide: {:?}",
                wheel
            );
            assert!(wheel.old_visibility() > 0.0, "old glyph still in clip");
            assert!(wheel.new_visibility() > 0.0, "new glyph already in clip");
            close(
                wheel.old_visibility() as f64,
                0.5,
                "half of old glyph visible",
            );
            close(
                wheel.new_visibility() as f64,
                0.5,
                "half of new glyph visible",
            );
        }

        // Endpoint frames pin the slide fully to one glyph each.
        let start = roll.frame_at(0);
        let end = roll.frame_at(200);
        assert!(start.wheels.iter().all(|w| w.offset == 0.0));
        assert!(end.wheels.iter().all(|w| w.offset == 1.0));
        assert!(
            start
                .wheels
                .iter()
                .all(|w| w.old_visibility() == 1.0 && w.new_visibility() == 0.0)
        );
        assert!(
            end.wheels
                .iter()
                .all(|w| w.old_visibility() == 0.0 && w.new_visibility() == 1.0)
        );
    }

    /// PIN (REQ-438): clamped mode holds the exact endpoints outside the roll
    /// window (including samples taken before it) and never overshoots.
    #[test]
    fn roll_clamped_mode_holds_endpoints_and_never_overshoots() {
        let roll = NumberRoll::new(12.0, 87.0, 200);
        close(roll.progress(-50).into(), 0.0, "pre-start progress");
        close(roll.progress(1_000).into(), 1.0, "post-end progress");
        close(roll.value_at(-50), 12.0, "pre-start value");
        close(roll.value_at(1_000), 87.0, "post-end value");
        assert_eq!(roll.frame_at(-50).value_text, "12.0");
        assert_eq!(roll.frame_at(1_000).value_text, "87.0");

        // Zero duration in clamped mode is an immediate, single-frame roll.
        let immediate = NumberRoll::new(3.0, 9.0, 0);
        close(immediate.value_at(0), 9.0, "zero duration resolves at once");
        assert_eq!(immediate.frame_at(0).from_text, "3.0");
        assert_eq!(immediate.frame_at(0).to_text, "9.0");
    }

    /// PIN (REQ-438): instant mode emits the target at every sample, with no
    /// intermediate rolled values and all wheels fully slid in.
    #[test]
    fn roll_instant_mode_has_no_intermediate_frames() {
        let roll = NumberRoll::instant(12.0, 87.0);
        for t in [-1, 0, 25, 100, 999] {
            close(roll.value_at(t), 87.0, "instant value");
            close(roll.progress(t).into(), 1.0, "instant progress");
            let frame = roll.frame_at(t);
            assert_eq!(frame.value_text, "87.0");
            assert!(frame.wheels.iter().all(|w| w.offset == 1.0));
        }
        let values: Vec<f64> = [-1, 0, 25, 100, 999]
            .into_iter()
            .map(|t| roll.value_at(t))
            .collect();
        assert!(
            values.windows(2).all(|w| w[0] == w[1]),
            "instant roll must not vary: {values:?}"
        );
    }

    /// PIN (REQ-438): every frame keeps one fixed width (the tabular-nums
    /// data analogue) so digit columns do not jitter sideways mid-roll.
    #[test]
    fn roll_keeps_fixed_width_digit_columns() {
        let roll = NumberRoll::new(8.0, 1234.0, 90);
        let frames: Vec<RollFrame> = [0, 30, 60, 90]
            .into_iter()
            .map(|t| roll.frame_at(t))
            .collect();
        let widths: Vec<usize> = frames
            .iter()
            .flat_map(|f| [f.value_text.len(), f.from_text.len(), f.to_text.len()])
            .collect();
        assert!(
            widths.iter().all(|&w| w == widths[0]),
            "all widths must agree: {widths:?}"
        );
        assert_eq!(widths[0], 6, "1234.0 is six bytes");
        assert_eq!(frames[0].value_text, "0008.0");
        assert!(
            frames
                .iter()
                .all(|f| f.wheels.len() == frames[0].wheels.len())
        );
    }

    /// Non-finite endpoints, equal endpoints and extreme magnitudes all stay
    /// finite, parseable and deterministic.
    #[test]
    fn roll_sanitizes_non_finite_and_degenerate_inputs() {
        let nan = NumberRoll::new(f64::NAN, 10.0, 10);
        close(nan.value_at(0), 0.0, "NaN start -> 0");
        close(nan.value_at(10), 10.0, "finite end kept");

        let inf = NumberRoll::new(2.0, f64::INFINITY, 10);
        close(inf.value_at(10), 0.0, "inf end -> 0");

        let still = NumberRoll::new(7.0, 7.0, 10);
        assert_eq!(still.frame_at(5).value_text, "7.0");
        assert!(still.frame_at(5).wheels.iter().all(|w| !w.changes()));

        let extreme = NumberRoll::new(f64::MAX, -f64::MAX, 4);
        for t in 0..=4 {
            let frame = extreme.frame_at(t);
            assert!(
                frame.value.is_finite() && frame.value_text.parse::<f64>().is_ok(),
                "no NaN/inf: {frame:?}"
            );
        }
    }

    /// PIN (REQ-438): staggered characters reveal in index order over time —
    /// at every sample a growing prefix is visible and the rest are still
    /// fully transparent; a simultaneous reveal fails this.
    #[test]
    fn stagger_reveals_characters_in_order_over_time() {
        let stagger = TextStagger::new(4, 100, 50);
        assert_eq!(
            (0..4)
                .map(|i| stagger.start_of(i).unwrap())
                .collect::<Vec<_>>(),
            vec![0, 100, 200, 300]
        );

        let samples: Vec<(u64, Vec<f32>)> = [25, 125, 225, 350]
            .into_iter()
            .map(|t| {
                (
                    t,
                    stagger.states_at(t).into_iter().map(|s| s.alpha).collect(),
                )
            })
            .collect();
        assert_eq!(samples[0].1, vec![0.5, 0.0, 0.0, 0.0]);
        assert_eq!(samples[1].1, vec![1.0, 0.5, 0.0, 0.0]);
        assert_eq!(samples[2].1, vec![1.0, 1.0, 0.5, 0.0]);
        assert_eq!(samples[3].1, vec![1.0, 1.0, 1.0, 1.0]);

        let mut previous_prefix = 0;
        for (t, alphas) in &samples {
            let first_hidden = alphas
                .iter()
                .position(|&a| a == 0.0)
                .unwrap_or(alphas.len());
            assert!(
                alphas[..first_hidden].iter().all(|&a| a > 0.0),
                "visible prefix must be contiguous at {t}ms: {alphas:?}"
            );
            assert!(
                alphas[first_hidden..].iter().all(|&a| a == 0.0),
                "everything after the prefix must be hidden at {t}ms: {alphas:?}"
            );
            assert!(
                first_hidden >= previous_prefix,
                "reveal prefix must not shrink: {first_hidden} < {previous_prefix}"
            );
            previous_prefix = first_hidden;
        }
        assert!(
            samples
                .iter()
                .map(|(_, a)| a.iter().filter(|&&v| v > 0.0).count())
                .collect::<Vec<_>>()
                == vec![1, 2, 3, 4],
            "the visible prefix must grow one character at a time"
        );

        // Per-character alpha never decreases as time advances.
        for index in 0..4 {
            let series: Vec<f32> = [0, 25, 100, 125, 200, 225, 300, 350]
                .into_iter()
                .map(|t| stagger.state_at(index, t).unwrap().alpha)
                .collect();
            assert!(
                series.windows(2).all(|w| w[0] <= w[1]),
                "char {index} alpha must be monotone: {series:?}"
            );
        }
    }

    /// PIN (REQ-438): the offset schedule accompanies alpha — untouched
    /// characters sit at the full slide distance and fully revealed ones at 0.
    #[test]
    fn stagger_offsets_track_alpha_and_finish_at_zero() {
        let stagger = TextStagger::new(2, 40, 20).with_slide_px(12.0);
        let early = stagger.state_at(1, 0).unwrap();
        close(early.alpha.into(), 0.0, "not started alpha");
        close(early.offset_y.into(), 12.0, "not started offset");

        let mid = stagger.state_at(0, 10).unwrap();
        close(mid.alpha.into(), 0.5, "half revealed alpha");
        close(mid.offset_y.into(), 6.0, "half revealed offset");

        let done = stagger.state_at(0, 20).unwrap();
        assert!(done.is_revealed());
        close(done.offset_y.into(), 0.0, "revealed offset is zero");

        assert_eq!(stagger.started_count_at(0), 1);
        assert_eq!(stagger.revealed_count_at(0), 0);
        assert_eq!(stagger.started_count_at(40), 2);
        assert_eq!(stagger.revealed_count_at(60), 2);
        assert_eq!(stagger.states_at(10).len(), 2);
    }

    /// Degenerate staggers stay ordered and finite: empty/zero-interval/zero
    /// reveal cases, hostile start times and non-finite slide distances.
    #[test]
    fn stagger_degenerate_inputs_and_saturating_starts() {
        let empty = TextStagger::new(0, 10, 10);
        assert!(empty.states_at(0).is_empty());
        assert!(empty.start_of(0).is_none());
        assert!(empty.state_at(0, 0).is_none());

        let simultaneous = TextStagger::new(3, 0, 0);
        assert_eq!(
            (0..3)
                .map(|i| simultaneous.start_of(i).unwrap())
                .collect::<Vec<_>>(),
            vec![0, 0, 0]
        );
        assert!(simultaneous.states_at(0).iter().all(CharState::is_revealed));

        let late = TextStagger::new(3, u64::MAX, 10).with_start_ms(u64::MAX - 1);
        let starts: Vec<u64> = (0..3).map(|i| late.start_of(i).unwrap()).collect();
        assert_eq!(starts, vec![u64::MAX - 1, u64::MAX, u64::MAX]);
        assert!(starts.windows(2).all(|w| w[0] <= w[1]), "no wrap");

        let nan_slide = TextStagger::new(1, 0, 0).with_slide_px(f32::NAN);
        assert_eq!(nan_slide.state_at(0, 0).unwrap().offset_y, 0.0);
        let neg_slide = TextStagger::new(1, 0, 0).with_slide_px(-4.0);
        assert_eq!(neg_slide.state_at(0, 0).unwrap().offset_y, 0.0);
    }
