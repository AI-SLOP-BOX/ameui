//! #3290: Taffy layout hot-path benchmarks.
//!
//! Covers a flat 1,000-node list, a deeply nested flex/grid tree, and
//! incremental relayout after a single dirty node.

use ame_ui::layout::{FlexStyle, LayoutSize, LayoutTree, length};
use criterion::{Criterion, criterion_group, criterion_main};
use taffy::NodeId;

fn leaf_style() -> FlexStyle {
    FlexStyle {
        size: LayoutSize {
            width: length(120.0),
            height: length(24.0),
        },
        ..FlexStyle::default()
    }
}

fn flat_list(children: usize) -> (LayoutTree, NodeId, Vec<NodeId>) {
    let mut tree = LayoutTree::new();
    let nodes: Vec<NodeId> = (0..children)
        .map(|_| tree.new_leaf(leaf_style()).expect("leaf"))
        .collect();
    let root = tree
        .new_with_children(
            FlexStyle {
                flex_direction: taffy::FlexDirection::Column,
                ..FlexStyle::default()
            },
            &nodes,
        )
        .expect("root");
    (tree, root, nodes)
}

fn nested_tree(depth: usize, fanout: usize) -> (LayoutTree, NodeId) {
    let mut tree = LayoutTree::new();
    let mut current: Vec<NodeId> = (0..fanout)
        .map(|_| tree.new_leaf(leaf_style()).expect("leaf"))
        .collect();
    for level in 0..depth {
        let style = if level % 4 == 3 {
            FlexStyle {
                display: taffy::Display::Grid,
                ..FlexStyle::default()
            }
        } else {
            FlexStyle {
                flex_direction: if level % 2 == 0 {
                    taffy::FlexDirection::Row
                } else {
                    taffy::FlexDirection::Column
                },
                ..FlexStyle::default()
            }
        };
        let parent = tree.new_with_children(style, &current).expect("parent");
        current = vec![parent];
    }
    (tree, current[0])
}

fn bench_layout(c: &mut Criterion) {
    c.bench_function("layout/flat_list_1000", |b| {
        let (mut tree, root, _) = flat_list(1_000);
        b.iter(|| tree.compute(root, 1_200.0, 20_000.0).expect("compute"));
    });

    c.bench_function("layout/deep_nested_flex_grid", |b| {
        let (mut tree, root) = nested_tree(80, 4);
        b.iter(|| tree.compute(root, 1_200.0, 800.0).expect("compute"));
    });

    c.bench_function("layout/incremental_single_dirty", |b| {
        let (mut tree, root, nodes) = flat_list(1_000);
        tree.compute(root, 1_200.0, 20_000.0)
            .expect("initial layout");
        let mut index = 0usize;
        b.iter(|| {
            let node = nodes[index % nodes.len()];
            index += 1;
            tree.set_fixed_width(node, 121.0).expect("dirty node");
            tree.compute(root, 1_200.0, 20_000.0).expect("relayout");
        });
    });
}

criterion_group!(benches, bench_layout);
criterion_main!(benches);
