use ame_ui::{
    app::{App, Viewport},
    lang::compile,
    testing::UiTestHarness,
    theme::Theme,
    view::{Button, View, ViewKind, ViewNode},
};

struct AlignmentApp;

impl App for AlignmentApp {
    fn view(&mut self) -> View {
        View::VStack(vec![View::Text("child".into()).frame(Some(40), Some(20))])
            .frame(Some(200), Some(100))
    }
}

fn find_kind(
    node: &ame_ui::view::ViewNode,
    kind: fn(&ViewKind) -> bool,
) -> Option<ame_ui::view::ViewId> {
    if kind(&node.kind) {
        return Some(node.id);
    }
    node.children
        .iter()
        .find_map(|child| find_kind(child, kind))
}

struct FluidApp;

impl App for FluidApp {
    fn view(&mut self) -> View {
        View::VStack(vec![View::Text("fluid".into())])
    }
}

struct OverflowApp;

impl App for OverflowApp {
    fn view(&mut self) -> View {
        View::VStack(vec![View::Frame {
            width: Some(240),
            height: Some(20),
            animation: None,
            child: Box::new(View::Spacer),
        }])
        .frame(Some(100), Some(100))
    }
}

struct ClippedApp;

impl App for ClippedApp {
    fn view(&mut self) -> View {
        View::ScrollView {
            height: 60,
            follow_bottom: false,
            scroll_to: None,
            children: vec![View::VStack(
                (0..6)
                    .map(|index| View::Text(format!("row {index}")))
                    .collect(),
            )],
        }
    }
}

struct OffsetApp(std::rc::Rc<std::cell::Cell<bool>>, i32, i32);

impl App for OffsetApp {
    fn view(&mut self) -> View {
        let clicked = std::rc::Rc::clone(&self.0);
        View::Stack {
            axis: ame_ui::view::StackAxis::Vertical,
            spacing: 8,
            children: vec![
                View::Button(Button("Before".to_owned())).frame(Some(60), Some(28)),
                View::Button(Button("Moved".to_owned()).on_press(move |_| clicked.set(true)))
                    .frame(Some(60), Some(28))
                    .offset(self.1, self.2),
                View::Button(Button("After".to_owned())).frame(Some(60), Some(28)),
            ],
        }
        .frame(Some(240), Some(140))
    }
}

struct ScaledVisualApp;

impl App for ScaledVisualApp {
    fn view(&mut self) -> View {
        View::Text("Scale probe".into())
            .frame(Some(160), Some(48))
            .scale(1.25)
    }
}

struct DensityApp(ame_ui::theme::UiDensity);

impl App for DensityApp {
    fn view(&mut self) -> View {
        View::Button(Button("Apply".to_owned()))
    }

    fn theme(&self) -> ame_ui::Theme {
        ame_ui::Theme::light().with_density(self.0)
    }
}

struct TwoButtonsApp;

impl App for TwoButtonsApp {
    fn view(&mut self) -> View {
        View::VStack(vec![
            View::Button(Button("Left".to_owned())),
            View::Button(Button("Right".to_owned())),
        ])
        .align(ame_ui::view::CrossAlignment::Center)
    }
}

struct Preview(pub ame_ui::lang::AmeRuntime);

impl App for Preview {
    fn window_config(&self) -> ame_ui::app::WindowConfig {
        self.0.window.clone()
    }

    fn theme(&self) -> Theme {
        Theme::dark()
    }

    fn view(&mut self) -> View {
        self.0.embedded_view().expect("preview app should compile")
    }

    fn on_event(&mut self, event: &ame_ui::event::AmeEvent) {
        self.0.on_event(event);
    }

    fn set_virtual_list_ranges(
        &mut self,
        ranges: &std::collections::HashMap<String, std::ops::Range<usize>>,
    ) {
        ame_ui::app::App::set_virtual_list_ranges(&mut self.0, ranges);
    }
}

fn amount(harness: &UiTestHarness<Preview>) -> f64 {
    match harness.app().0.state("amount").cloned() {
        Some(ame_ui::lang::Value::Float(value)) => value,
        other => panic!("amount should stay a Float, got {other:?}"),
    }
}

fn page(harness: &UiTestHarness<Preview>) -> i64 {
    match harness.app().0.state("page").cloned() {
        Some(ame_ui::lang::Value::Int(value)) => value,
        other => panic!("page should stay an Int, got {other:?}"),
    }
}

fn collect_canvas_heights<A: App>(
    harness: &UiTestHarness<A>,
    node: &ViewNode,
    output: &mut Vec<(String, f32)>,
) {
    if let ViewKind::Canvas { canvas_id } = &node.kind
        && let Some(metrics) = harness.layout_metrics(node.id)
    {
        output.push((canvas_id.clone(), metrics.bounds[3]));
    }
    for child in &node.children {
        collect_canvas_heights(harness, child, output);
    }
}

fn collect_kinds(node: &ViewNode, predicate: fn(&ViewKind) -> bool) -> Vec<ame_ui::view::ViewId> {
    let mut found = Vec::new();
    if predicate(&node.kind) {
        found.push(node.id);
    }
    for child in &node.children {
        found.extend(collect_kinds(child, predicate));
    }
    found
}

struct NarrowCardApp(std::rc::Rc<std::cell::Cell<bool>>);

impl App for NarrowCardApp {
    fn view(&mut self) -> View {
        let clicked = std::rc::Rc::clone(&self.0);
        View::Card(vec![View::Button(
            Button("A very wide button label for clip testing".to_owned())
                .on_press(move |_| clicked.set(true)),
        )])
        .frame(Some(80), Some(80))
    }
}

