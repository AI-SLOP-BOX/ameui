//! Reproducible offscreen costs for the same `.ame` workspace screen at
//! small, 500-row, and 2,000-row sizes. No native window opens.

use std::{collections::BTreeMap, error::Error, time::Instant};

use ame_ui::{
    app::{StateContext, Viewport},
    core::engine::Engine,
    lang::{Value, compile},
    theme::Theme,
    view::ViewTree,
    widgets::WidgetRenderer,
};
use vello::{Scene, util::RenderContext, wgpu};

const SOURCE: &str = include_str!("workspace_catalog.ame");
const FOREACH_SOURCE: &str = r#"
app ForEachCacheBenchmark {
  window {
    title: "ForEach cache benchmark"
    size: 980, 680
    min_size: 600, 440
  }
  record CatalogItem { id: Int; name: String; group: String; summary: String; enabled: Bool; selected: Bool; }
  bind items: List<CatalogItem> = [];
  bind enabled_filter: Bool = true;
  bind caption: String = "";
  view {
    VStack(spacing: 4) {
      Text(caption)
      ForEach(items, item, key: id, where: item.enabled == enabled_filter, sort_by: name,
        height: 400, row_height: 32, overscan: 4) {
        Text(item.name)
      }
    }
  }
}
"#;
const VIEWPORTS: [Viewport; 2] = [
    Viewport {
        width: 600,
        height: 440,
    },
    Viewport {
        width: 980,
        height: 680,
    },
];
const ROW_COUNTS: [usize; 3] = [20, 500, 2_000];
// Several warm frames are needed for shader/pipeline initialization and
// allocator/cache settling. Keep this comfortably larger than a smoke run.
const WARMUP_FRAMES: usize = 10;

