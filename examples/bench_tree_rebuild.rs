//! Bench: how expensive is a full tree rebuild when only an unrelated binding changes?
//! Simulates an app whose view tree is a shell of small components; the host
//! swaps an unrelated binding and measures set_binding + view_tree cost.

use ame_ui::lang::{AmeRuntime, compile};

fn main() {
    let mut template_rows = String::new();
    for section in 0..250 {
        template_rows.push_str(&format!("      Section(title: \"S{section:02}\") {{\n"));
        for row in 0..3 {
            template_rows.push_str(&format!(
                "        RowPanel(label: \"Field {section}-{row}\", label_width: 240) {{\n          \
                 Text(\"s{section}r{row} {{tick}}\")\n        }}\n"
            ));
        }
        template_rows.push_str("      }\n");
    }
    let source = format!(
        r#"app BenchRebuild {{
  window {{ title: "Bench" size: 900, 700 min_size: 480, 320 }}
  theme dark;
  component Section(title: String) {{
    VStack(spacing: 6) {{
      Title("{{title}}")
      slot
    }}
  }}
  component RowPanel(label: String, label_width: Int) {{
    HStack(spacing: 8) {{
      Text("{{label}}")
      slot
    }}
  }}
  bind tick: Int = 0;
  view {{
    Padding(16) {{
      VStack(spacing: 8) {{
{template_rows}
      }}
    }}
  }}
}}
"#
    );
    let mut runtime: AmeRuntime = match compile("bench_tree_rebuild.ame", &source) {
        Ok(runtime) => runtime,
        Err(e) => panic!("compiles: {e}"),
    };
    // Prime the cache.
    let tree = runtime.view_tree().expect("initial tree builds");
    let node_count = {
        let mut stack = vec![&tree.root];
        let mut n = 0usize;
        while let Some(node) = stack.pop() {
            n += 1;
            stack.extend(&node.children);
        }
        n
    };
    println!("nodes={node_count}");
    let mut samples = Vec::with_capacity(200);
    for n in 1..=200 {
        let start = std::time::Instant::now();
        runtime
            .set_binding("tick", ame_ui::lang::Value::Int(n))
            .expect("bind tick");
        let _tree = runtime.view_tree().expect("tree rebuilds");
        samples.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mean = samples.iter().sum::<f64>() / samples.len() as f64;
    let p50 = samples[samples.len() / 2];
    let p95 = samples[samples.len() * 95 / 100];
    let max = samples[samples.len() - 1];
    println!("set_binding+view_tree_ms: mean={mean:.3} p50={p50:.3} p95={p95:.3} max={max:.3}");

    // Same again with the shared-Arc reader — it reuses the cached tree Arc
    // without deep-cloning the 4.7k-node tree per iteration.
    let mut arc_samples = Vec::with_capacity(200);
    for n in 201..=400 {
        let start = std::time::Instant::now();
        runtime
            .set_binding("tick", ame_ui::lang::Value::Int(n))
            .expect("bind tick");
        let _tree = runtime.view_tree_arc().expect("tree Arc reuses cache");
        arc_samples.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    arc_samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mean = arc_samples.iter().sum::<f64>() / arc_samples.len() as f64;
    let p50 = arc_samples[arc_samples.len() / 2];
    let p95 = arc_samples[arc_samples.len() * 95 / 100];
    let max = arc_samples[arc_samples.len() - 1];
    println!("set_binding+view_tree_arc_ms: mean={mean:.3} p50={p50:.3} p95={p95:.3} max={max:.3}");
}
