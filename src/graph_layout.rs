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

    // Cycles: collapse strongly connected components, place each at or after
    // the max visited layer, then rank condensation successors after them.
    if visited < node_ids.len() {
        let fallback_layer = layer_of.values().copied().max().unwrap_or(0) + 1;
        let remaining: Vec<u64> = node_ids
            .iter()
            .copied()
            .filter(|id| in_deg.get(id).copied().unwrap_or(0) > 0)
            .collect();
        let allowed: std::collections::HashSet<u64> = remaining.iter().copied().collect();
        let mut indices: HashMap<u64, usize> = HashMap::new();
        let mut low: HashMap<u64, usize> = HashMap::new();
        let mut on_stack: std::collections::HashSet<u64> = std::collections::HashSet::new();
        let mut stack: Vec<u64> = Vec::new();
        let mut next_index = 0_usize;
        let mut components: Vec<Vec<u64>> = Vec::new();
        for &id in &remaining {
            if !indices.contains_key(&id) {
                tarjan_strongconnect(
                    id,
                    &adj,
                    &allowed,
                    &mut next_index,
                    &mut indices,
                    &mut low,
                    &mut stack,
                    &mut on_stack,
                    &mut components,
                );
            }
        }
        let mut component_of: HashMap<u64, usize> = HashMap::new();
        let mut component_layers: Vec<usize> = Vec::with_capacity(components.len());
        for (component_index, component) in components.iter().enumerate() {
            for &id in component {
                component_of.insert(id, component_index);
            }
            let base = component
                .iter()
                .map(|id| layer_of.get(id).copied().unwrap_or(0))
                .max()
                .unwrap_or(0)
                .max(fallback_layer);
            component_layers.push(base);
        }
        let mut condensation: Vec<(usize, usize)> = Vec::new();
        for &(u, v) in edges {
            if let (Some(&from), Some(&to)) = (component_of.get(&u), component_of.get(&v))
                && from != to
            {
                condensation.push((from, to));
            }
        }
        for _ in 0..components.len() {
            let mut changed = false;
            for &(from, to) in &condensation {
                let candidate = component_layers[from].saturating_add(1);
                if candidate > component_layers[to] {
                    component_layers[to] = candidate;
                    changed = true;
                }
            }
            if !changed {
                break;
            }
        }
        for (&node, &component) in &component_of {
            layer_of.insert(node, component_layers[component]);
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

#[allow(clippy::too_many_arguments)]
fn tarjan_strongconnect(
    v: u64,
    adj: &HashMap<u64, Vec<u64>>,
    allowed: &std::collections::HashSet<u64>,
    next_index: &mut usize,
    indices: &mut HashMap<u64, usize>,
    low: &mut HashMap<u64, usize>,
    stack: &mut Vec<u64>,
    on_stack: &mut std::collections::HashSet<u64>,
    components: &mut Vec<Vec<u64>>,
) {
    let v_index = *next_index;
    *next_index += 1;
    indices.insert(v, v_index);
    low.insert(v, v_index);
    stack.push(v);
    on_stack.insert(v);
    if let Some(nexts) = adj.get(&v) {
        for &w in nexts {
            if !allowed.contains(&w) {
                continue;
            }
            if !indices.contains_key(&w) {
                tarjan_strongconnect(
                    w,
                    adj,
                    allowed,
                    next_index,
                    indices,
                    low,
                    stack,
                    on_stack,
                    components,
                );
                let w_low = low.get(&w).copied().unwrap_or(usize::MAX);
                let v_low = low.get(&v).copied().unwrap_or(v_index);
                low.insert(v, v_low.min(w_low));
            } else if on_stack.contains(&w) {
                let w_index = indices.get(&w).copied().unwrap_or(usize::MAX);
                let v_low = low.get(&v).copied().unwrap_or(v_index);
                low.insert(v, v_low.min(w_index));
            }
        }
    }
    let v_low = low.get(&v).copied().unwrap_or(v_index);
    if v_low == v_index {
        let mut component = Vec::new();
        while let Some(w) = stack.pop() {
            on_stack.remove(&w);
            component.push(w);
            if w == v {
                break;
            }
        }
        components.push(component);
    }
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
