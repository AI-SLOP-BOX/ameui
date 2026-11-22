//! REQ-545 — generic node / port / typed-edge graph editor core.
//!
//! A `std`-only algorithm slice for an editor whose host defines what nodes
//! and ports *mean* (audio routing, shaders, data flow, ...). No events,
//! Vello paint, `View`, layout or `.ame` here.
//!
//! * [`GraphModel::can_connect`] is pure and non-mutating: the host calls it
//!   before creating an edge and shows [`ConnectError::reason`]. It rejects
//!   bad direction, unknown ports, **type mismatch**, **duplicate** edges and
//!   **directed cycles**. The completion condition pins that the last two
//!   carry reasons and leave the model untouched.
//! * Editing: [`GraphModel::connect`], [`GraphModel::move_node`],
//!   [`GraphModel::duplicate_node`], [`GraphModel::delete_node`],
//!   [`GraphModel::rewire`], [`GraphModel::delete_edge`]. Node/port/edge IDs
//!   are never reused, even after deletion.
//! * [`GraphModel::visible_nodes`] / [`GraphModel::visible_edges`] form the
//!   draw set: a node is drawn iff its box intersects the viewport, an edge
//!   iff both endpoint nodes are visible. [`GraphModel::content_bounds`] plus
//!   [`minimap_map`] are the pure half of a minimap (host paints the result).
//!
//! Pins discriminate: insert-then-validate fails the unchanged-count halves;
//! ignoring `PortType::Any` fails the wildcard pin; skipping multi-hop paths
//! or failing to exclude the rewired edge fails the cycle pins; using centres
//! or drawing an edge with an offscreen endpoint fails the draw-set pin.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Default box size (logical px) given to a newly added node.
pub const DEFAULT_NODE_SIZE: Size = Size::new(160.0, 64.0);

/// Stable, never-reused identity of a node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct NodeId(pub u64);
/// Stable, never-reused identity of a port.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct PortId(pub u64);
/// Stable, never-reused identity of an edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct EdgeId(pub u64);

macro_rules! impl_id_display {
    ($t:ty) => {
        impl fmt::Display for $t {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(f, "{}({})", stringify!($t), self.0)
            }
        }
    };
}
impl_id_display!(NodeId);
impl_id_display!(PortId);
impl_id_display!(EdgeId);

/// A 2-D point in graph (logical) space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// Size of a node box in graph space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

impl Size {
    pub const fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

/// Axis-aligned rect in graph space. Empty when either extent is non-positive
/// or non-finite; empty rects intersect nothing.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn is_empty(self) -> bool {
        !(self.width.is_finite()
            && self.height.is_finite()
            && self.x.is_finite()
            && self.y.is_finite()
            && self.width > 0.0
            && self.height > 0.0)
    }

    /// Strict interior overlap: touching edges do **not** count as visible.
    pub fn intersects(self, other: Rect) -> bool {
        if self.is_empty() || other.is_empty() {
            return false;
        }
        self.x < other.x + other.width
            && other.x < self.x + self.width
            && self.y < other.y + other.height
            && other.y < self.y + self.height
    }

    /// Smallest rect containing both operands (empty operands are ignored).
    pub fn union(self, other: Rect) -> Rect {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        let x = self.x.min(other.x);
        let y = self.y.min(other.y);
        Rect::new(
            x,
            y,
            (self.x + self.width).max(other.x + other.width) - x,
            (self.y + self.height).max(other.y + other.height) - y,
        )
    }
}

/// Which end of a connection a port occupies.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PortDirection {
    /// An edge starts here.
    Output,
    /// An edge ends here.
    Input,
}

impl PortDirection {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Output => "output",
            Self::Input => "input",
        }
    }
}

impl fmt::Display for PortDirection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A port's declared type. `Any` is a wildcard that is compatible with every
/// type; two `Named` types are compatible only when their names are equal.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PortType {
    Any,
    Named(&'static str),
}

impl PortType {
    pub const fn named(name: &'static str) -> Self {
        Self::Named(name)
    }

