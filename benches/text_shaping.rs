//! #3290: text shaping / measurement benchmarks.
//!
//! Compares repeated cache-hit draws of the same text-heavy tree against a
//! cold cache where every iteration shapes unique Parley layouts.

use ame_ui::app::Viewport;
use ame_ui::state::StateContext;
use ame_ui::theme::Theme;
use ame_ui::view::{View, ViewTree};
use ame_ui::widgets::WidgetRenderer;
use criterion::{Criterion, criterion_group, criterion_main};
use vello::Scene;

const VIEWPORT: Viewport = Viewport {
    width: 1024,
    height: 768,
};
const TEXT_NODES: usize = 120;

fn text_tree(tag: &str) -> ViewTree {
    let children: Vec<View> = (0..TEXT_NODES)
        .map(|index| {
            View::Text(
                format!("Paragraph {tag}-{index}: shaping regression sample with mixed widths.")
                    .into(),
            )
        })
        .collect();
    View::VStack(children)
        .build()
        .expect("text tree builds")
        .tree
}

fn bench_text_shaping(c: &mut Criterion) {
    let theme = Theme::light();
    let mut group = c.benchmark_group("text_shaping");
    group.sample_size(30);

    group.bench_function("cache_hit_repeated_draw", |b| {
        let tree = text_tree("warm");
        let mut renderer = WidgetRenderer::new();
        let context = StateContext::default();
        let mut states = context.view_state_store();
        let mut scene = Scene::new();
        renderer
            .draw_with_layout_reuse(&mut scene, &tree, VIEWPORT, &mut states, &theme, 1.0, false)
            .expect("warmup draw");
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
                .expect("warm draw");
            criterion::black_box(scene)
        });
    });

    group.bench_function("cold_cache_unique_text", |b| {
        let mut renderer = WidgetRenderer::new();
        let context = StateContext::default();
        let mut states = context.view_state_store();
        let mut generation = 0usize;
        b.iter_batched(
            || {
                generation += 1;
                text_tree(&format!("cold{generation}"))
            },
            |tree| {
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
                    .expect("cold draw");
                criterion::black_box(scene)
            },
            criterion::BatchSize::SmallInput,
        );
    });
    group.finish();
}

criterion_group!(benches, bench_text_shaping);
criterion_main!(benches);
