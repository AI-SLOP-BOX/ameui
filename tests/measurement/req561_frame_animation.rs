//! REQ-561 measurement pin: the pure animation utilities are now sampled by a
//! real, caller-supplied frame clock, and the painted text / transform values
//! actually move from frame to frame.
//!
//! Nothing here renders to a GPU surface. Instead it asserts the data a paint
//! pass would consume: `RollFrame::value_text` (the painted number), the press
//! transform scale, and the scroll-driven property value. A bridge that
//! ignored the clock, or that returned a constant/stub, fails these pins.

use std::collections::HashSet;

use ame_ui::animated_text::NumberRoll;
use ame_ui::frame_animation_bridge::{
    AnimationSpec, FrameClock, SampledValue, SampledValues, sample_animations,
};
use ame_ui::micro_interaction::{PressEasing, PressScale};
use ame_ui::scroll_driven::{DrivenEasing, DrivenValue, ScrollProgress};

const DURATION_MS: u64 = 120;
const STEP_MS: i64 = 40;

/// Four frames at t = 0 / 40 / 80 / 120 ms over a 120 ms animation window.
fn clocks() -> Vec<FrameClock> {
    (0..4).map(|i| FrameClock::at(i * STEP_MS)).collect()
}

fn roll_spec() -> AnimationSpec {
    AnimationSpec::NumberRoll {
        roll: NumberRoll::new(12.0, 87.0, DURATION_MS),
        start_ms: 0,
    }
}

fn press_spec() -> AnimationSpec {
    AnimationSpec::PressScale {
        scale: PressScale::with_easing(0.97, PressEasing::Smoothstep),
        start_ms: 0,
        duration_ms: DURATION_MS,
    }
}

fn scroll_spec() -> AnimationSpec {
    AnimationSpec::ScrollProgress {
        progress: ScrollProgress::new(0.0, 200.0),
        value: DrivenValue::with_easing(64.0, 24.0, DrivenEasing::Linear),
        start_ms: 0,
        duration_ms: DURATION_MS,
    }
}

fn samples_at(clock: FrameClock, specs: &[AnimationSpec]) -> SampledValues {
    sample_animations(clock, specs)
}

fn roll(values: &SampledValues) -> (f64, f32, Vec<f32>) {
    let frame = values
        .roll_frame()
        .expect("number-roll spec should produce a roll frame");
    let wheel_offsets = frame
        .wheels
        .iter()
        .filter(|wheel| wheel.changes())
        .map(|wheel| wheel.offset)
        .collect();
    (frame.value, frame.progress, wheel_offsets)
}

fn press(values: &SampledValues) -> (f32, f32) {
    match &values.samples[0] {
        SampledValue::Press { scale, progress } => (*scale, *progress),
        other => panic!("expected press sample, got {other:?}"),
    }
}

fn scroll(values: &SampledValues) -> (f32, f32, f32) {
    match &values.samples[0] {
        SampledValue::Scroll {
            offset,
            progress,
            value,
        } => (*offset, *progress, *value),
        other => panic!("expected scroll sample, got {other:?}"),
    }
}

