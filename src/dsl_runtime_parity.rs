//! REQ-560 — `.ame` declarations vs. runtime capabilities for the three
//! wrapper modifiers that used to be parse-only.
//!
//! This module is the **pure model** side of the slice: it names the three
//! declarations, the `ViewKind`/accessibility surface they lower into, and
//! exposes a read-only query over a built [`ViewTree`]. The lowering itself
//! lives in `lang::lower::widgets::modifiers` and uses the marker constants
//! exported here, so the two sides cannot drift silently.
//!
//! Why a marker: adding dedicated `ViewKind` variants would force a wire/schema
//! bump and renderer/hit-test changes across many crates. The reserved
//! `ViewKind::Cursor` marker is an existing single-child node that carries a
//! string identity without painting or changing layout; the declaration's
//! options ride on `ViewNode::accessibility.name`. Hosts can therefore answer
//! "was this declaration lowered, and with what arguments?" from
//! `AmeRuntime::view_tree()` alone. Since the original audit the markers also
//! drive runtime behaviour: `focus_scopes` feeds Tab/arrow trapping,
//! `transformable_marker` yields a clamped handle state + real handle paint,
//! and `shared_element_bindings` feeds the hero scene matcher.
//!
//! Everything in this module is pure (`std`-only, no renderer or clock), so the
//! behaviour can be pinned by unit tests without a GUI.

use std::fmt;

use crate::view::{AccessibilityRole, NodePath, ViewId, ViewKind, ViewNode, ViewTree};

/// Reserved `ViewKind::Cursor` names emitted by the lowering. Kept short and
/// `[a-zA-Z0-9_-]`-only so the view builder's cursor-name validation accepts
/// them (REQ-560).
pub const FOCUS_SCOPE_MARKER: &str = "ame_focus_scope";
pub const TRANSFORMABLE_MARKER: &str = "ame_transformable";
pub const TOOLTIP_MARKER: &str = "ame_tooltip";
/// Emitted by `.shared_element("key")`; the key is carried in the marker's
/// accessibility name, e.g. `shared_element key=hero_banner`.
pub const SHARED_ELEMENT_MARKER: &str = "ame_shared_element";

/// The three `.ame` wrapper declarations covered by REQ-560.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum DeclarationKind {
    FocusScope,
    Transformable,
    Tooltip,
}

impl DeclarationKind {
    pub const ALL: [Self; 3] = [Self::FocusScope, Self::Transformable, Self::Tooltip];

    /// The modifier spelling in `.ame` source.
    pub fn source_name(self) -> &'static str {
        match self {
            Self::FocusScope => ".focus_scope(...)",
            Self::Transformable => ".transformable(...)",
            Self::Tooltip => ".tooltip(...)",
        }
    }

    /// The reserved `ViewKind::Cursor` name the lowering must emit.
    pub const fn marker_name(self) -> &'static str {
        match self {
            Self::FocusScope => FOCUS_SCOPE_MARKER,
            Self::Transformable => TRANSFORMABLE_MARKER,
            Self::Tooltip => TOOLTIP_MARKER,
        }
    }

    /// Screen-reader role attached to the marker node. Group denotes a scope
    /// boundary (focus/transform); Status denotes a hover hint (tooltip).
    pub const fn role(self) -> AccessibilityRole {
        match self {
            Self::FocusScope | Self::Transformable => AccessibilityRole::Group,
            Self::Tooltip => AccessibilityRole::Status,
        }
    }
}

impl fmt::Display for DeclarationKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.source_name())
    }
}

/// Immutable description of the declaration -> runtime mapping. The pin uses
/// this table to prove all three declarations are covered, while `query`
/// proves the corresponding nodes really exist in a built tree.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct CapabilityMapping {
    pub declaration: DeclarationKind,
    pub view_kind: &'static str,
    pub marker: &'static str,
    pub role: AccessibilityRole,
}

