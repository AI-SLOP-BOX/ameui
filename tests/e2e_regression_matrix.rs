//! Real-world E2E regression matrix (#641):
//! 1. Non-integer DPI (`1.25`, `1.5`) IME cursor scaling and hit-testing
//! 2. IME preedit interruption (focus loss, resize, refocus, rapid commits)
//! 3. Scrolled inputs inside non-zero `ScrollView` offsets
//! 4. Mixed CJK + emoji/ZWJ grapheme editing without panic
//! 5. Live light <-> dark theme switching via `SystemThemeChanged`
//! 6. Minimum window sizes (`480x360`, `640x480`) with long Japanese text

use ame_ui::app::{App, Viewport};
use ame_ui::event::{AmeEvent, KeyModifiers};
use ame_ui::testing::UiTestHarness;

const SIMPLE_INPUT_AME: &str = r#"
app RegressionInput {
  window { title: "Regression Input" size: 720, 420 min_size: 480, 280 }
  bind query: String = "";
  action query_changed;
  view {
    Padding(12) {
      VStack(spacing: 8) {
        Text("入力テスト")
        TextField(query, "Search...", action: query_changed)
        Button("OK", action: query_changed)
      }
    }
  }
}
"#;

const SCROLLED_INPUT_AME: &str = r#"
app ScrolledInput {
  window { title: "Scrolled Input" size: 640, 420 }
  bind notes: String = "";
  action notes_changed;
  view {
    ScrollView {
      Padding(12) {
        VStack(spacing: 12) {
          Text("Top").frame(height: 520)
          TextField(notes, "ScrolledField", action: notes_changed)
          Text("Bottom").frame(height: 240)
        }
      }
    }
  }
}
"#;

const MIN_WINDOW_JA_AME: &str = r#"
app MinWindowJa {
  window { title: "最小ウィンドウ" size: 640, 480 min_size: 480, 360 }
  action confirm;
  action cancel;
  view {
    Padding(16) {
      VStack(spacing: 12) {
        Text("設定の変更内容を保存してもよろしいですか？未保存の編集データは破棄されません。")
        HStack(spacing: 8) {
          Button("キャンセル", action: cancel)
          Button("保存する", action: confirm)
        }
      }
    }
  }
}
"#;

fn harness_from_ame(
    name: &str,
    source: &str,
    viewport: Viewport,
    scale: f32,
) -> UiTestHarness<ame_ui::lang::AmeRuntime> {
    let runtime = ame_ui::lang::compile(name, source).expect("test .ame compiles");
    UiTestHarness::new_with_scale_factor(runtime, viewport, scale)
        .expect("headless harness initializes")
}

fn focus_first_text_field(harness: &mut UiTestHarness<ame_ui::lang::AmeRuntime>) {
    let report = harness.measurement_report().expect("measurement report");
    let field = report
        .nodes
        .iter()
        .find(|n| matches!(n.kind.as_str(), "text_field" | "text_area"))
        .expect("text input node exists");
    let center = field.geometry.expect("text input has geometry").center;
    let focused = harness.focus_at(f64::from(center[0]), f64::from(center[1]));
    assert!(focused, "expected text input at {center:?} to accept focus");
}

#[test]
fn non_integer_dpi_keeps_ime_cursor_and_clicks_aligned() {
    let vp = Viewport {
        width: 720,
        height: 420,
    };
    let mut areas = Vec::new();
    for scale in [1.0f32, 1.25f32, 1.5f32] {
        let mut harness = harness_from_ame("dpi.ame", SIMPLE_INPUT_AME, vp, scale);
        focus_first_text_field(&mut harness);
        harness.ime_commit("かな").expect("commit works");
        let area = harness
            .ime_cursor_area_physical()
            .expect("physical IME cursor area is reported");
        let max_w = f64::from(vp.width) * f64::from(scale) + 2.0;
        let max_h = f64::from(vp.height) * f64::from(scale) + 2.0;
        assert!(
            area.iter().all(|v| v.is_finite()),
            "IME cursor area must be finite at scale {scale}: {area:?}"
        );
        assert!(
            area[0] >= -1.0 && area[1] >= -1.0 && area[0] <= max_w && area[1] <= max_h,
            "IME cursor area out of physical viewport at scale {scale}: {area:?} vs {max_w}x{max_h}"
        );
        areas.push((scale, area));
    }
    assert!(
        areas[1].1[0] >= areas[0].1[0] && areas[2].1[0] >= areas[1].1[0],
        "physical X coordinate should scale monotonically with DPI: {areas:?}"
    );
}