/// PIN (REQ-561): the painted roll text changes every frame and the numeric
/// value / digit-wheel slides advance monotonically. A paint pass that ignored
/// the frame clock would repeat the same text on all four frames.
#[test]
fn req561_roll_painted_text_changes_across_frames() {
    let specs = [roll_spec()];
    let frames: Vec<_> = clocks()
        .into_iter()
        .map(|c| samples_at(c, &specs))
        .collect();

    let texts: Vec<&str> = frames
        .iter()
        .map(|frame| frame.roll_text().expect("roll text"))
        .collect();
    assert_eq!(
        texts,
        vec!["12.0", "37.0", "62.0", "87.0"],
        "painted text must advance with the sampled frame"
    );
    let distinct: HashSet<_> = texts.iter().collect();
    assert_eq!(
        distinct.len(),
        frames.len(),
        "every sampled frame must paint distinct text: {texts:?}"
    );
    for text in &texts {
        assert_eq!(text.len(), 4, "tabular width stays fixed: {texts:?}");
    }

    let samples: Vec<_> = frames.iter().map(roll).collect();
    let values: Vec<f64> = samples.iter().map(|s| s.0).collect();
    let progresses: Vec<f32> = samples.iter().map(|s| s.1).collect();
    assert!(
        values.windows(2).all(|w| w[0] < w[1]),
        "roll value must grow monotonically: {values:?}"
    );
    assert!(
        progresses.windows(2).all(|w| w[0] < w[1]),
        "roll progress must grow monotonically: {progresses:?}"
    );
    assert_eq!(progresses[0], 0.0);
    assert_eq!(progresses[3], 1.0);

    // At least one digit column actually rolls, and its slide advances with
    // the clock (0.0 -> 1.0 across the window).
    let first_wheel: Vec<f32> = samples
        .iter()
        .map(|s| {
            *s.2.first()
                .expect("12.0 -> 87.0 has changing digit columns")
        })
        .collect();
    assert!(
        first_wheel.windows(2).all(|w| w[0] < w[1]),
        "painted digit-wheel slide must advance: {first_wheel:?}"
    );
    assert_eq!(first_wheel[0], 0.0);
    assert_eq!(first_wheel[3], 1.0);
}

/// PIN (REQ-561): the press transform scale is clock-driven too — it sinks
/// monotonically from the identity 1.0 to the configured 0.97 and saturates
/// outside the window instead of sticking at one value.
#[test]
fn req561_press_transform_scale_changes_across_frames() {
    let specs = [press_spec()];
    let frames: Vec<_> = clocks()
        .into_iter()
        .map(|c| samples_at(c, &specs))
        .collect();
    let samples: Vec<_> = frames.iter().map(press).collect();
    let scales: Vec<f32> = samples.iter().map(|s| s.0).collect();
    let progresses: Vec<f32> = samples.iter().map(|s| s.1).collect();

    assert_eq!(scales[0], 1.0, "idle frame is unscaled");
    assert_eq!(scales[3], 0.97, "last frame reaches min_scale");
    assert!(
        scales.windows(2).all(|w| w[0] > w[1]),
        "press scale must shrink monotonically: {scales:?}"
    );
    assert!(
        progresses.windows(2).all(|w| w[0] < w[1]),
        "press progress must advance: {progresses:?}"
    );

    assert_eq!(
        samples_at(FrameClock::at(-40), &specs).press_scale(),
        Some(1.0)
    );
    assert_eq!(
        samples_at(FrameClock::at(999), &specs).press_scale(),
        Some(0.97)
    );
}

/// PIN (REQ-561): scroll-driven values are swept by the same clock. The
/// sampled offset walks 0 -> 200 px, normalized progress walks 0 -> 1, and the
/// driven header height shrinks 64 -> 24 monotonically.
#[test]
fn req561_scroll_driven_value_changes_across_frames() {
    let specs = [scroll_spec()];
    let frames: Vec<_> = clocks()
        .into_iter()
        .map(|c| samples_at(c, &specs))
        .collect();
    let samples: Vec<_> = frames.iter().map(scroll).collect();
    let offsets: Vec<f32> = samples.iter().map(|s| s.0).collect();
    let progresses: Vec<f32> = samples.iter().map(|s| s.1).collect();
    let values: Vec<f32> = samples.iter().map(|s| s.2).collect();

    assert_eq!(offsets[0], 0.0);
    assert_eq!(offsets[3], 200.0);
    assert!(
        offsets.windows(2).all(|w| w[0] < w[1]),
        "scroll offset must sweep monotonically: {offsets:?}"
    );
    assert!(
        progresses.windows(2).all(|w| w[0] < w[1]),
        "scroll progress must grow monotonically: {progresses:?}"
    );
    assert_eq!(progresses[3], 1.0);
    assert_eq!(values[0], 64.0);
    assert_eq!(values[3], 24.0);
    assert!(
        values.windows(2).all(|w| w[0] > w[1]),
        "driven value must shrink monotonically: {values:?}"
    );
}

