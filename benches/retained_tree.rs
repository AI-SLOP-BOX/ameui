//! #3290: retained tree diff/patch benchmarks.
//!
//! Reconciles a 10,000-node tree with 1%, 10%, and 100% churn so identity
//! reuse, dirty propagation, and exit-retention regressions are visible.

use ame_ui::retained_tree::RetainedTree;
use ame_ui::view::{View, ViewTree};
use ame_ui::wasm_time::Instant;
use criterion::{Criterion, criterion_group, criterion_main};

const NODES: usize = 10_000;

fn build_tree(churn_percent: usize, marker: &str) -> ViewTree {
    let churned = NODES * churn_percent / 100;
    let children: Vec<View> = (0..NODES)
        .map(|index| {
            let label = if index < churned {
                format!("Item {index} {marker}")
            } else {
                format!("Item {index}")
            };
            View::Text(label.into())
        })
        .collect();
    View::VStack(children)
        .build()
        .expect("bench tree builds")
        .tree
}

fn bench_retained_tree(c: &mut Criterion) {
    let mut group = c.benchmark_group("retained_tree");
    group.sample_size(20);
    for (name, percent) in [("1pct", 1usize), ("10pct", 10), ("100pct", 100)] {
        let base = build_tree(0, "");
        let churned = build_tree(percent, "changed");
        let mut retained = RetainedTree::new();
        let now = Instant::now();
        retained.reconcile(&base.root, now);
        let mut use_churned = true;
        group.bench_function(format!("reconcile_{name}"), |b| {
            b.iter(|| {
                use_churned = !use_churned;
                let tree = if use_churned { &churned } else { &base };
                retained.reconcile(&tree.root, now)
            });
        });
    }
    group.finish();
}

criterion_group!(benches, bench_retained_tree);
criterion_main!(benches);
