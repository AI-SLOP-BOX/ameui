use ame_ui::{app::Viewport, lang::compile, testing::UiTestHarness};

const COUNTER: &str = r#"
app Counter {
  window { title: "Counter" size: 640, 480 min_size: 320, 240 }
  state count: Int = 0;
  view { VStack(spacing: 8) { Text("Count: {count}") Button("Add", action: increment) } }
  action increment { count = count + 1; }
}
"#;

const ADAPTIVE_GRID: &str = r#"
app AdaptiveGridMetrics {
  window { title: "Adaptive grid metrics" size: 900, 420 min_size: 320, 240 }
  view {
    AdaptiveGrid(min_item_width: 120, max_columns: 4, spacing: 12, max_item_width: 160) {
      Card { Text("One") }
      Card { Text("Two") }
      Card { Text("Three") }
      Card { Text("Four") }
      Card { Text("Five") }
    }
  }
}
"#;

const BALANCED_TRANSPORT: &str = r#"
app BalancedTransport {
  window { title: "Balanced transport" size: 1280, 800 min_size: 320, 240 }
  view { HStack(spacing: 0) { Spacer Text("Play") Spacer } }
}
"#;

const STABLE_NAV_SELECTION: &str = r#"
app StableNavigationSelection {
  window { title: "Stable navigation selection" size: 480, 300 min_size: 320, 240 }
  bind page: String = "Other";
  view {
    VStack(spacing: 4) {
      Button("Select Library", action: select_library)
      NavigationItem("Library", width: 240, selected: page == "Library", group: "primary", key: "library", action: show_library) {
        Text("⌂")
      }
    }
  }
  action select_library { page = "Library"; }
  action show_library;
}
"#;

const OVERFLOW_ASSERTION: &str = r#"
app OverflowAssertion {
  window { title: "Overflow assertion" size: 480, 300 min_size: 320, 240 }
  view {
    VStack(spacing: 4) {
      NavigationItem("Library", width: 240, selected: false, group: "primary", key: "library", action: show_library) {
        Text("⌂").frame(width: 280, height: 20)
      }
      NavigationItem("Safe", width: 240, selected: false, group: "primary", key: "safe", action: show_library) {
        Text("⌂")
      }
    }
  }
  action show_library;
}
"#;

const PAINT_CLIP_ASSERTION: &str = r#"
app PaintClipAssertion {
  window { title: "Paint clip assertion" size: 480, 300 min_size: 320, 240 }
  view {
    VStack(spacing: 8) {
      ScrollView(80) {
        VStack(spacing: 0) {
          Spacer.frame(height: 300)
          Text("Clipped")
        }
      }
      Text("Safe")
    }
  }
}
"#;

const ANIMATED_PANEL: &str = r#"
app AnimatedPanel {
  window { title: "Animated panel" size: 640, 360 min_size: 320, 240 }
  bind panel_offset: Int = -240;
  view {
    VStack(spacing: 8) {
      Button("Reveal", action: reveal)
      ZStack {
        Text("Base")
        Positioned(left: panel_offset, top: 0, width: 200, height: 240) {
          Text("Panel")
        }.animate(duration_ms: 240, easing: ease_out_cubic)
      }
    }
  }
  action reveal { panel_offset = 0; }
}
"#;

const OVERLAP_ANIMATION: &str = r#"
app OverlapAnimation {
  window { title: "Overlap animation" size: 640, 360 min_size: 320, 240 }
  bind panel_offset: Int = 240;
  view {
    VStack(spacing: 8) {
      Button("Reveal", action: reveal)
      HStack(spacing: 0) {
        Button("Base", action: stay).frame(width: 100, height: 100)
        Offset(x: panel_offset, y: 0) {
          Button("Panel", action: stay).frame(width: 100, height: 100)
        }.animate(duration_ms: 240, easing: linear)
      }
    }
  }
  action reveal { panel_offset = -50; }
  action stay;
}
"#;

const ANIMATED_OFFSET: &str = r#"
app AnimatedOffset {
  window { title: "Animated offset" size: 640, 360 min_size: 320, 240 }
  bind offset_x: Int = 0;
  view {
    VStack(spacing: 8) {
      Button("Move", action: move_item)
      Offset(x: offset_x, y: 12) {
        Text("Shifted").frame(width: 120, height: 32)
      }.animate(duration_ms: 200, easing: linear)
      Text("Flow anchor").frame(width: 120, height: 24)
    }
  }
  action move_item { offset_x = 100; }
}
"#;

const ANIMATED_SCALE: &str = r#"
app AnimatedScale {
  window { title: "Animated scale" size: 480, 320 min_size: 320, 240 }
  bind scale_factor: Float = 1.0;
  view {
    Card { Text("Scale probe") }
      .frame(width: 220, height: 72)
      .scale(scale_factor)
      .animate(preset: hover)
  }
  action enlarge { scale_factor = 1.25; }
}
"#;