/// PIN (REQ-561): all three utilities compose in one `sample_animations` call.
/// Identical clock + specs gives identical values (determinism), while moving
/// ONLY the clock moves every painted value (no stub / no wall-clock read).
#[test]
fn req561_combined_sampling_is_driven_by_the_clock() {
    let specs = [roll_spec(), press_spec(), scroll_spec()];
    let early = samples_at(FrameClock::at(0), &specs);
    let early_again = samples_at(FrameClock::at(0), &specs);
    assert_eq!(early, early_again, "sampling must be deterministic");
    assert_eq!(early.len(), 3, "one sample per spec, in caller order");

    let later = samples_at(FrameClock::at(STEP_MS), &specs);
    assert_ne!(early, later, "advancing the clock must change the frame");
    assert!(early.roll_value().unwrap() < later.roll_value().unwrap());
    assert!(early.press_scale().unwrap() > later.press_scale().unwrap());
    assert!(early.scroll_value().unwrap() > later.scroll_value().unwrap());

    // The painted text set across all sampled frames proves the text really
    // differs from frame to frame, not just the internal progress scalar.
    let texts: Vec<String> = clocks()
        .into_iter()
        .map(|clock| samples_at(clock, &specs).roll_text().unwrap().to_owned())
        .collect();
    assert_eq!(texts.iter().collect::<HashSet<_>>().len(), 4, "{texts:?}");
}

/// PIN (REQ-561): the clock is caller-supplied — advancing it is saturating and
/// extreme timestamps still yield finite, settled painted values.
#[test]
fn req561_frame_clock_is_caller_supplied_and_saturating() {
    let mut clock = FrameClock::new(-20);
    assert_eq!(clock.now_ms(), -20);
    assert_eq!(clock.advance(50), 30);
    assert_eq!(clock.advanced(40).now_ms(), 70);
    assert_eq!(FrameClock::at(i64::MAX).advanced(1).now_ms(), i64::MAX);
    assert_eq!(FrameClock::at(i64::MIN).advanced(-1).now_ms(), i64::MIN);

    let specs = [roll_spec(), press_spec(), scroll_spec()];
    let settled = samples_at(FrameClock::at(i64::MAX), &specs);
    assert!(
        settled
            .samples
            .iter()
            .all(|sample| sample.painted_number().is_finite()),
        "extreme timestamps cannot poison painted values"
    );
    assert_eq!(settled.roll_value(), Some(87.0));
    assert_eq!(settled.press_scale(), Some(0.97));
    assert_eq!(settled.scroll_value(), Some(24.0));
}

/// PIN (REQ-561): degenerate specs (instant roll, non-finite / zero-window
/// press, zero-length scroll range) stay finite and pinned to their rest or
/// target value rather than producing NaN or a bogus animation.
#[test]
fn req561_degenerate_specs_stay_finite() {
    let specs = [
        AnimationSpec::NumberRoll {
            roll: NumberRoll::instant(3.0, 9.0),
            start_ms: 0,
        },
        AnimationSpec::PressScale {
            scale: PressScale::new(f32::NAN),
            start_ms: 0,
            duration_ms: 0,
        },
        AnimationSpec::ScrollProgress {
            progress: ScrollProgress::new(5.0, 5.0),
            value: DrivenValue::new(64.0, 24.0),
            start_ms: 0,
            duration_ms: 0,
        },
    ];
    let values = samples_at(FrameClock::zero(), &specs);
    assert!(
        values
            .samples
            .iter()
            .all(|sample| sample.painted_number().is_finite())
    );
    assert_eq!(values.roll_value(), Some(9.0));
    assert_eq!(values.press_scale(), Some(1.0));
    assert_eq!(values.scroll_value(), Some(64.0));
}