impl CapabilityMapping {
    pub(crate) const fn new(declaration: DeclarationKind) -> Self {
        Self {
            view_kind: "ViewKind::Cursor",
            marker: declaration.marker_name(),
            role: declaration.role(),
            declaration,
        }
    }
}

/// Canonical mapping table — one row per REQ-560 declaration.
pub fn mappings() -> [CapabilityMapping; 3] {
    [
        CapabilityMapping::new(DeclarationKind::FocusScope),
        CapabilityMapping::new(DeclarationKind::Transformable),
        CapabilityMapping::new(DeclarationKind::Tooltip),
    ]
}

/// A declaration instance recovered from a runtime view tree.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeCapability {
    pub declaration: DeclarationKind,
    /// Lowered `ViewId` of the marker node.
    pub id: crate::view::ViewId,
    /// Marker name found on the `ViewKind::Cursor` node.
    pub marker: String,
    /// Role carried by the marker node.
    pub role: Option<AccessibilityRole>,
    /// Declaration options, carried in `ViewNode::accessibility.name`.
    pub detail: String,
}

impl RuntimeCapability {
    fn new(node: &ViewNode, declaration: DeclarationKind, name: &str) -> Self {
        let (role, detail) = node
            .accessibility
            .as_ref()
            .map(|a| (a.role, a.name.clone().unwrap_or_default()))
            .unwrap_or((None, String::new()));
        Self {
            declaration,
            id: node.id,
            marker: name.to_owned(),
            role,
            detail,
        }
    }
}

fn capability_from_modifiers(
    node: &ViewNode,
    declaration: DeclarationKind,
) -> Option<RuntimeCapability> {
    let bag = node.modifiers.as_deref()?;
    let detail = match declaration {
        DeclarationKind::FocusScope => bag
            .focus_scope
            .as_ref()
            .map(crate::widget_markers::encode)?,
        DeclarationKind::Transformable => bag
            .transformable
            .as_ref()
            .map(crate::widget_markers::encode)?,
        DeclarationKind::Tooltip => bag.tooltip.as_ref().map(crate::widget_markers::encode)?,
    };
    Some(RuntimeCapability {
        declaration,
        id: node.id,
        marker: declaration.marker_name().to_owned(),
        role: Some(declaration.role()),
        detail,
    })
}

fn node_capabilities(node: &ViewNode) -> Vec<RuntimeCapability> {
    let mut caps = Vec::new();
    for declaration in DeclarationKind::ALL {
        if let Some(cap) = capability_from_modifiers(node, declaration) {
            caps.push(cap);
        }
    }
    if caps.is_empty()
        && let ViewKind::Cursor { name } = &node.kind
        && let Some(declaration) = DeclarationKind::ALL
            .iter()
            .copied()
            .find(|kind| kind.marker_name() == name)
    {
        caps.push(RuntimeCapability::new(node, declaration, name));
    }
    caps
}

fn matches_marker(node: &ViewNode, marker: &str) -> Option<RuntimeCapability> {
    if let Some(declaration) = DeclarationKind::ALL
        .iter()
        .copied()
        .find(|kind| kind.marker_name() == marker)
        && let Some(cap) = capability_from_modifiers(node, declaration)
    {
        return Some(cap);
    }
    if let ViewKind::Cursor { name } = &node.kind
        && name == marker
    {
        let declaration = DeclarationKind::ALL
            .iter()
            .copied()
            .find(|kind| kind.marker_name() == marker)?;
        return Some(RuntimeCapability::new(node, declaration, name));
    }
    node.children
        .iter()
        .find_map(|child| matches_marker(child, marker))
}

/// Query a built tree for one lowered declaration. `None` means the source
/// declaration was not lowered (or was lowered into a different surface).
pub fn query(tree: &ViewTree, declaration: DeclarationKind) -> Option<RuntimeCapability> {
    matches_marker(&tree.root, declaration.marker_name())
}