    /// Symmetric compatibility: either side may be the `Any` wildcard.
    pub fn compatible(self, other: PortType) -> bool {
        match (self, other) {
            (Self::Any, _) | (_, Self::Any) => true,
            (Self::Named(a), Self::Named(b)) => a == b,
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Any => "any",
            Self::Named(name) => name,
        }
    }
}

impl fmt::Display for PortType {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Declaration for one port of a node.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PortSpec {
    pub name: String,
    pub kind: PortType,
    pub direction: PortDirection,
}

impl PortSpec {
    pub fn new(name: impl Into<String>, kind: PortType, direction: PortDirection) -> Self {
        Self {
            name: name.into(),
            kind,
            direction,
        }
    }

    pub fn input(name: impl Into<String>, kind: PortType) -> Self {
        Self::new(name, kind, PortDirection::Input)
    }

    pub fn output(name: impl Into<String>, kind: PortType) -> Self {
        Self::new(name, kind, PortDirection::Output)
    }
}

/// A concrete port stored in the model.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Port {
    pub id: PortId,
    pub owner: NodeId,
    pub name: String,
    pub kind: PortType,
    pub direction: PortDirection,
}

/// A node box with ordered ports.
#[derive(Debug, Clone, PartialEq)]
pub struct Node {
    pub id: NodeId,
    pub label: String,
    pub position: Point,
    pub size: Size,
    pub ports: Vec<PortId>,
}

impl Node {
    /// Box used for visibility tests and the minimap.
    pub fn bounds(&self) -> Rect {
        Rect::new(
            self.position.x,
            self.position.y,
            self.size.width,
            self.size.height,
        )
    }
}

/// A directed, typed connection between two ports.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Edge {
    pub id: EdgeId,
    pub from: PortId,
    pub to: PortId,
}

/// Why a connection was rejected. Every variant carries a human-readable
/// `reason` to show **before** the edge is created.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ConnectError {
    UnknownPort {
        port: PortId,
        reason: String,
    },
    InvalidDirection {
        reason: String,
    },
    TypeMismatch {
        from: PortId,
        to: PortId,
        reason: String,
    },
    Duplicate {
        from: PortId,
        to: PortId,
        reason: String,
    },
    Cycle {
        from: NodeId,
        to: NodeId,
        reason: String,
    },
    UnknownEdge {
        edge: EdgeId,
        reason: String,
    },
}

impl ConnectError {
    pub fn reason(&self) -> &str {
        match self {
            Self::UnknownPort { reason, .. }
            | Self::InvalidDirection { reason }
            | Self::TypeMismatch { reason, .. }
            | Self::Duplicate { reason, .. }
            | Self::Cycle { reason, .. }
            | Self::UnknownEdge { reason, .. } => reason,
        }
    }
}

impl fmt::Display for ConnectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.reason())
    }
}

impl std::error::Error for ConnectError {}

/// In-memory graph with monotonic, never-reused IDs.
#[derive(Debug, Clone, Default)]
pub struct GraphModel {
    nodes: BTreeMap<NodeId, Node>,
    ports: BTreeMap<PortId, Port>,
    edges: BTreeMap<EdgeId, Edge>,
    next_node: u64,
    next_port: u64,
    next_edge: u64,
}

impl GraphModel {
    pub fn new() -> Self {
        Self {
            next_node: 1,
            next_port: 1,
            next_edge: 1,
            ..Self::default()
        }
    }

    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    pub fn edge_count(&self) -> usize {
        self.edges.len()
    }

    pub fn node(&self, id: NodeId) -> Option<&Node> {
        self.nodes.get(&id)
    }

    pub fn port(&self, id: PortId) -> Option<&Port> {
        self.ports.get(&id)
    }

    pub fn edge(&self, id: EdgeId) -> Option<&Edge> {
        self.edges.get(&id)
    }

    pub fn nodes(&self) -> impl Iterator<Item = &Node> {
        self.nodes.values()
    }

    pub fn edges(&self) -> impl Iterator<Item = &Edge> {
        self.edges.values()
    }

