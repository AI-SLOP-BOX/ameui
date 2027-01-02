//! #3290: render scene construction benchmarks.
//!
//! Builds `vello::Scene` through the CPU widget paint pass (no GPU readback)
//! for a mixed text/button view tree, plus dirty-region tracking for the same
//! bounds updates.

use ame_ui::app::Viewport;
use ame_ui::render::dirty_region::{DirtyRect, track_dirty};
use ame_ui::state::StateContext;
use ame_ui::theme::Theme;
use ame_ui::view::{ButtonView, View, ViewTree};
use ame_ui::widgets::WidgetRenderer;
use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};
use vello::Scene;

const VIEWPORT: Viewport = Viewport {
    width: 1280,
    height: 800,
};

fn scene_tree() -> ViewTree {
    let mut children: Vec<View> = Vec::new();
    for index in 0..200 {
        children.push(View::Text(
            format!("Scene row {index} with a representative label").into(),
        ));
        if index % 4 == 0 {
            children.push(View::Button(ButtonView::new(format!("Action {index}"))));
        }
    }
    View::VStack(children)
        .build()
        .expect("scene tree builds")
        .tree
}

fn bench_paint_scene(c: &mut Criterion) {
    let tree = scene_tree();
    let theme = Theme::light();
    let mut group = c.benchmark_group("paint_scene");

    group.bench_function("build_scene_mixed_tree", |b| {
        let mut renderer = WidgetRenderer::new();
        let context = StateContext::default();
        let mut states = context.view_state_store();
        b.iter(|| {
            let mut scene = Scene::new();
            renderer
                .draw_with_layout_reuse(
                    &mut scene,
                    &tree,
                    VIEWPORT,
                    &mut states,
                    &theme,
                    1.0,
                    false,
                )
                .expect("scene draws");
            criterion::black_box(scene)
        });
    });

    let rects = [DirtyRect::new(0.0, 0.0, 640.0, 480.0); 64];
    group.bench_with_input(
        BenchmarkId::new("dirty_region", "64_rects"),
        &rects,
        |b, input| {
            b.iter(|| {
                let mut region = track_dirty(
                    DirtyRect::new(10.0, 10.0, 200.0, 100.0),
                    DirtyRect::new(20.0, 15.0, 220.0, 120.0),
                );
                for rect in input.iter() {
                    region = ame_ui::render::dirty_region::union_dirty(
                        region,
                        track_dirty(*rect, *rect),
                    );
                }
                criterion::black_box(region)
            });
        },
    );
    group.finish();
}

criterion_group!(benches, bench_paint_scene);
criterion_main!(benches);
