use super::*;

impl GraphModel {
    /// Pure connection check used by [`Self::connect`] and [`Self::rewire`].
    pub fn can_connect(&self, from: PortId, to: PortId) -> Result<(), ConnectError> {
        self.check_connect(from, to, None)
    }

    /// Validates then inserts a new edge.
    pub fn connect(&mut self, from: PortId, to: PortId) -> Result<EdgeId, ConnectError> {
        self.can_connect(from, to)?;
        let id = EdgeId(self.take_edge_id());
        self.edges.insert(id, Edge { id, from, to });
        Ok(id)
    }

    /// Replaces the endpoints of an existing edge. The edge being rewired is
    /// excluded from the duplicate and cycle checks, so rewiring `A->B` into
    /// `B->A` (when it is the only edge) is legal.
    pub fn rewire(&mut self, edge: EdgeId, from: PortId, to: PortId) -> Result<(), ConnectError> {
        if !self.edges.contains_key(&edge) {
            return Err(ConnectError::UnknownEdge {
                edge,
                reason: format!("unknown edge: {edge}"),
            });
        }
        self.check_connect(from, to, Some(edge))?;
        if let Some(e) = self.edges.get_mut(&edge) {
            e.from = from;
            e.to = to;
        }
        Ok(())
    }

    fn check_connect(
        &self,
        from: PortId,
        to: PortId,
        exclude: Option<EdgeId>,
    ) -> Result<(), ConnectError> {
        let (Some(src), Some(dst)) = (self.ports.get(&from), self.ports.get(&to)) else {
            let missing = if self.ports.contains_key(&from) {
                to
            } else {
                from
            };
            return Err(ConnectError::UnknownPort {
                port: missing,
                reason: format!("unknown port: {missing}"),
            });
        };

        if src.direction != PortDirection::Output || dst.direction != PortDirection::Input {
            return Err(ConnectError::InvalidDirection {
                reason: format!(
                    "invalid direction: source must be an output port (got {}) and destination an input port (got {})",
                    src.direction, dst.direction
                ),
            });
        }

        if !src.kind.compatible(dst.kind) {
            return Err(ConnectError::TypeMismatch {
                from,
                to,
                reason: format!(
                    "type mismatch: output port '{}' (type '{}') is not compatible with input port '{}' (type '{}')",
                    src.name, src.kind, dst.name, dst.kind
                ),
            });
        }

        if self
            .edges
            .values()
            .any(|e| Some(e.id) != exclude && e.from == from && e.to == to)
        {
            return Err(ConnectError::Duplicate {
                from,
                to,
                reason: format!("duplicate: an edge already connects port {from} to port {to}"),
            });
        }

        let from_node = src.owner;
        let to_node = dst.owner;
        if from_node == to_node || self.reaches(to_node, from_node, exclude) {
            return Err(ConnectError::Cycle {
                from: from_node,
                to: to_node,
                reason: format!(
                    "cycle: node {to_node} already reaches node {from_node}; adding this edge would close a directed loop"
                ),
            });
        }

        Ok(())
    }

    /// True when `start` can reach `target` through existing edges, ignoring
    /// the (possibly rewired) `exclude` edge.
    fn reaches(&self, start: NodeId, target: NodeId, exclude: Option<EdgeId>) -> bool {
        let mut stack = vec![start];
        let mut seen = BTreeSet::new();
        while let Some(node) = stack.pop() {
            if node == target {
                return true;
            }
            if !seen.insert(node) {
                continue;
            }
            for (id, edge) in &self.edges {
                if Some(*id) == exclude {
                    continue;
                }
                if let Some(src) = self.ports.get(&edge.from)
                    && src.owner == node
                    && let Some(dst) = self.ports.get(&edge.to)
                {
                    stack.push(dst.owner);
                }
            }
        }
        false
    }

    /// Node IDs whose boxes strictly overlap `rect`.
    pub fn visible_nodes(&self, rect: Rect) -> Vec<NodeId> {
        self.nodes
            .values()
            .filter(|n| rect.intersects(n.bounds()))
            .map(|n| n.id)
            .collect()
    }

    /// Edge IDs whose **both** endpoint nodes are visible in `rect`.
    pub fn visible_edges(&self, rect: Rect) -> Vec<EdgeId> {
        let visible: BTreeSet<NodeId> = self.visible_nodes(rect).into_iter().collect();
        self.edges
            .values()
            .filter(|e| match (self.ports.get(&e.from), self.ports.get(&e.to)) {
                (Some(f), Some(t)) => visible.contains(&f.owner) && visible.contains(&t.owner),
                _ => false,
            })
            .map(|e| e.id)
            .collect()
    }

    /// Union of all node boxes; empty when the graph has no nodes.
    pub fn content_bounds(&self) -> Rect {
        self.nodes
            .values()
            .map(|n| n.bounds())
            .fold(Rect::new(0.0, 0.0, 0.0, 0.0), |a, b| a.union(b))
    }

    /// Maps the current viewport into minimap coordinates (pure half of a
    /// minimap; painting is the host's job).
    pub fn minimap_viewport(&self, viewport: Rect, minimap: Size) -> Rect {
        minimap_map(self.content_bounds(), minimap, viewport)
    }
}

/// Uniform scale that fits `content` inside `minimap` while preserving aspect.
/// Returns `0.0` for an empty/degenerate input.
pub fn minimap_scale(content: Rect, minimap: Size) -> f32 {
    if content.is_empty()
        || !content.width.is_finite()
        || !content.height.is_finite()
        || !minimap.width.is_finite()
        || !minimap.height.is_finite()
        || minimap.width <= 0.0
        || minimap.height <= 0.0
    {
        return 0.0;
    }
    let scale = (minimap.width / content.width).min(minimap.height / content.height);
    if scale.is_finite() { scale } else { 0.0 }
}

/// Maps graph-space `rect` into a minimap of `minimap` size, letterboxing the
/// content box with an even margin on the capped axis.
pub fn minimap_map(content: Rect, minimap: Size, rect: Rect) -> Rect {
    let scale = minimap_scale(content, minimap);
    if scale <= 0.0 {
        return Rect::new(0.0, 0.0, 0.0, 0.0);
    }
    let margin_x = (minimap.width - content.width * scale) * 0.5;
    let margin_y = (minimap.height - content.height * scale) * 0.5;
    Rect::new(
        margin_x + (rect.x - content.x) * scale,
        margin_y + (rect.y - content.y) * scale,
        rect.width * scale,
        rect.height * scale,
    )
}