/// Query every lowered REQ-560 declaration, in source/preorder order.
pub fn query_all(tree: &ViewTree) -> Vec<RuntimeCapability> {
    fn visit(node: &ViewNode, out: &mut Vec<RuntimeCapability>) {
        out.extend(node_capabilities(node));
        for child in &node.children {
            visit(child, out);
        }
    }
    let mut out = Vec::new();
    visit(&tree.root, &mut out);
    out
}

// ---------------------------------------------------------------------------
// focus_scope: pure trap model
// ---------------------------------------------------------------------------

/// `true` when `focus` is `scope` itself or one of its descendants. Structural
/// identities are path prefixes: a marker's wrapped subtree keeps the marker's
/// segments, so a plain prefix test is the whole containment rule.
pub fn scope_contains(focus: &NodePath, scope: &NodePath) -> bool {
    focus.segments.starts_with(&scope.segments)
}

/// Innermost declared scope containing `focus`; ties resolve to the first
/// declaration. `None` means the focus target is outside every declared scope,
/// in which case default (untrapped) navigation applies.
pub fn innermost_scope<'a>(focus: &NodePath, scopes: &'a [NodePath]) -> Option<&'a NodePath> {
    scopes
        .iter()
        .filter(|scope| scope_contains(focus, scope))
        .max_by_key(|scope| scope.segments.len())
}

/// Options carried by a `.focus_scope(trap: ...)` marker. `trap: false`
/// registers the boundary for queries but deliberately does not capture Tab.
pub fn focus_scope_trap_enabled(detail: &str) -> bool {
    if let Some(marker) =
        crate::widget_markers::decode::<crate::widget_markers::FocusScopeMarker>(detail)
    {
        return marker.trap;
    }
    detail
        .split_whitespace()
        .find_map(|token| token.strip_prefix("trap="))
        .is_some_and(|value| value != "false")
}

/// Focusable target indices inside `scope` (all of them when `scope` is
/// `None`). Used by both Tab and arrow navigation.
pub fn filter_focus_indices(targets: &[NodePath], scope: Option<&NodePath>) -> Vec<usize> {
    targets
        .iter()
        .enumerate()
        .filter(|(_, target)| scope.is_none_or(|s| scope_contains(target, s)))
        .map(|(index, _)| index)
        .collect()
}

/// Index of the next focus target in a cyclic ring. `None` (empty ring) stays
/// `None`; a `current` outside the ring behaves like "no focus" and starts at
/// the first target forwards / the last target backwards.
pub fn cycle_focus_index(current: Option<usize>, len: usize, reverse: bool) -> Option<usize> {
    if len == 0 {
        return None;
    }
    let index = current.filter(|index| *index < len);
    Some(match (index, reverse) {
        (Some(0), true) => len - 1,
        (Some(index), true) => index - 1,
        (Some(index), false) => (index + 1) % len,
        (None, true) => len - 1,
        (None, false) => 0,
    })
}

/// Every trapping `.focus_scope` marker path in a built tree, in preorder.
pub fn focus_scopes(tree: &ViewTree) -> Vec<NodePath> {
    fn visit(node: &ViewNode, out: &mut Vec<NodePath>) {
        if let Some(scope) = node.modifiers.as_deref().and_then(|m| m.focus_scope) {
            if scope.trap {
                out.push(node.identity.clone());
            }
        } else if let ViewKind::Cursor { name } = &node.kind
            && name == FOCUS_SCOPE_MARKER
            && node
                .accessibility
                .as_ref()
                .and_then(|a| a.name.as_deref())
                .is_some_and(focus_scope_trap_enabled)
        {
            out.push(node.identity.clone());
        }
        for child in &node.children {
            visit(child, out);
        }
    }
    let mut out = Vec::new();
    visit(&tree.root, &mut out);
    out
}

// ---------------------------------------------------------------------------
// transformable: pure handle state
// ---------------------------------------------------------------------------