fn main() -> Result<(), Box<dyn Error>> {
    let iterations = std::env::args()
        .nth(1)
        .map(|value| value.parse::<usize>())
        .transpose()?
        .unwrap_or(30)
        .clamp(10, 200);

    let mut context = RenderContext::new();
    let device_id = pollster::block_on(context.device(None)).ok_or("no wgpu adapter found")?;
    let handle = &context.devices[device_id];
    let device = &handle.device;
    let queue = &handle.queue;
    let mut engine = Engine::new(device)?;
    let targets = VIEWPORTS
        .iter()
        .map(|viewport| {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("Ame catalog benchmark target"),
                size: wgpu::Extent3d {
                    width: viewport.width,
                    height: viewport.height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Unorm,
                usage: wgpu::TextureUsages::STORAGE_BINDING,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            (texture, view)
        })
        .collect::<Vec<_>>();

    println!(
        "Ame workspace catalog offscreen benchmark: {iterations} measured frames per size/viewport, {WARMUP_FRAMES} warmups"
    );
    for row_count in ROW_COUNTS {
        let mut runtime = compile("workspace_catalog.ame", SOURCE)?;
        runtime.set_binding("items", Value::List(catalog_rows(row_count)))?;
        let state = StateContext::default();
        let mut widget_states = state.view_state_store();
        let mut renderer = WidgetRenderer::new();
        let mut timings = Timings::default();

        for index in 0..iterations + WARMUP_FRAMES {
            let viewport_index = index % VIEWPORTS.len();
            let viewport = VIEWPORTS[viewport_index];
            let started = Instant::now();

            // Change a live host binding every frame to include the runtime's
            // update path, not only repeated rendering of a frozen tree.
            runtime.set_binding(
                "query",
                Value::String(if index % 2 == 0 {
                    String::new()
                } else {
                    "benchmark".to_owned()
                }),
            )?;
            let updated = Instant::now();
            runtime.set_binding("compact", Value::Bool(viewport.width < 760))?;
            let tree: ViewTree = runtime.view_tree()?;
            let rebuilt = Instant::now();
            let mut scene = Scene::new();
            renderer.draw_with_layout_reuse(
                &mut scene,
                &tree,
                viewport,
                &mut widget_states,
                &Theme::light(),
                1.0,
                // Each frame changes a host value and responsive branch, so
                // mirror AppWindow's full layout rebuild for a changed tree.
                false,
            )?;
            let laid_out = Instant::now();
            engine.render_to_texture(
                device,
                queue,
                &scene,
                &targets[viewport_index].1,
                viewport.width,
                viewport.height,
                Theme::light().background,
            )?;
            device.poll(wgpu::PollType::wait_indefinitely())?;
            let done = Instant::now();

            if index >= WARMUP_FRAMES {
                timings.binding_update.push(ms(started, updated));
                timings.tree_build.push(ms(updated, rebuilt));
                timings.layout_scene.push(ms(rebuilt, laid_out));
                timings.gpu_completion.push(ms(laid_out, done));
                timings.total.push(ms(started, done));
            }
        }

        println!("\n{row_count} rows:");
        timings.report("typed binding update", &mut timings.binding_update.clone());
        timings.report(
            "view-tree build + validation",
            &mut timings.tree_build.clone(),
        );
        timings.report(
            "Taffy layout + Vello scene",
            &mut timings.layout_scene.clone(),
        );
        timings.report(
            "Vello submit + GPU completion",
            &mut timings.gpu_completion.clone(),
        );
        timings.report("total", &mut timings.total.clone());
    }
    benchmark_foreach_selection(iterations)?;
    Ok(())
}

fn benchmark_foreach_selection(iterations: usize) -> Result<(), Box<dyn Error>> {
    println!("\nRoot-scope windowed ForEach selection cache (lowering only):");
    for row_count in ROW_COUNTS {
        let mut runtime = compile("bench_foreach.ame", FOREACH_SOURCE)?;
        runtime.set_binding("items", Value::List(catalog_rows(row_count)))?;
        let mut cold = Vec::with_capacity(iterations);
        let mut warm = Vec::with_capacity(iterations);

        // Alternate a real filter dependency to measure the full selection
        // scan, then hold it steady while changing an unrelated displayed
        // binding to measure cache reuse during ordinary UI updates.
        for index in 0..iterations + WARMUP_FRAMES {
            runtime.set_binding("enabled_filter", Value::Bool(index % 2 == 0))?;
            let started = Instant::now();
            runtime.view_tree()?;
            let elapsed = started.elapsed().as_secs_f64() * 1000.0;
            if index >= WARMUP_FRAMES {
                cold.push(elapsed);
            }
        }

        runtime.set_binding("enabled_filter", Value::Bool(true))?;
        runtime.view_tree()?;
        for index in 0..iterations + WARMUP_FRAMES {
            runtime.set_binding("caption", Value::String(format!("frame {index}")))?;
            let started = Instant::now();
            runtime.view_tree()?;
            let elapsed = started.elapsed().as_secs_f64() * 1000.0;
            if index >= WARMUP_FRAMES {
                warm.push(elapsed);
            }
        }

        println!("  {row_count} rows:");
        report_samples("cold filter rescan", &mut cold);
        report_samples("warm after unrelated update", &mut warm);
    }
    Ok(())
}

fn report_samples(label: &str, samples: &mut [f64]) {
    samples.sort_by(f64::total_cmp);
    let percentile = |p: f64| samples[((samples.len() - 1) as f64 * p).ceil() as usize];
    println!(
        "    {label}: p50 {:.2} ms, p95 {:.2} ms, max {:.2} ms",
        percentile(0.5),
        percentile(0.95),
        samples[samples.len() - 1]
    );
}

#[derive(Default)]
struct Timings {
    binding_update: Vec<f64>,
    tree_build: Vec<f64>,
    layout_scene: Vec<f64>,
    gpu_completion: Vec<f64>,
    total: Vec<f64>,
}

impl Timings {
    fn report(&self, label: &str, samples: &mut [f64]) {
        samples.sort_by(f64::total_cmp);
        let percentile = |p: f64| samples[((samples.len() - 1) as f64 * p).ceil() as usize];
        println!(
            "  {label}: p50 {:.2} ms, p95 {:.2} ms, max {:.2} ms",
            percentile(0.5),
            percentile(0.95),
            samples[samples.len() - 1]
        );
    }
}

fn ms(start: Instant, end: Instant) -> f64 {
    end.duration_since(start).as_secs_f64() * 1000.0
}

fn catalog_rows(count: usize) -> Vec<Value> {
    (1..=count)
        .map(|id| {
            let id = id as i64;
            let mut row = BTreeMap::new();
            row.insert("id".to_owned(), Value::Int(id));
            row.insert(
                "name".to_owned(),
                Value::String(format!("Catalog item {id:04}")),
            );
            row.insert(
                "group".to_owned(),
                Value::String(if id % 2 == 0 { "Design" } else { "Development" }.to_owned()),
            );
            row.insert(
                "summary".to_owned(),
                Value::String(format!("Benchmark description for item {id}.")),
            );
            row.insert("enabled".to_owned(), Value::Bool(id % 5 != 0));
            row.insert("selected".to_owned(), Value::Bool(id == 1));
            Value::Record(row)
        })
        .collect()
}
