//! Layered DAG auto-layout for node graphs & flow editors (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

use std::collections::{HashMap, VecDeque};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LayoutNodePos {
    pub id: u64,
    pub layer: usize,
    pub x: f32,
    pub y: f32,
}

/// Computes a deterministic left-to-right layered DAG layout with topological ranking.
pub fn layout_layered_dag(
    node_ids: &[u64],
    edges: &[(u64, u64)],
    layer_spacing: f32,
    node_spacing: f32,
) -> Vec<LayoutNodePos> {
    if node_ids.is_empty() {
        return Vec::new();
    }
    let mut unique_ids = Vec::with_capacity(node_ids.len());
    let mut seen_ids = std::collections::HashSet::with_capacity(node_ids.len());
    for &id in node_ids {
        if seen_ids.insert(id) {
            unique_ids.push(id);
        }
    }
    let node_ids = unique_ids.as_slice();
    let layer_spacing = if layer_spacing.is_finite() {
        layer_spacing
    } else {
        1.0
    };
    let node_spacing = if node_spacing.is_finite() {
        node_spacing
    } else {
        1.0
    };
    let mut in_deg: HashMap<u64, usize> = node_ids.iter().map(|&id| (id, 0)).collect();
    let mut adj: HashMap<u64, Vec<u64>> = node_ids.iter().map(|&id| (id, Vec::new())).collect();
    for &(u, v) in edges {
        if u != v && in_deg.contains_key(&u) && in_deg.contains_key(&v) {
            adj.entry(u).or_default().push(v);
            *in_deg.entry(v).or_insert(0) += 1;
        }
    }

    let mut layer_of: HashMap<u64, usize> = node_ids.iter().map(|&id| (id, 0)).collect();
    let mut q: VecDeque<u64> = node_ids
        .iter()
        .copied()
        .filter(|id| in_deg.get(id).copied().unwrap_or(0) == 0)
        .collect();
    let mut visited = 0_usize;

    while let Some(u) = q.pop_front() {
        visited += 1;
        let u_layer = layer_of[&u];
        if let Some(nexts) = adj.get(&u) {
            for &v in nexts {
                let entry = layer_of.entry(v).or_insert(0);
                *entry = (*entry).max(u_layer + 1);
                if let Some(deg) = in_deg.get_mut(&v) {
                    *deg = deg.saturating_sub(1);
                    if *deg == 0 {
                        q.push_back(v);
                    }
                }
            }
        }
    }

    // Fallback for cycles: assign remaining nodes deterministically after max visited layer.
    if visited < node_ids.len() {
        let fallback_layer = layer_of.values().copied().max().unwrap_or(0) + 1;
        for &id in node_ids {
            if in_deg.get(&id).copied().unwrap_or(0) > 0 {
                layer_of.insert(id, fallback_layer);
            }
        }
    }

    let mut layers: HashMap<usize, Vec<u64>> = HashMap::new();
    for &id in node_ids {
        layers.entry(layer_of[&id]).or_default().push(id);
    }

    let lx = layer_spacing.max(40.0);
    let ny = node_spacing.max(24.0);
    let mut out = Vec::with_capacity(node_ids.len());
    for (layer, ids) in &layers {
        for (row, &id) in ids.iter().enumerate() {
            out.push(LayoutNodePos {
                id,
                layer: *layer,
                x: (*layer as f32) * lx,
                y: (row as f32) * ny,
            });
        }
    }
    out.sort_by_key(|p| (p.layer, p.id));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dag_layout_assigns_monotonic_layers_and_distinct_positions() {
        let nodes = [1, 2, 3, 4];
        let edges = [(1, 2), (1, 3), (2, 4), (3, 4)];
        let layout = layout_layered_dag(&nodes, &edges, 160.0, 80.0);
        assert_eq!(layout.len(), 4);
        let l1 = layout.iter().find(|n| n.id == 1).unwrap();
        let l2 = layout.iter().find(|n| n.id == 2).unwrap();
        let l4 = layout.iter().find(|n| n.id == 4).unwrap();
        assert_eq!(l1.layer, 0);
        assert_eq!(l2.layer, 1);
        assert_eq!(l4.layer, 2);
        assert!(l4.x > l2.x && l2.x > l1.x);
    }
}