/// Which handle the declaration asked to expose. Corner anchors are also used
/// by the renderer to place the real (filled) handle squares.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TransformHandleKind {
    NorthWest,
    NorthEast,
    SouthWest,
    SouthEast,
    Rotate,
}

impl TransformHandleKind {
    pub fn parse(token: &str) -> Option<Self> {
        match token.trim().to_ascii_lowercase().as_str() {
            "nw" | "north_west" => Some(Self::NorthWest),
            "ne" | "north_east" => Some(Self::NorthEast),
            "sw" | "south_west" => Some(Self::SouthWest),
            "se" | "south_east" => Some(Self::SouthEast),
            "rotate" | "rotation" => Some(Self::Rotate),
            _ => None,
        }
    }

    /// Point on the marked node's measured rect that owns this handle.
    pub fn anchor(self, x: f32, y: f32, width: f32, height: f32) -> (f32, f32) {
        let x = if x.is_finite() { x } else { 0.0 };
        let y = if y.is_finite() { y } else { 0.0 };
        let width = if width.is_finite() {
            width.max(0.0)
        } else {
            0.0
        };
        let height = if height.is_finite() {
            height.max(0.0)
        } else {
            0.0
        };
        match self {
            Self::NorthWest => (x, y),
            Self::NorthEast => (x + width, y),
            Self::SouthWest => (x, y + height),
            Self::SouthEast => (x + width, y + height),
            Self::Rotate => (x + width * 0.5, y - 12.0),
        }
    }
}

/// Options recovered from a lowered `.transformable(...)` declaration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TransformSpec {
    pub handles: Vec<TransformHandleKind>,
    pub preserve_aspect: bool,
    pub snap_grid: Option<u32>,
}

/// Parse `transformable handles=nw,se preserve_aspect=true snap_grid=8`.
/// Unknown handle tokens are dropped rather than invalidating the whole spec.
pub fn parse_transformable_detail(detail: &str) -> Option<TransformSpec> {
    if let Some(marker) =
        crate::widget_markers::decode::<crate::widget_markers::TransformableMarker>(detail)
    {
        let handles = marker
            .handles
            .iter()
            .filter_map(|name| TransformHandleKind::parse(name))
            .collect();
        return Some(TransformSpec {
            handles,
            preserve_aspect: marker.preserve_aspect,
            snap_grid: marker.snap_grid,
        });
    }
    let body = detail.strip_prefix("transformable ")?;
    let mut handles = Vec::new();
    let mut preserve_aspect = false;
    let mut snap_grid = None;
    for token in body.split_whitespace() {
        if let Some(list) = token.strip_prefix("handles=") {
            handles.extend(list.split(',').filter_map(TransformHandleKind::parse));
        } else if token == "preserve_aspect=true" {
            preserve_aspect = true;
        } else if let Some(value) = token.strip_prefix("snap_grid=") {
            snap_grid = value.parse::<u32>().ok();
        }
    }
    Some(TransformSpec {
        handles,
        preserve_aspect,
        snap_grid,
    })
}

pub const MIN_TRANSFORM_SCALE: f32 = 0.05;
pub const MAX_TRANSFORM_SCALE: f32 = 16.0;
pub const MAX_TRANSFORM_OFFSET: f32 = 1_000_000.0;

/// Finite-safe clamp of a floating value (NaN becomes `fallback`).
pub fn finite_or(value: f32, fallback: f32) -> f32 {
    if value.is_finite() { value } else { fallback }
}

/// Snap a coordinate to the nearest multiple of `grid`; `None`/zero is a
/// no-op. Negative coordinates snap symmetrically.
pub fn snap_to_grid(value: f32, grid: Option<u32>) -> f32 {
    match grid {
        Some(grid) if grid > 0 => {
            let step = f64::from(grid);
            let snapped = (f64::from(finite_or(value, 0.0)) / step).round() * step;
            snapped.clamp(
                f64::from(-MAX_TRANSFORM_OFFSET),
                f64::from(MAX_TRANSFORM_OFFSET),
            ) as f32
        }
        _ => finite_or(value, 0.0),
    }
}