const ANIMATED_VISIBILITY: &str = r#"
app HoverControls {
  window { title: "Hover controls" size: 640, 360 min_size: 320, 240 }
  bind controls_visible: Bool = false;
  view {
    VStack(spacing: 8) {
      Button("Reveal", action: reveal_controls)
      Button("Playback controls", action: reveal_controls)
        .frame(width: 220, height: 48)
        .animated_visibility(visible: controls_visible, duration_ms: 240, easing: linear, slide_y: 12)
    }
  }
  action reveal_controls { controls_visible = true; }
}
"#;

const SCALE_OVERLAP: &str = r#"
app ScaleOverlap {
  window { title: "Scale overlap" size: 480, 320 min_size: 320, 240 }
  bind scale_factor: Float = 1.0;
  action noop;
  view {
    HStack(spacing: 0) {
      Button("Base", action: noop).frame(width: 100, height: 100)
      Button("Panel", action: noop).frame(width: 100, height: 100).scale(scale_factor).animate(preset: hover)
    }
  }
  action enlarge { scale_factor = 3.0; }
}
"#;

const TYPED_DROP_ZONE: &str = r#"
app TypedDropZone {
  window { title: "Drop zone" size: 640, 480 min_size: 320, 240 }
  action import_image;
  view {
    DropTarget(action: import_image, accepts: [Image, Video], preview: highlight) {
      Text("Drop media")
    }
  }
}
"#;

const FOCUS_PANEL: &str = r#"
app FocusPanel {
  window { title: "Focus panel" size: 640, 360 min_size: 320, 240 }
  state panel_x: Int = -220;
  view {
    VStack(spacing: 8) {
      Button("Focus panel", action: reveal).on_focus(enter: reveal, exit: conceal)
      ZStack {
        Card { Text("Background") }.frame(width: 240, height: 160)
        Positioned(left: panel_x, top: 0, width: 200, height: 160) {
          Text("Panel")
        }.animate(duration_ms: 240, easing: ease_out_cubic)
      }
    }
  }
  action reveal { panel_x = 0; }
  action conceal { panel_x = -220; }
}
"#;

const DOCK_SPACE: &str = r#"
app DockSpaceSample {
  window { title: "Docking" size: 720, 480 min_size: 400, 280 }
  state workspace: String = "{\"version\":1,\"root\":{\"type\":\"tabs\",\"id\":\"main\",\"panels\":[\"scene\",\"inspector\"],\"active\":\"scene\"}}";
  action workspace_changed {}
  view {
    DockSpace(layout: workspace, action: workspace_changed) {
      DockPanel("scene", "Scene") { Text("Scene content") }
      DockPanel("inspector", "Inspector") { Text("Inspector content") }
    }
  }
}
"#;

const SPLIT_DOCK_SPACE: &str = r#"
app SplitDockSpaceSample {
  window { title: "Docking" size: 720, 480 min_size: 400, 280 }
  state workspace: String = "{\"version\":1,\"root\":{\"type\":\"split\",\"id\":\"root\",\"axis\":\"horizontal\",\"ratio\":0.5,\"first\":{\"type\":\"tabs\",\"id\":\"scene_tabs\",\"panels\":[\"scene\"],\"active\":\"scene\"},\"second\":{\"type\":\"tabs\",\"id\":\"inspector_tabs\",\"panels\":[\"inspector\"],\"active\":\"inspector\"}}}";
  action workspace_changed {}
  view {
    DockSpace(layout: workspace, action: workspace_changed) {
      DockPanel("scene", "Scene") { Text("Scene content") }
      DockPanel("inspector", "Inspector") { Text("Inspector content") }
    }
  }
}
"#;

const INLINE_DOCK_SPACE: &str = r#"
app InlineDockSpaceSample {
  window { title: "Docking" size: 720, 480 min_size: 400, 280 }
  state workspace: String = "";
  action workspace_changed {}
  view {
    DockSpace(layout: workspace, action: workspace_changed, initial: DockSplit(id: "root", axis: horizontal, ratio: 0.64) {
      DockTabs(id: "scene_tabs", active: "scene") { DockTab("scene") }
      DockTabs(id: "inspector_tabs", active: "inspector") { DockTab("inspector") }
    }) {
      DockPanel("scene", "Scene") { Text("Scene content") }
      DockPanel("inspector", "Inspector") { Text("Inspector content") }
    }
  }
}
"#;


#[path = "disabled/headless_measure/grp01.rs"]
mod grp01;
#[path = "disabled/headless_measure/grp02.rs"]
mod grp02;
#[path = "disabled/headless_measure/grp03.rs"]
mod grp03;
#[path = "disabled/headless_measure/grp04.rs"]
mod grp04;
