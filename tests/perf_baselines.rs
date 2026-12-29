//! Stable-hardware performance baseline gate.
//!
//! Measures the real `.ame` workspace catalog offscreen per phase: tree build,
//! Taffy layout, Vello scene recording, GPU submit, and whole-frame time. The
//! p50 of each phase is compared against the committed budgets in
//! `tests/fixtures/perf_baselines.json` using the `quality_gate` regression
//! policy (`baseline * (1 + tolerance_ratio)`).
//!
//! This test is ignored in the normal suite because it is only meaningful on
//! the pinned self-hosted runner (see `.github/workflows/perf-baseline.yml`).
//! Run it explicitly on that machine:
//!
//! ```sh
//! cargo test --release --test perf_baselines -- --ignored --nocapture
//! ```
//!
//! After an intentional performance change, re-record the budgets on the same
//! runner and review the diff:
//!
//! ```sh
//! AMEUI_UPDATE_PERF_BASELINES=1 cargo test --release --test perf_baselines -- --ignored --nocapture
//! ```

use std::{collections::BTreeMap, error::Error, time::Instant};

use ame_ui::{
    app::{StateContext, Viewport},
    core::engine::Engine,
    lang::{Value, compile},
    quality_gate::{BenchBaseline, BenchResult},
    theme::Theme,
    view::ViewTree,
    widgets::WidgetRenderer,
};
use vello::{Scene, util::RenderContext, wgpu};

const SOURCE: &str = include_str!("../examples/workspace_catalog.ame");
const BASELINE_PATH: &str = "tests/fixtures/perf_baselines.json";
const VIEWPORT: Viewport = Viewport {
    width: 980,
    height: 680,
};
const WARMUP_FRAMES: usize = 5;
const MEASURED_FRAMES: usize = 20;

#[derive(Debug, serde::Serialize, serde::Deserialize)]
struct PerfBaselines {
    runner: String,
    tolerance_ratio: f64,
    budgets_ns: BTreeMap<String, u64>,
}

#[test]
#[ignore = "stable-hardware benchmark; run via .github/workflows/perf-baseline.yml or explicitly"]
fn catalog_phase_budgets_hold() -> Result<(), Box<dyn Error>> {
    let update = std::env::var_os("AMEUI_UPDATE_PERF_BASELINES").is_some();
    let runner = std::env::var("AMEUI_PERF_RUNNER")
        .unwrap_or_else(|_| "self-hosted linux x86_64 ameui-perf".to_owned());
    let tolerance_ratio = 0.15;
    let mut measured: BTreeMap<String, u64> = BTreeMap::new();

    for (scenario, rows) in [("catalog-500", 500usize), ("catalog-2000", 2_000)] {
        let samples = measure_scenario(rows)?;
        for (phase, ns) in samples {
            measured.insert(format!("{scenario}.{phase}"), ns);
        }
    }

    if update {
        let baselines = PerfBaselines {
            runner,
            tolerance_ratio,
            budgets_ns: measured.clone(),
        };
        std::fs::write(
            BASELINE_PATH,
            serde_json::to_string_pretty(&baselines)? + "\n",
        )?;
        println!("wrote {BASELINE_PATH}");
        return Ok(());
    }

    let raw = std::fs::read_to_string(BASELINE_PATH)?;
    let baselines: PerfBaselines = serde_json::from_str(&raw)?;
    let mut failures = Vec::new();
    for (name, baseline_ns) in &baselines.budgets_ns {
        let Some(measured_ns) = measured.get(name).copied() else {
            failures.push(format!("{name}: no measurement recorded"));
            continue;
        };
        let baseline = BenchBaseline::new(name.clone(), *baseline_ns, baselines.tolerance_ratio)?;
        let result = BenchResult::new(name.clone(), measured_ns)?;
        let comparison = result.regression_check(&baseline);
        let ratio = comparison.ratio.unwrap_or(f64::INFINITY);
        println!(
            "{name}: measured {:.2} ms, baseline {:.2} ms, ratio {ratio:.2}, {:?}",
            measured_ns as f64 / 1_000_000.0,
            *baseline_ns as f64 / 1_000_000.0,
            comparison.verdict
        );
        if !comparison.passed() {
            failures.push(format!(
                "{name}: measured {measured_ns} ns exceeds allowed {:.0} ns (baseline {} ns, tolerance {})",
                comparison.allowed_ns, baseline_ns, baselines.tolerance_ratio
            ));
        }
    }
    for extra in measured
        .keys()
        .filter(|key| !baselines.budgets_ns.contains_key(*key))
    {
        failures.push(format!(
            "{extra}: measured but missing from committed baseline"
        ));
    }
    assert!(
        failures.is_empty(),
        "performance regression on runner `{}`:\n{}",
        baselines.runner,
        failures.join("\n")
    );
    Ok(())
}