/// Normalize a rotation into `(-180, 180]`; NaN becomes `0`.
pub fn normalize_angle(degrees: f32) -> f32 {
    let degrees = finite_or(degrees, 0.0) % 360.0;
    if degrees <= -180.0 {
        degrees + 360.0
    } else if degrees > 180.0 {
        degrees - 360.0
    } else {
        degrees
    }
}

/// Clamped, observable transform-handle state for a marked node. Position is
/// finite and bounded; scale is `0.05..=16`; rotation is `(-180, 180]`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransformHandle {
    pub x: f32,
    pub y: f32,
    pub scale: f32,
    pub rotation_deg: f32,
}

impl TransformHandle {
    pub const IDENTITY: Self = Self {
        x: 0.0,
        y: 0.0,
        scale: 1.0,
        rotation_deg: 0.0,
    };

    /// Build a handle, clamping every field through the pure rules below.
    pub fn new(x: f32, y: f32, scale: f32, rotation_deg: f32) -> Self {
        Self {
            x: finite_or(x, 0.0).clamp(-MAX_TRANSFORM_OFFSET, MAX_TRANSFORM_OFFSET),
            y: finite_or(y, 0.0).clamp(-MAX_TRANSFORM_OFFSET, MAX_TRANSFORM_OFFSET),
            scale: finite_or(scale, 1.0).clamp(MIN_TRANSFORM_SCALE, MAX_TRANSFORM_SCALE),
            rotation_deg: normalize_angle(rotation_deg),
        }
    }

    /// Apply a pointer delta, snapping when the declaration requested a grid.
    pub fn translated(self, dx: f32, dy: f32, spec: &TransformSpec) -> Self {
        Self::new(
            snap_to_grid(self.x + finite_or(dx, 0.0), spec.snap_grid),
            snap_to_grid(self.y + finite_or(dy, 0.0), spec.snap_grid),
            self.scale,
            self.rotation_deg,
        )
    }

    /// Multiply scale (e.g. from a corner drag), clamped to the legal range.
    pub fn scaled(self, factor: f32) -> Self {
        Self::new(
            self.x,
            self.y,
            self.scale * finite_or(factor, 1.0),
            self.rotation_deg,
        )
    }

    /// Rotate by a delta, normalized around the wrap point.
    pub fn rotated(self, delta_deg: f32) -> Self {
        Self::new(
            self.x,
            self.y,
            self.scale,
            normalize_angle(self.rotation_deg + finite_or(delta_deg, 0.0)),
        )
    }
}

/// Handle state + declared options for a marker node measured at
/// `[x, y, width, height]`. `None` for any other node, so the renderer can call
/// this on every `ViewKind::Cursor` without changing default behaviour.
pub fn transformable_marker(
    node: &ViewNode,
    bounds: [f32; 4],
) -> Option<(TransformSpec, TransformHandle)> {
    if let Some(marker) = node
        .modifiers
        .as_deref()
        .and_then(|m| m.transformable.as_ref())
    {
        let handles = marker
            .handles
            .iter()
            .filter_map(|name| TransformHandleKind::parse(name))
            .collect();
        let spec = TransformSpec {
            handles,
            preserve_aspect: marker.preserve_aspect,
            snap_grid: marker.snap_grid,
        };
        return Some((spec, TransformHandle::new(bounds[0], bounds[1], 1.0, 0.0)));
    }
    if !matches!(&node.kind, ViewKind::Cursor { name } if name == TRANSFORMABLE_MARKER) {
        return None;
    }
    let detail = node.accessibility.as_ref()?.name.as_deref()?;
    let spec = parse_transformable_detail(detail)?;
    Some((spec, TransformHandle::new(bounds[0], bounds[1], 1.0, 0.0)))
}

