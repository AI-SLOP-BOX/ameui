use super::*;
use crate::view::{LottieSpec as SpecAlias, ViewKind};
use crate::widgets::draw_pipeline::media_dispatch::{MediaAdapter, declarative_media_adapters};

fn compile_view(source: &str) -> crate::view::ViewTree {
    crate::lang::compile("media_probe.ame", source)
        .expect("compiles")
        .view_tree()
        .expect("view tree builds")
}

#[test]
fn ame_lottie_lowers_to_lottie_kind() {
    let tree = compile_view(
        r##"
app LottieProbe {
  window { title: "Lottie" size: 480, 320 min_size: 320, 240 }
  view {
Lottie(preset: bounce, progress: 0.5) {
  Text("Bouncing dot")
}
  }
}
"##,
    );
    tree.validate().expect("tree validates");
    let ViewKind::Lottie { spec } = &tree.root.kind else {
        panic!("expected Lottie kind, got {:?}", tree.root.kind);
    };
    assert_eq!(spec.progress, 0.5);
    assert!(spec.document.contains("\"w\": 100"), "{}", spec.document);
    assert_eq!(tree.root.children.len(), 1);
    assert_eq!(
        declarative_media_adapters(&tree),
        vec![MediaAdapter::Lottie]
    );
}

#[test]
fn ame_inline_lottie_document_is_accepted() {
    let tree = compile_view(
        r##"
app InlineLottie {
  window { title: "Inline" size: 320, 240 min_size: 320, 240 }
  view {
Lottie(document: "{\"fr\":30,\"ip\":0,\"op\":10,\"w\":40,\"h\":40,\"layers\":[]}", frame: 3) {
  Text("Inline")
}
  }
}
"##,
    );
    tree.validate().expect("tree validates");
    let ViewKind::Lottie { spec } = &tree.root.kind else {
        panic!("expected Lottie kind, got {:?}", tree.root.kind);
    };
    assert_eq!(spec.frame, Some(3.0));
    assert!(spec.document.contains("\"w\":40"));
}

#[test]
fn ame_level_meter_lowers_to_level_meter_kind() {
    let tree = compile_view(
        r##"
app MeterProbe {
  window { title: "Meter" size: 480, 320 min_size: 320, 240 }
  view {
LevelMeter(channels: 2, orientation: horizontal, ticks: 5, levels: "0.4 0.8", now: 100) {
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
    assert_eq!(spec.channels, 2);
    assert_eq!(spec.orientation, MeterOrientation::Horizontal);
    assert_eq!(spec.levels, vec![0.4, 0.8]);
    assert_eq!(spec.now, Some(100));
    assert_eq!(tree.root.children.len(), 1);
    assert_eq!(
        declarative_media_adapters(&tree),
        vec![MediaAdapter::LevelMeter]
    );
}

#[test]
fn aliases_and_frame_are_accepted() {
    let tree = compile_view(
        r##"
app AliasProbe {
  window { title: "Alias" size: 480, 320 min_size: 320, 240 }
  view {
HStack(spacing: 8) {
  LottieView(preset: pulse, frame: 4) { Text("Pulse") }
  Meter(channels: 1) { Text("Mono") }
}
  }
}
"##,
    );
    let ViewKind::Lottie { spec } = &tree.root.children[0].kind else {
        panic!("expected Lottie kind, got {:?}", tree.root.children[0].kind);
    };
    assert_eq!(spec.frame, Some(4.0));
    let alias: SpecAlias = spec.clone();
    assert_eq!(alias.frame, Some(4.0));
    assert!(matches!(
        tree.root.children[1].kind,
        ViewKind::LevelMeter { .. }
    ));
}

#[test]
fn invalid_media_declarations_are_rejected() {
    let result = crate::lang::compile(
        "bad_media.ame",
        r##"
app BadMedia {
  window { title: "Bad" size: 200, 200 }
  view { Lottie(preset: missing) { Text("x") } }
}
"##,
    );
    assert!(result.is_err(), "unknown preset must fail compilation");
    let result = crate::lang::compile(
        "bad_meter.ame",
        r##"
app BadMeter {
  window { title: "Bad" size: 200, 200 }
  view { LevelMeter(channels: 2, levels: "0.1 0.2 0.3") { Text("x") } }
}
"##,
    );
    assert!(result.is_err(), "too many levels must fail compilation");
}

#[test]
fn ame_level_meter_accepts_live_source() {
    let tree = compile_view(
        r##"
app LiveMeterProbe {
  window { title: "Live Meter" size: 480, 320 min_size: 320, 240 }
  view {
LevelMeter(channels: 2, source: live) {
  Text("Live")
}
  }
}
"##,
    );
    tree.validate().expect("tree validates");
    let ViewKind::LevelMeter { spec } = &tree.root.kind else {
        panic!("expected LevelMeter kind, got {:?}", tree.root.kind);
    };
    assert_eq!(spec.source, crate::view::MeterSource::Live);
    assert_eq!(spec.channels, 2);
}
