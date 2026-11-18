//! Bench: REQ-379 — full tree rebuild when only an unrelated binding changes,
//! in a view dominated by hidden If branches with heavy subtrees.

use ame_ui::lang::{AmeRuntime, compile};

fn main() {
    // 40 nested conditional pages; only the first-level branch that is active
    // holds a heavy list. The rest are hidden screens that used to lower
    // eagerly on every rebuild.
    let mut hidden = String::new();
    for screen in 0..12 {
        hidden.push_str(&format!(
            "    If(page == {screen}) {{\n      Hidden{screen}()\n    }} else {{\n"
        ));
    }
    let mut close = String::new();
    for _ in 0..12 {
        close.push_str("    }\n");
    }
    let mut rows = String::new();
    for section in 0..60 {
        rows.push_str(&format!(
            "    Title(\"S{section:02}\")\n    ForEach(items, item, key: id) {{\n      Text(\"{{item.label}}\")\n    }}\n"
        ));
    }
    let mut components = String::new();
    for screen in 0..12 {
        components.push_str(&format!(
            "  component Hidden{screen}() {{\n    VStack(spacing: 4) {{\n{rows}    }}\n  }}\n"
        ));
    }
    let source = format!(
        r#"app HiddenIfBench {{
  window {{ title: "Bench" size: 900, 700 min_size: 480, 320 }}
  theme dark;
{components}  record Row {{ id: Int; label: String; }}
  bind tick: Int = 0;
  bind page: Int = -1;
  bind items: List<Row> = [{{id: 1, label: "a"}}, {{id: 2, label: "b"}}];
  view {{
    Padding(16) {{
      VStack(spacing: 8) {{
{hidden}        Text("active {{tick}}").font_size(18)
{close}      }}
    }}
  }}
}}
"#
    );
    let mut runtime: AmeRuntime = match compile("lazy_if_bench.ame", &source) {
        Ok(runtime) => runtime,
        Err(e) => panic!("compiles: {e}"),
    };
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
}
