    use super::*;

    const EPS: f32 = 1.0e-5;

    fn assert_close(got: f32, want: f32, label: &str) {
        assert!((got - want).abs() <= EPS, "{label}: got {got}, want {want}");
    }

    /// PIN (REQ-543 completion condition): a value update changes only the
    /// painted value. The invariant geometry (outer bounds, per-channel rects,
    /// tick lines) must be byte-for-byte identical before and after `sample`,
    /// while the channel's fill rect moves. An implementation that stores the
    /// filled extent inside the layout fails the geometry half of this pin.
    #[test]
    fn value_update_changes_only_painted_value_bounds_unchanged() {
        let config = MeterConfig::new(Orientation::Vertical, 5, 100, 1.0);
        let mut meter = LevelMeter::new(config, 2, MeterBounds::new(0.0, 0.0, 40.0, 200.0));

        let geometry_before = meter.geometry();
        let fill_before = meter.fill_rect(0);
        assert_close(fill_before.height, 0.0, "initial fill");

        // A value update for one channel at one instant.
        let painted = meter.sample(0, 0.75, 0);
        let geometry_after = meter.geometry();
        let fill_after = meter.fill_rect(0);

        assert_eq!(
            geometry_before, geometry_after,
            "layout must not change on a value update"
        );
        assert_eq!(
            geometry_after.bounds,
            MeterBounds::new(0.0, 0.0, 40.0, 200.0)
        );
        assert_ne!(fill_before, fill_after, "the painted fill must move");
        assert_close(painted, 0.75, "sample returns the new fill fraction");
        assert_close(fill_after.height, 150.0, "75% of a 200px track");

        // Repeated updates keep geometry fixed while the painted value changes.
        for (level, now) in [(0.1, 10), (0.9, 20), (0.5, 30)] {
            meter.sample(0, level, now);
            assert_eq!(meter.geometry(), geometry_before);
            assert_close(
                meter.fill_rect(0).height,
                200.0 * level,
                "fill tracks level",
            );
        }
    }

    /// PIN (REQ-543 completion condition): the held peak stays put for the
    /// configured `hold_ms` and then decays (drops to the live level). An
    /// implementation that decays on every sample fails the in-window half;
    /// one that never releases fails the after-window half.
    #[test]
    fn peak_holds_for_hold_ms_then_decays_to_live_level() {
        let hold_ms = 100;
        let config = MeterConfig::new(Orientation::Vertical, 5, hold_ms, 1.0);
        let mut meter = LevelMeter::new(config, 1, MeterBounds::new(0.0, 0.0, 20.0, 100.0));

        meter.sample(0, 0.9, 0); // new maximum at t=0
        assert_close(meter.channel(0).peak, 0.9, "peak latched");
        assert_eq!(meter.channel(0).hold_until, hold_ms);
        let held_peak_rect = meter.peak_rect(0);

        // Below-peak sample inside the window: peak must NOT move.
        meter.sample(0, 0.2, 50);
        assert_close(meter.channel(0).peak, 0.9, "peak held inside window");
        assert!(meter.channel(0).is_holding(50));
        assert_eq!(
            meter.peak_rect(0),
            held_peak_rect,
            "marker unchanged while held"
        );
        // And layout is still invariant across these updates.
        assert_eq!(
            meter.geometry().bounds,
            MeterBounds::new(0.0, 0.0, 20.0, 100.0)
        );

        // One millisecond before expiry it is still held.
        meter.sample(0, 0.2, 99);
        assert_close(meter.channel(0).peak, 0.9, "still held at t=99");

        // At expiry the hold is released: peak falls to the live level.
        meter.sample(0, 0.2, 100);
        assert_close(
            meter.channel(0).peak,
            0.2,
            "peak decayed to live level at expiry",
        );
        assert!(!meter.channel(0).is_holding(100));
        assert_ne!(
            meter.peak_rect(0),
            held_peak_rect,
            "marker moved after release"
        );
    }

    /// PIN: only a fresh maximum re-arms the hold window. Below-peak samples
    /// (even at late times) must not push `hold_until` forward, otherwise the
    /// peak would never release under continuous sub-peak input.
    #[test]
    fn only_new_maximum_rearms_hold_window() {
        let config = MeterConfig::new(Orientation::Horizontal, 3, 100, 1.0);
        let mut channel = MeterChannel::new(config.ceiling, config.hold_ms);

        channel.sample(0.8, 0);
        assert_eq!(channel.hold_until, 100);

        // Many sub-peak samples, none of which set a new maximum.
        for now in 10..100 {
            channel.sample(0.3, now);
            assert_eq!(channel.hold_until, 100, "hold window must not be extended");
        }
        assert_close(channel.peak, 0.8, "peak still held");

        // A new (larger) maximum re-arms from its own timestamp.
        channel.sample(0.95, 150);
        assert_eq!(channel.hold_until, 250);
        assert_close(channel.peak, 0.95, "new peak latched");
    }

    /// PIN: overload is a latched warning above the ceiling, not a per-sample
    /// equality. A naive `overload = level > ceiling` implementation fails
    /// because the flag would clear on the next safe sample.
    #[test]
    fn overload_latches_at_ceiling_and_clears_explicitly() {
        let config = MeterConfig::new(Orientation::Vertical, 5, 100, 1.0);
        let mut meter = LevelMeter::new(config, 1, MeterBounds::new(0.0, 0.0, 20.0, 100.0));

        assert!(!meter.channel(0).overload);
        meter.sample(0, 0.99, 0);
        assert!(!meter.channel(0).overload, "below ceiling is safe");

        meter.sample(0, 1.01, 10);
        assert!(meter.channel(0).overload, "above ceiling latches overload");
        meter.sample(0, 0.4, 20);
        assert!(
            meter.channel(0).overload,
            "overload stays latched on a safe sample"
        );

        meter.channel_mut(0).clear_overload();
        assert!(
            !meter.channel(0).overload,
            "explicit clear resets the warning"
        );

        // Ceiling scales both the fill fraction and the overload threshold.
        let loud = MeterConfig::new(Orientation::Vertical, 5, 100, 2.0);
        let mut loud_meter = LevelMeter::new(loud, 1, MeterBounds::new(0.0, 0.0, 20.0, 100.0));
        loud_meter.sample(0, 1.5, 0);
        assert!(!loud_meter.channel(0).overload, "1.5 < ceiling 2.0");
        assert_close(loud_meter.fill_fraction(0), 0.75, "1.5 / 2.0");
    }

    /// PIN: orientation decides the fill direction. A vertical meter grows
    /// from the bottom edge; a horizontal meter grows from the left edge. An
    /// orientation-agnostic implementation fails one of these.
    #[test]
    fn orientation_controls_fill_direction_and_channel_split() {
        let bounds = MeterBounds::new(0.0, 0.0, 100.0, 200.0);

        let mut vertical = LevelMeter::new(
            MeterConfig::new(Orientation::Vertical, 5, 100, 1.0),
            2,
            bounds,
        );
        vertical.sample(0, 0.5, 0);
        let vf = vertical.fill_rect(0);
        // Half height, pinned to the bottom; width is the per-channel column.
        assert_close(vf.width, 50.0, "vertical channel column width");
        assert_close(vf.height, 100.0, "half of 200px");
        assert_close(vf.y, 100.0, "vertical fill starts at the bottom");
        assert_eq!(vertical.geometry().channel_rects.len(), 2);
        assert_close(
            vertical.geometry().channel_rects[0].width,
            50.0,
            "side by side",
        );

        let mut horizontal = LevelMeter::new(
            MeterConfig::new(Orientation::Horizontal, 5, 100, 1.0),
            2,
            bounds,
        );
        horizontal.sample(0, 0.5, 0);
        let hf = horizontal.fill_rect(0);
        // Full width of a stacked row, half of its width filled from the left.
        assert_close(hf.height, 100.0, "horizontal channel spans row height");
        assert_close(hf.width, 50.0, "half of 100px");
        assert_close(hf.x, 0.0, "horizontal fill starts at the left");
        assert_close(
            horizontal.geometry().channel_rects[0].height,
            100.0,
            "stacked",
        );

        assert_eq!(Orientation::Vertical.as_str(), "vertical");
        assert_eq!(Orientation::Horizontal.as_str(), "horizontal");
    }

    /// PIN: channels are independent — updating one never disturbs another,
    /// and each channel gets its own geometry rect and hold timer.
    #[test]
    fn channels_are_independent() {
        let config = MeterConfig::new(Orientation::Vertical, 5, 100, 1.0);
        let mut meter = LevelMeter::new(config, 3, MeterBounds::new(0.0, 0.0, 90.0, 100.0));
        assert_eq!(meter.channel_count(), 3);
        assert_eq!(meter.geometry().channel_rects.len(), 3);

        meter.sample(0, 0.8, 0);
        meter.sample(2, 0.4, 0);
        assert_close(meter.fill_fraction(0), 0.8, "channel 0");
        assert_close(meter.fill_fraction(1), 0.0, "channel 1 untouched");
        assert_close(meter.fill_fraction(2), 0.4, "channel 2");

        meter.sample(0, 0.2, 50); // below channel 0's peak, still holding
        assert_close(meter.channel(0).peak, 0.8, "channel 0 peak held");
        assert_close(meter.channel(2).peak, 0.4, "channel 2 peak unaffected");
        assert_eq!(meter.channel(0).hold_until, 100);
        assert_eq!(meter.channel(2).hold_until, 100);

        // At least one channel is always allocated.
        let single = LevelMeter::new(config, 0, MeterBounds::new(0.0, 0.0, 10.0, 10.0));
        assert_eq!(single.channel_count(), 1);
    }

    /// PIN: scale ticks are evenly spaced from 0 to 1, their physical lines
    /// are derived from bounds, and they are independent of levels.
    #[test]
    fn ticks_are_evenly_spaced_and_level_independent() {
        let config = MeterConfig::new(Orientation::Horizontal, 5, 100, 1.0);
        let mut meter = LevelMeter::new(config, 1, MeterBounds::new(0.0, 0.0, 100.0, 20.0));
        let before = meter.geometry();

        assert_eq!(before.ticks.len(), 5);
        assert_close(before.ticks[0], 0.0, "first tick at zero");
        assert_close(before.ticks[2], 0.5, "middle tick");
        assert_close(before.ticks[4], 1.0, "last tick at full scale");
        assert_eq!(before.tick_rects.len(), 5);
        assert_close(before.tick_rects[0].x, 0.0, "tick 0 at left edge");
        assert_close(before.tick_rects[4].x, 100.0, "tick 4 at right edge");

        meter.sample(0, 0.9, 0);
        assert_eq!(
            meter.geometry(),
            before,
            "ticks must not move with the value"
        );

        let none = tick_positions(0);
        assert!(none.is_empty());
        assert_eq!(tick_positions(1), vec![0.0]);
    }

    /// PIN: explicit hold release drops the peak immediately to the live level,
    /// even inside the hold window.
    #[test]
    fn release_hold_forces_immediate_drop() {
        let config = MeterConfig::new(Orientation::Vertical, 5, 1000, 1.0);
        let mut meter = LevelMeter::new(config, 1, MeterBounds::new(0.0, 0.0, 20.0, 100.0));
        meter.sample(0, 0.9, 0);
        meter.sample(0, 0.3, 10);
        assert_close(meter.channel(0).peak, 0.9, "held inside a long window");

        meter.channel_mut(0).release_hold(10);
        assert_close(meter.channel(0).peak, 0.3, "explicit release -> live level");
        assert_eq!(meter.channel(0).hold_until, 10);
        assert!(!meter.channel(0).is_holding(10));
    }

    /// PIN: pathological inputs are sanitized so no NaN/infinity or inverted
    /// ceiling leaks into fractions or painted rects.
    #[test]
    fn inputs_are_finite_safe() {
        let config = MeterConfig::new(Orientation::Vertical, 5, 100, f32::NAN);
        let mut meter = LevelMeter::new(config, 1, MeterBounds::new(0.0, 0.0, 20.0, 100.0));
        assert_close(
            meter.channel(0).ceiling(),
            DEFAULT_CEILING,
            "NaN ceiling fallback",
        );

        meter.sample(0, f32::NAN, 0);
        assert_close(meter.channel(0).level, 0.0, "NaN level -> 0");
        meter.sample(0, -5.0, 1);
        assert_close(meter.channel(0).level, 0.0, "negative level -> 0");
        meter.sample(0, f32::INFINITY, 2);
        assert!(meter.channel(0).level.is_finite(), "infinity sanitized");

        let zero_ceiling = MeterChannel::new(0.0, 0);
        assert_close(
            zero_ceiling.ceiling(),
            DEFAULT_CEILING,
            "zero ceiling fallback",
        );

        // A zero hold window releases the peak on the very next sample.
        let mut instant = MeterChannel::new(1.0, 0);
        instant.sample(0.9, 0);
        assert_eq!(instant.hold_until, 0);
        instant.sample(0.2, 0);
        assert_close(instant.peak, 0.2, "zero hold -> immediate release");
    }