fn measure_scenario(rows: usize) -> Result<BTreeMap<&'static str, u64>, Box<dyn Error>> {
    let mut context = RenderContext::new();
    let device_id = pollster::block_on(context.device(None)).ok_or("no wgpu adapter found")?;
    let handle = &context.devices[device_id];
    let device = &handle.device;
    let queue = &handle.queue;
    let mut engine = Engine::new(device)?;
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("Ame performance baseline target"),
        size: wgpu::Extent3d {
            width: VIEWPORT.width,
            height: VIEWPORT.height,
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

    let mut runtime = compile("workspace_catalog.ame", SOURCE)?;
    runtime.set_binding("items", Value::List(catalog_rows(rows)))?;
    let state = StateContext::default();
    let mut widget_states = state.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let theme = Theme::light();

    let mut tree_build = Vec::with_capacity(MEASURED_FRAMES);
    let mut layout = Vec::with_capacity(MEASURED_FRAMES);
    let mut scene = Vec::with_capacity(MEASURED_FRAMES);
    let mut submit = Vec::with_capacity(MEASURED_FRAMES);
    let mut frame = Vec::with_capacity(MEASURED_FRAMES);

    for index in 0..MEASURED_FRAMES + WARMUP_FRAMES {
        runtime.set_binding(
            "query",
            Value::String(if index % 2 == 0 {
                String::new()
            } else {
                "benchmark".to_owned()
            }),
        )?;
        let started = Instant::now();
        let tree: ViewTree = runtime.view_tree()?;
        let built = Instant::now();
        let mut vello_scene = Scene::new();
        renderer.draw_with_layout_reuse(
            &mut vello_scene,
            &tree,
            VIEWPORT,
            &mut widget_states,
            &theme,
            1.0,
            false,
        )?;
        let drawn = Instant::now();
        let stages = renderer.last_frame_stages();
        engine.render_to_texture(
            device,
            queue,
            &vello_scene,
            &view,
            VIEWPORT.width,
            VIEWPORT.height,
            theme.background,
        )?;
        let submitted = Instant::now();
        device.poll(wgpu::PollType::wait_indefinitely())?;
        let finished = Instant::now();

        if index < WARMUP_FRAMES {
            continue;
        }
        tree_build.push((built - started).as_nanos() as u64);
        layout.push((stages.layout_ms * 1_000_000.0).round().max(1.0) as u64);
        scene.push((stages.paint_ms * 1_000_000.0).round().max(1.0) as u64);
        submit.push((submitted - drawn).as_nanos() as u64);
        frame.push((finished - started).as_nanos() as u64);
    }

    let mut out = BTreeMap::new();
    out.insert("tree_build", p50(&mut tree_build));
    out.insert("layout", p50(&mut layout));
    out.insert("scene", p50(&mut scene));
    out.insert("submit", p50(&mut submit));
    out.insert("frame", p50(&mut frame));
    Ok(out)
}

fn p50(samples: &mut [u64]) -> u64 {
    samples.sort_unstable();
    samples[(samples.len() - 1) / 2]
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
                Value::String(if id % 2 == 0 { "media" } else { "docs" }.to_owned()),
            );
            row.insert("summary".to_owned(), Value::String(format!("Summary {id}")));
            row.insert("enabled".to_owned(), Value::Bool(true));
            row.insert("selected".to_owned(), Value::Bool(false));
            Value::Record(row)
        })
        .collect()
}