    /// Adds a node and allocates fresh IDs for all its declared ports.
    pub fn add_node(
        &mut self,
        label: impl Into<String>,
        position: Point,
        ports: impl IntoIterator<Item = PortSpec>,
    ) -> NodeId {
        let id = NodeId(self.take_node_id());
        let mut port_ids = Vec::new();
        for spec in ports {
            let pid = PortId(self.take_port_id());
            self.ports.insert(
                pid,
                Port {
                    id: pid,
                    owner: id,
                    name: spec.name,
                    kind: spec.kind,
                    direction: spec.direction,
                },
            );
            port_ids.push(pid);
        }
        self.nodes.insert(
            id,
            Node {
                id,
                label: label.into(),
                position,
                size: DEFAULT_NODE_SIZE,
                ports: port_ids,
            },
        );
        id
    }

    /// Appends one port to an existing node. Returns `None` for an unknown node.
    pub fn add_port(&mut self, node: NodeId, spec: PortSpec) -> Option<PortId> {
        let pid = PortId(self.take_port_id());
        let node_mut = self.nodes.get_mut(&node)?;
        self.ports.insert(
            pid,
            Port {
                id: pid,
                owner: node,
                name: spec.name,
                kind: spec.kind,
                direction: spec.direction,
            },
        );
        node_mut.ports.push(pid);
        Some(pid)
    }

    /// Moves a node's top-left corner. No-op for an unknown node.
    pub fn move_node(&mut self, node: NodeId, position: Point) -> bool {
        match self.nodes.get_mut(&node) {
            Some(n) => {
                n.position = position;
                true
            }
            None => false,
        }
    }

    /// Clones a node (label, size, ports) at `position + offset`. Edges are not
    /// copied. All ports get fresh IDs.
    pub fn duplicate_node(&mut self, node: NodeId, offset: Point) -> Option<NodeId> {
        let src = self.nodes.get(&node)?.clone();
        let new_id = NodeId(self.take_node_id());
        let mut new_ports = Vec::with_capacity(src.ports.len());
        for old in src.ports {
            let (name, kind, direction) = {
                let p = self.ports.get(&old)?;
                (p.name.clone(), p.kind, p.direction)
            };
            let pid = PortId(self.take_port_id());
            self.ports.insert(
                pid,
                Port {
                    id: pid,
                    owner: new_id,
                    name,
                    kind,
                    direction,
                },
            );
            new_ports.push(pid);
        }
        self.nodes.insert(
            new_id,
            Node {
                id: new_id,
                label: src.label,
                position: Point::new(src.position.x + offset.x, src.position.y + offset.y),
                size: src.size,
                ports: new_ports,
            },
        );
        Some(new_id)
    }

    /// Deletes a node, its ports, and every edge touching those ports.
    pub fn delete_node(&mut self, node: NodeId) -> bool {
        let Some(n) = self.nodes.remove(&node) else {
            return false;
        };
        let doomed: BTreeSet<PortId> = n.ports.into_iter().collect();
        self.ports.retain(|id, _| !doomed.contains(id));
        self.edges
            .retain(|_, e| !doomed.contains(&e.from) && !doomed.contains(&e.to));
        true
    }

    /// Deletes one edge by ID.
    pub fn delete_edge(&mut self, edge: EdgeId) -> bool {
        self.edges.remove(&edge).is_some()
    }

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
                if let Some(src) = self.ports.get(&edge.from) {
                    if src.owner == node {
                        if let Some(dst) = self.ports.get(&edge.to) {
                            stack.push(dst.owner);
                        }
                    }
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

    fn take_node_id(&mut self) -> u64 {
        let id = self.next_node;
        self.next_node += 1;
        id
    }

    fn take_port_id(&mut self) -> u64 {
        let id = self.next_port;
        self.next_port += 1;
        id
    }

    fn take_edge_id(&mut self) -> u64 {
        let id = self.next_edge;
        self.next_edge += 1;
        id
    }
}

/// Uniform scale that fits `content` inside `minimap` while preserving aspect.
/// Returns `0.0` for an empty/degenerate input.
pub fn minimap_scale(content: Rect, minimap: Size) -> f32 {
    if content.is_empty() || minimap.width <= 0.0 || minimap.height <= 0.0 {
        return 0.0;
    }
    (minimap.width / content.width).min(minimap.height / content.height)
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

#[cfg(test)]
#[path = "graph_editor_tests.rs"]
mod graph_editor_tests;
