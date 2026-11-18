//! REQ-231 probe: repeated identical components with an unrelated swap.
use ame_ui::lang::{AmeRuntime, compile};

fn main() {
    let mut template = String::new();
    for i in 0..200 {
        template.push_str(&format!("    Item(label: \"Item {i}\")\n"));
    }
    let source = format!(
        r#"app MemoBench {{
  window {{ title: "Memo" size: 700, 700 min_size: 480, 320 }}
  theme dark;
  component Item(label: String) {{
    Card {{
      VStack(spacing: 2) {{
        Text("{{label}}")
        Caption("static row")
      }}
    }}
  }}
  bind tick: Int = 0;
  view {{
    Padding(16) {{
      VStack(spacing: 4) {{
{template}      Text("tick {{tick}}")
      }}
    }}
  }}
}}
"#
    );
    let mut runtime: AmeRuntime = match compile("memo_bench.ame", &source) {
        Ok(runtime) => runtime,
        Err(e) => panic!("compiles: {e}"),
    };
    let tree = runtime.view_tree().expect("first build");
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
    println!(
        "first build memo hits={} misses={}",
        runtime.component_memo_stats().0,
        runtime.component_memo_stats().1
    );
    let mut samples = Vec::with_capacity(100);
    for n in 1..=100 {
        let start = std::time::Instant::now();
        runtime
            .set_binding("tick", ame_ui::lang::Value::Int(n))
            .expect("bind");
        let _tree = runtime.view_tree().expect("tree rebuilds");
        samples.push(start.elapsed().as_secs_f64() * 1000.0);
    }
    samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let mean = samples.iter().sum::<f64>() / samples.len() as f64;
    let p50 = samples[samples.len() / 2];
    let p95 = samples[samples.len() * 95 / 100];
    println!("set_binding+view_tree_ms: mean={mean:.3} p50={p50:.3} p95={p95:.3}");
    println!(
        "memo hits={} misses={}",
        runtime.component_memo_stats().0,
        runtime.component_memo_stats().1
    );
}
