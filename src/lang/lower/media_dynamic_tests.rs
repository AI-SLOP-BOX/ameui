//! REQ-539 integration tests: declarative media arguments driven by live
//! `.ame` bindings. Kept in their own file so `media.rs` stays small.

use crate::lang::Value;
use crate::view::ViewKind;

fn compile_view(source: &str) -> crate::view::ViewTree {
    crate::lang::compile("media_dynamic.ame", source)
        .expect("compiles")
        .view_tree()
        .expect("view tree builds")
}

#[test]
fn bound_lottie_progress_lowers_and_resolves() {
    let tree = compile_view(
        r##"
app LottieBind {
  window { title: "Lottie bind" size: 320, 240 min_size: 320, 240 }
  bind playhead: Float = 0.25;
  view {
    Lottie(preset: bounce, progress: playhead) { Text("Live") }
  }
}
"##,
    );
    tree.validate().expect("tree validates");
    let ViewKind::Lottie { spec } = &tree.root.kind else {
        panic!("expected Lottie kind, got {:?}", tree.root.kind);
    };
    assert_eq!(spec.progress, 0.25, "binding value baked at build time");
    assert_eq!(spec.progress_binding.as_deref(), Some("playhead"));
    let live = spec.resolve_dynamic(&|name| {
        if name == "playhead" { Some(0.9) } else { None }
    });
    assert_eq!(live.progress, 0.9, "live value must drive the frame");
    live.validate().expect("resolved spec validates");
}

#[test]
fn bound_lottie_frame_lowers_and_resolves() {
    let tree = compile_view(
        r##"
app LottieFrameBind {
  window { title: "Frame bind" size: 320, 240 min_size: 320, 240 }
  bind frame_no: Int = 4;
  view { Lottie(preset: pulse, frame: frame_no) { Text("Frame") } }
}
"##,
    );
    let ViewKind::Lottie { spec } = &tree.root.kind else {
        panic!("expected Lottie kind, got {:?}", tree.root.kind);
    };
    assert_eq!(spec.frame, Some(4.0));
    assert_eq!(spec.frame_binding.as_deref(), Some("frame_no"));
    let live = spec.resolve_dynamic(&|name| {
        if name == "frame_no" { Some(9.0) } else { None }
    });
    assert_eq!(live.frame, Some(9.0));
}

#[test]
fn bound_level_meter_levels_and_now_lower_and_resolve() {
    let tree = compile_view(
        r##"
app MeterBind {
  window { title: "Meter bind" size: 320, 240 min_size: 320, 240 }
  bind meter_levels: String = "0.2 0.6";
  bind clock: Int = 120;
  view {
    LevelMeter(channels: 2, orientation: horizontal, levels: meter_levels, now: clock) {
      Text("Stereo")
    }
  }
}
"##,
    );
    tree.validate().expect("tree validates");
    let ViewKind::LevelMeter { spec } = &tree.root.kind else {
        panic!("expected LevelMeter kind, got {:?}", tree.root.kind);
    };
    assert_eq!(spec.levels, vec![0.2, 0.6]);
    assert_eq!(spec.now, Some(120));
    assert_eq!(spec.levels_binding.as_deref(), Some("meter_levels"));
    assert_eq!(spec.now_binding.as_deref(), Some("clock"));

    let live = spec.resolve_dynamic(&|name| match name {
        "meter_levels.0" => Some(0.75),
        "meter_levels.1" => Some(0.95),
        "clock" => Some(300.0),
        _ => None,
    });
    assert_eq!(live.levels, vec![0.75, 0.95], "per-channel live levels");
    assert_eq!(live.now, Some(300), "live clock drives peak hold");
    live.validate().expect("resolved spec validates");
}

#[test]
fn bound_media_values_follow_host_binding_updates() {
    let mut runtime = crate::lang::compile(
        "live_media.ame",
        r##"
app LiveMedia {
  window { title: "Live media" size: 320, 240 min_size: 320, 240 }
  bind playhead: Float = 0.2;
  bind meter_levels: String = "0.1 0.3";
  bind clock: Int = 50;
  view {
    VStack(spacing: 4) {
      Lottie(preset: bounce, progress: playhead) { Text("anim") }
      LevelMeter(channels: 2, levels: meter_levels, now: clock) { Text("meter") }
    }
  }
}
"##,
    )
    .expect("compiles");
    let before = runtime.view_tree().expect("initial tree");
    let ViewKind::Lottie { spec } = &before.root.children[0].kind else {
        panic!(
            "expected Lottie kind, got {:?}",
            before.root.children[0].kind
        );
    };
    assert_eq!(spec.progress, 0.2);
    let ViewKind::LevelMeter { spec: meter } = &before.root.children[1].kind else {
        panic!(
            "expected LevelMeter kind, got {:?}",
            before.root.children[1].kind
        );
    };
    assert_eq!(meter.now, Some(50));

    runtime
        .set_binding("playhead", Value::Float(0.85))
        .expect("update progress");
    runtime
        .set_binding("meter_levels", Value::String("0.7 0.9".to_owned()))
        .expect("update levels");
    runtime
        .set_binding("clock", Value::Int(275))
        .expect("update clock");
    let after = runtime.view_tree().expect("rebuilt tree");
    let ViewKind::Lottie { spec } = &after.root.children[0].kind else {
        panic!(
            "expected Lottie kind, got {:?}",
            after.root.children[0].kind
        );
    };
    assert_eq!(spec.progress, 0.85, "live value flows into rebuilt spec");
    let ViewKind::LevelMeter { spec: meter } = &after.root.children[1].kind else {
        panic!(
            "expected LevelMeter kind, got {:?}",
            after.root.children[1].kind
        );
    };
    assert_eq!(meter.levels, vec![0.7, 0.9]);
    assert_eq!(meter.now, Some(275));
}

#[test]
fn invalid_binding_types_are_rejected() {
    // A String binding cannot drive a numeric progress argument.
    let result = crate::lang::compile(
        "bad_media_bind.ame",
        r##"
app BadMediaBind {
  window { title: "Bad" size: 200, 200 min_size: 200, 200 }
  bind playhead: String = "0.5";
  view { Lottie(preset: bounce, progress: playhead) { Text("x") } }
}
"##,
    );
    assert!(result.is_err(), "String binding must not satisfy progress");
    // A Bool binding cannot drive `levels`.
    let result = crate::lang::compile(
        "bad_levels_bind.ame",
        r##"
app BadLevelsBind {
  window { title: "Bad" size: 200, 200 min_size: 200, 200 }
  bind level: Bool = true;
  view { LevelMeter(channels: 1, levels: level) { Text("x") } }
}
"##,
    );
    assert!(result.is_err(), "Bool binding must not satisfy levels");
}