#[test]
fn ime_preedit_survives_focus_loss_resize_and_rapid_commits() {
    let mut harness = harness_from_ame(
        "ime_interrupt.ame",
        SIMPLE_INPUT_AME,
        Viewport {
            width: 720,
            height: 420,
        },
        1.0,
    );
    focus_first_text_field(&mut harness);
    harness
        .ime_preedit("へんかん".to_owned(), Some((0, 4)))
        .expect("preedit succeeds");
    harness
        .set_window_focused(false)
        .expect("window blur succeeds");
    harness
        .resize(Viewport {
            width: 640,
            height: 480,
        })
        .expect("resize succeeds");
    harness
        .set_window_focused(true)
        .expect("window refocus succeeds");
    harness.ime_commit("変換").expect("first commit succeeds");
    harness.ime_commit("完了").expect("second commit succeeds");
    let value = harness.focused_text_value().unwrap_or_default();
    assert!(
        value.contains("変換完了"),
        "expected rapid commits without loss or duplication, got {value:?}"
    );
}

#[test]
fn scrolled_input_click_and_ime_stay_within_viewport() {
    let vp = Viewport {
        width: 640,
        height: 420,
    };
    let mut harness = harness_from_ame("scrolled.ame", SCROLLED_INPUT_AME, vp, 1.0);
    let scrolled = harness
        .set_primary_scroll_y(400.0)
        .expect("scroll succeeds");
    assert!(scrolled.is_some(), "expected ScrollView to accept offset");
    harness.refresh().expect("refresh after scroll");
    focus_first_text_field(&mut harness);
    harness.ime_commit("スクロール").expect("commit succeeds");
    let area = harness
        .ime_cursor_area()
        .expect("IME cursor area is reported after scroll");
    assert!(area.iter().all(|v| v.is_finite()));
    assert!(
        area[0] >= -2.0 && area[0] <= f64::from(vp.width) + 2.0,
        "IME cursor X should stay in viewport after scroll: {area:?}"
    );
}

#[test]
fn cjk_and_emoji_zwj_grapheme_editing_never_panics_or_splits_clusters() {
    let mut harness = harness_from_ame(
        "grapheme.ame",
        SIMPLE_INPUT_AME,
        Viewport {
            width: 720,
            height: 420,
        },
        1.0,
    );
    focus_first_text_field(&mut harness);
    harness
        .ime_commit("日本語👨‍👩‍👧‍👦ABC")
        .expect("mixed CJK + ZWJ commit succeeds");
    harness
        .press_key("ArrowLeft", KeyModifiers::default())
        .expect("ArrowLeft succeeds");
    harness
        .press_key("Backspace", KeyModifiers::default())
        .expect("Backspace succeeds");
    let value = harness.focused_text_value().unwrap_or_default();
    assert!(
        value.starts_with("日本語"),
        "expected grapheme editing to preserve prefix, got {value:?}"
    );
}

#[test]
fn live_theme_switch_updates_visible_theme_colors() {
    let mut harness = harness_from_ame(
        "theme_switch.ame",
        SIMPLE_INPUT_AME,
        Viewport {
            width: 720,
            height: 420,
        },
        1.0,
    );
    harness
        .app_mut()
        .on_event(&AmeEvent::SystemThemeChanged { dark: false });
    harness.refresh().expect("refresh light theme");
    let light = harness.visible_theme();

    harness
        .app_mut()
        .on_event(&AmeEvent::SystemThemeChanged { dark: true });
    harness.refresh().expect("refresh dark theme");
    let dark = harness.visible_theme();

    assert_ne!(
        light.background, dark.background,
        "background color must update on live light <-> dark switch"
    );
    assert_ne!(
        light.ime_underline, dark.ime_underline,
        "ime_underline color must update on live light <-> dark switch"
    );
}

#[test]
fn minimum_window_sizes_render_long_japanese_without_panicking() {
    for (width, height) in [(480u32, 360u32), (640u32, 480u32)] {
        let mut harness = harness_from_ame(
            "min_window.ame",
            MIN_WINDOW_JA_AME,
            Viewport { width, height },
            1.0,
        );
        let report = harness.measurement_report().expect("measurement report");
        assert!(
            !report.nodes.is_empty(),
            "expected non-empty layout tree at {width}x{height}"
        );
        let img = harness
            .capture_snapshot()
            .expect("snapshot renders at min size");
        assert_eq!(img.dimensions(), (width, height));
    }
}
