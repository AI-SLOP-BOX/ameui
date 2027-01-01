use super::*;

fn close(actual: f32, expected: f32, what: &str) {
    assert!(
        (actual - expected).abs() <= 1e-6,
        "{what}: expected {expected}, got {actual}"
    );
}

/// Composition used by the interpolation and clamping pins: every tracked
/// property moves linearly from frame 0 to frame 10.
fn sample_json() -> &'static str {
    r#"{
        "v": "5.7.4", "fr": 30, "ip": 0, "op": 10, "w": 200, "h": 100,
        "layers": [{
            "ty": 4, "nm": "box", "ip": 0, "op": 10,
            "ks": {
                "p": {"a": 1, "k": [
                    {"t": 0, "s": [0, 0, 0]},
                    {"t": 10, "s": [100, 200, 0]}
                ]},
                "o": {"a": 1, "k": [
                    {"t": 0, "s": [0]},
                    {"t": 10, "s": [100]}
                ]},
                "s": {"a": 1, "k": [
                    {"t": 0, "s": [50, 50, 100]},
                    {"t": 10, "s": [150, 250, 100]}
                ]}
            },
            "shapes": [
                {"ty": "rc"},
                {"ty": "fl", "c": {"a": 1, "k": [
                    {"t": 0, "s": [1, 0, 0, 1]},
                    {"t": 10, "s": [0, 0, 1, 1]}
                ]}}
            ]
        }]
    }"#
}

#[test]
fn duplicate_keyframes_resolve_to_later_value() {
    let track = Track::new(vec![
        Keyframe::new(0.0, 0.0f32),
        Keyframe::new(5.0, 1.0),
        Keyframe::new(5.0, 2.0),
        Keyframe::new(10.0, 3.0),
    ]);
    assert_eq!(track.sample(5.0), 2.0);
    assert_eq!(track.sample(0.0), 0.0);
    assert_eq!(track.sample(10.0), 3.0);
}

/// PIN (REQ-439): two different frames must yield *different interpolated
/// values*, with exact linear midpoints, and a third frame distinct again.
/// A nearest-keyframe or constant stub cannot produce these numbers.
#[test]
fn interpolation_yields_distinct_values_at_different_frames() {
    let view = LottieView::from_json(sample_json()).expect("sample parses");
    let start = view.frame_at(0.0);
    let mid = view.frame_at(5.0);
    let end = view.frame_at(10.0);

    assert_eq!(start.layers.len(), 1);
    assert_eq!(mid.layers.len(), 1);
    assert_eq!(end.layers.len(), 1);
    let (a, m, b) = (&start.layers[0], &mid.layers[0], &end.layers[0]);

    // The three sampled frames are genuinely different states.
    assert_ne!(a, m, "frame 0 and frame 5 must differ");
    assert_ne!(m, b, "frame 5 and frame 10 must differ");
    assert_ne!(a, b, "endpoints must differ");

    // Transform interpolates linearly, on both position components,
    // opacity and both scale components.
    close(m.transform.position.x, 50.0, "mid position x");
    close(m.transform.position.y, 100.0, "mid position y");
    close(m.transform.opacity, 50.0, "mid opacity");
    close(m.transform.scale.x, 100.0, "mid scale x");
    close(m.transform.scale.y, 150.0, "mid scale y");

    // Endpoints are exact, not reconstructed.
    assert_eq!(a.transform.position, Vec2::new(0.0, 0.0));
    assert_eq!(b.transform.position, Vec2::new(100.0, 200.0));
    close(a.transform.opacity, 0.0, "start opacity");
    close(b.transform.opacity, 100.0, "end opacity");
    assert_eq!(a.transform.scale, Vec2::new(50.0, 50.0));
    assert_eq!(b.transform.scale, Vec2::new(150.0, 250.0));

    // Colour interpolates too (red -> blue through purple).
    let color = m.color.expect("fill colour present");
    close(color.r, 0.5, "mid red");
    close(color.g, 0.0, "mid green");
    close(color.b, 0.5, "mid blue");
    close(color.a, 1.0, "mid alpha");
    assert_eq!(a.shape.as_deref(), Some("rc"));
}

/// PIN (REQ-439): frames outside the composition range clamp to the exact
/// endpoint frames (including the reported time and evaluated layers).
/// Extrapolation, empty frames or a shifted window all fail this.
#[test]
fn out_of_range_frames_clamp_to_endpoints() {
    let view = LottieView::from_json(sample_json()).expect("sample parses");
    let start = view.frame_at(0.0);
    let end = view.frame_at(10.0);

    let before = view.frame_at(-1000.0);
    let after = view.frame_at(9999.0);
    assert_eq!(before, start, "negative frames clamp to the in-point");
    assert_eq!(after, end, "past-end frames clamp to the out-point");
    close(before.time, 0.0, "clamped start time");
    close(after.time, 10.0, "clamped end time");

    // NaN degrades to the in-point rather than poisoning the frame.
    assert_eq!(view.frame_at(f32::NAN), start);
}