struct NarrowFrameApp(std::rc::Rc<std::cell::Cell<bool>>);

impl App for NarrowFrameApp {
    fn view(&mut self) -> View {
        let clicked = std::rc::Rc::clone(&self.0);
        View::Button(
            Button("A very wide button label for frame clip testing".to_owned())
                .on_press(move |_| clicked.set(true)),
        )
        .frame(Some(80), None)
    }
}

/// 明示 width の Frame は transform 退避のためクリップしない（REQ-358 の transform bleed
/// を守るための判断。明示 Frame での content spill は残件）
struct HeightOnlyFrameApp;

impl App for HeightOnlyFrameApp {
    fn view(&mut self) -> View {
        View::VStack(vec![View::Text(
            "Short text that would normally ellipsize or wrap".to_owned(),
        )])
        .frame(None, Some(16))
    }
}

struct PressablePassthroughApp;

impl App for PressablePassthroughApp {
    fn view(&mut self) -> View {
        View::Button(
            Button("Nav")
                .secondary()
                .content(View::Text("Item".to_owned())),
        )
    }
}

#[path = "measurement/grp01.rs"]
mod grp01;
#[path = "measurement/grp02.rs"]
mod grp02;
#[path = "measurement/grp03.rs"]
mod grp03;
#[path = "measurement/grp04.rs"]
mod grp04;
#[path = "measurement/grp05.rs"]
mod grp05;
#[path = "measurement/grp06.rs"]
mod grp06;
#[path = "measurement/grp07.rs"]
mod grp07;
#[path = "measurement/grp08.rs"]
mod grp08;
#[path = "measurement/grp09.rs"]
mod grp09;
#[path = "measurement/grp10.rs"]
mod grp10;
#[path = "measurement/grp11.rs"]
mod grp11;
#[path = "measurement/grp12.rs"]
mod grp12;
#[path = "measurement/grp13.rs"]
mod grp13;
#[path = "measurement/grp14.rs"]
mod grp14;
#[path = "measurement/grp15.rs"]
mod grp15;
#[path = "measurement/grp16.rs"]
mod grp16;
#[path = "measurement/grp17.rs"]
mod grp17;
#[path = "measurement/req432_paint.rs"]
mod req432_paint;
#[path = "measurement/req441_smooth_corners.rs"]
mod req441_smooth_corners;
#[path = "measurement/req442_baseline_tnum.rs"]
mod req442_baseline_tnum;
#[path = "measurement/req449_inner_shadow.rs"]
mod req449_inner_shadow;
#[path = "measurement/req519_ink_e2e.rs"]
mod req519_ink_e2e;
#[path = "measurement/req527_table_bar_inset.rs"]
mod req527_table_bar_inset;
#[path = "measurement/req531_tabular.rs"]
mod req531_tabular;
#[path = "measurement/req552_gpu_paint.rs"]
mod req552_gpu_paint;
#[path = "measurement/req_glass_paint.rs"]
mod req_glass_paint;
#[path = "measurement/req554_reflow_paint.rs"]
mod req554_reflow_paint;
#[path = "measurement/req560_parity.rs"]
mod req560_parity;
#[path = "measurement/req561_frame_animation.rs"]
mod req561_frame_animation;
#[path = "measurement/req_knob.rs"]
mod req_knob;
#[path = "measurement/req_anim_paint.rs"]
mod req_anim_paint;
#[path = "measurement/req_default_squircle.rs"]
mod req_default_squircle;
#[path = "measurement/req562_shape_effects.rs"]
mod req562_shape_effects;
#[path = "measurement/req_quiet_card_default.rs"]
mod req_quiet_card_default;
#[path = "measurement/req_virtual_filter_panic.rs"]
mod req_virtual_filter_panic;
#[path = "measurement/req_filer_thumbnails.rs"]
mod req_filer_thumbnails;
#[path = "measurement/req_filer_row.rs"]
mod req_filer_row;
#[path = "measurement/req_backdrop_visual.rs"]
mod req_backdrop_visual;
#[path = "measurement/req_backdrop_native.rs"]
mod req_backdrop_native;
#[path = "measurement/req_filer_model.rs"]
mod req_filer_model;
#[path = "measurement/req_visual_gate.rs"]
mod req_visual_gate;
#[path = "measurement/req_ime_visual.rs"]
mod req_ime_visual;
#[path = "measurement/req_theme_palette.rs"]
mod req_theme_palette;
#[path = "measurement/req_icon_set.rs"]
mod req_icon_set;
#[path = "measurement/req_text_tracking.rs"]
mod req_text_tracking;
#[path = "../examples/palette/calc.rs"]
#[allow(dead_code)]
mod calc;
#[path = "../examples/palette/model.rs"]
#[allow(dead_code)]
mod model;
#[path = "measurement/req_palette.rs"]
mod req_palette;
#[path = "measurement/req_palette_exec.rs"]
mod req_palette_exec;
#[path = "measurement/req_translucent_card.rs"]
mod req_translucent_card;
#[path = "measurement/req_filer_actions.rs"]
mod req_filer_actions;
#[path = "measurement/req_global_hotkey.rs"]
mod req_global_hotkey;
#[path = "measurement/req_control_center_mac.rs"]
mod req_control_center_mac;
#[path = "measurement/req_icon_text_row.rs"]
mod req_icon_text_row;