// ---------------------------------------------------------------------------
// shared_element: bridge into the pure hero matcher
// ---------------------------------------------------------------------------

/// One `.shared_element("key")` instance recovered from a built tree.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SharedElementBinding {
    pub id: ViewId,
    pub identity: NodePath,
    pub key: String,
}

/// Parse the stable id from a lowered marker's accessibility name.
pub fn parse_shared_element_detail(detail: &str) -> Option<String> {
    if let Some(marker) =
        crate::widget_markers::decode::<crate::widget_markers::SharedElementMarker>(detail)
    {
        return (!marker.key.is_empty()).then_some(marker.key);
    }
    let key = detail.strip_prefix("shared_element key=")?;
    (!key.is_empty()).then(|| key.to_owned())
}

/// Every shared-element marker in a built tree, in preorder.
pub fn shared_element_bindings(tree: &ViewTree) -> Vec<SharedElementBinding> {
    fn visit(node: &ViewNode, out: &mut Vec<SharedElementBinding>) {
        if let Some(marker) = node
            .modifiers
            .as_deref()
            .and_then(|m| m.shared_element.as_ref())
        {
            if !marker.key.is_empty() {
                out.push(SharedElementBinding {
                    id: node.id,
                    identity: node.identity.clone(),
                    key: marker.key.clone(),
                });
            }
        } else if let ViewKind::Cursor { name } = &node.kind
            && name == SHARED_ELEMENT_MARKER
            && let Some(key) = node
                .accessibility
                .as_ref()
                .and_then(|a| a.name.as_deref())
                .and_then(parse_shared_element_detail)
        {
            out.push(SharedElementBinding {
                id: node.id,
                identity: node.identity.clone(),
                key,
            });
        }
        for child in &node.children {
            visit(child, out);
        }
    }
    let mut out = Vec::new();
    visit(&tree.root, &mut out);
    out
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod modifier_bag_tests {
    use super::*;
    use crate::view::{ModifierBag, View};
    use crate::widget_markers::{
        FocusScopeMarker, SharedElementMarker, TooltipMarkerSpec, TransformableMarker,
    };
    use std::sync::Arc;

    #[test]
    fn modifier_bag_slot_resolves_without_cursor_marker_and_round_trips_serde() {
        let mut tree = View::Text("Hello".to_owned())
            .build()
            .expect("text tree builds")
            .tree;
        tree.root.modifiers = Some(Arc::new(ModifierBag {
            focus_scope: Some(FocusScopeMarker { trap: true }),
            transformable: Some(TransformableMarker {
                handles: vec!["nw".to_owned(), "se".to_owned()],
                preserve_aspect: true,
                snap_grid: Some(8),
            }),
            tooltip: Some(TooltipMarkerSpec {
                text: "Inspect".to_owned(),
                shortcut: None,
                delay_ms: Some(150),
            }),
            shared_element: Some(SharedElementMarker {
                key: "hero".to_owned(),
            }),
            ..Default::default()
        }));

        let caps = query_all(&tree);
        assert_eq!(caps.len(), 3);
        assert!(query(&tree, DeclarationKind::FocusScope).is_some());
        assert_eq!(focus_scopes(&tree), vec![tree.root.identity.clone()]);
        let (spec, handle) =
            transformable_marker(&tree.root, [12.0, 24.0, 100.0, 50.0]).expect("transformable");
        assert!(spec.preserve_aspect);
        assert_eq!(spec.snap_grid, Some(8));
        assert_eq!(handle.x, 12.0);
        assert_eq!(handle.y, 24.0);
        let shared = shared_element_bindings(&tree);
        assert_eq!(shared.len(), 1);
        assert_eq!(shared[0].key, "hero");

        let json = serde_json::to_string(&tree.root).expect("serialize ViewNode");
        let decoded: ViewNode = serde_json::from_str(&json).expect("deserialize ViewNode");
        assert_eq!(decoded.modifiers, tree.root.modifiers);
    }
}