/// Static properties hold their value at every frame; metadata is kept.
#[test]
fn static_properties_and_metadata_are_preserved() {
    let json = r#"{
        "fr": 24, "ip": 2, "op": 6, "w": 64, "h": 48,
        "layers": [{
            "ty": 4, "nm": "circle", "ip": 2, "op": 6,
            "ks": {
                "p": {"a": 0, "k": [10, 20, 0]},
                "o": {"a": 0, "k": 75},
                "s": {"a": 0, "k": [200, 200, 100]}
            },
            "shapes": [{"ty": "el"}]
        }]
    }"#;
    let view = LottieView::from_json(json).expect("static composition parses");
    assert_eq!(view.frame_rate(), 24.0);
    close(view.duration_frames(), 4.0, "duration in frames");
    close(view.duration_seconds(), 4.0 / 24.0, "duration in seconds");
    assert_eq!(view.size(), (64.0, 48.0));
    assert_eq!(view.layer_count(), 1);

    for frame in [2.0, 4.0, 6.0] {
        let sampled = view.frame_at(frame);
        assert_eq!(sampled.layers.len(), 1);
        let layer = &sampled.layers[0];
        assert_eq!(layer.name, "circle");
        assert_eq!(layer.shape.as_deref(), Some("el"));
        assert_eq!(layer.transform.position, Vec2::new(10.0, 20.0));
        close(layer.transform.opacity, 75.0, "constant opacity");
        assert_eq!(layer.transform.scale, Vec2::new(200.0, 200.0));
    }
}

/// Tracks sort unsorted keyframes and clamp to their own range.
#[test]
fn keyframes_are_sorted_and_track_clamps_to_its_own_range() {
    let track = Track::new(vec![
        Keyframe::new(20.0, 200.0),
        Keyframe::new(0.0, 0.0),
        Keyframe::new(10.0, 100.0),
    ]);
    assert_eq!(track.len(), 3);
    close(track.sample(-5.0), 0.0, "below first keyframe");
    close(track.sample(5.0), 50.0, "first bracket midpoint");
    close(track.sample(15.0), 150.0, "second bracket midpoint");
    close(track.sample(99.0), 200.0, "above last keyframe");
    assert!(Track::<f32>::new(vec![]).is_empty());
    close(
        Track::<f32>::new(vec![]).sample(3.0),
        0.0,
        "empty track default",
    );
}

/// Layers outside their own in/out window are skipped; malformed input is
/// reported rather than silently producing a bogus frame.
#[test]
fn layer_windows_and_invalid_documents() {
    let json = r#"{
        "ip": 0, "op": 10,
        "layers": [{
            "ty": 4, "nm": "late", "ip": 5, "op": 7,
            "ks": {"p": {"a": 0, "k": [1, 2, 0]}}
        }]
    }"#;
    let view = LottieView::from_json(json).expect("layered composition parses");
    assert!(
        view.frame_at(0.0).layers.is_empty(),
        "before layer in-point"
    );
    assert_eq!(view.frame_at(6.0).layers.len(), 1, "inside layer window");
    assert!(
        view.frame_at(10.0).layers.is_empty(),
        "after layer out-point"
    );

    assert_eq!(
        LottieView::from_json("not json").unwrap_err(),
        LottieError::MalformedJson
    );
    assert_eq!(
        LottieView::from_json(r#"{"fr":30,"ip":0,"op":1}"#).unwrap_err(),
        LottieError::MissingLayers
    );
}

/// A keyframe timestamp that overflows `f32` must be rejected, not turned
/// into an infinite frame that poisons track sampling.
#[test]
fn non_finite_keyframe_timestamp_is_rejected() {
    let json = r#"{
        "ip": 0, "op": 10,
        "layers": [{
            "ty": 4, "nm": "huge-frame", "ip": 0, "op": 10,
            "ks": {
                "p": {"a": 1, "k": [
                    {"t": 0, "s": [0, 0, 0]},
                    {"t": 1e40, "s": [10, 10, 0]}
                ]}
            }
        }]
    }"#;
    assert_eq!(
        LottieView::from_json(json).unwrap_err(),
        LottieError::NonFiniteValue("p")
    );
}

/// Numbers that are valid JSON `f64` but overflow `f32` must fall back to
/// finite defaults instead of poisoning parsed tracks with infinity.
#[test]
fn overflowing_f32_components_fall_back_to_defaults() {
    let json = r#"{
        "ip": 0, "op": 10,
        "layers": [{
            "ty": 4, "nm": "huge", "ip": 0, "op": 10,
            "ks": {
                "p": {"a": 0, "k": [1e40, -1e40, 0]},
                "o": {"a": 0, "k": 1e40},
                "s": {"a": 0, "k": [1e40, 50, 100]}
            }
        }]
    }"#;
    let view = LottieView::from_json(json).expect("huge numeric composition parses");
    let frame = view.frame_at(0.0);
    assert_eq!(frame.layers.len(), 1);
    let layer = &frame.layers[0];
    assert_eq!(layer.transform.position, Vec2::ZERO);
    close(layer.transform.opacity, 100.0, "default opacity fallback");
    assert_eq!(layer.transform.scale, Vec2::new(100.0, 50.0));
}
