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

fn matches_marker(node: &ViewNode, marker: &str) -> Option<RuntimeCapability> {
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
        if let ViewKind::Cursor { name } = &node.kind
            && let Some(declaration) = DeclarationKind::ALL
                .iter()
                .copied()
                .find(|kind| kind.marker_name() == name)
        {
            out.push(RuntimeCapability::new(node, declaration, name));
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
    if let Some(marker) = crate::widget_markers::decode::<crate::widget_markers::FocusScopeMarker>(detail) {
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
        if let ViewKind::Cursor { name } = &node.kind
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
    if let Some(marker) = crate::widget_markers::decode::<crate::widget_markers::TransformableMarker>(detail) {
        let handles = marker.handles.iter().filter_map(|name| TransformHandleKind::parse(name)).collect();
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
            snapped.clamp(f64::from(-MAX_TRANSFORM_OFFSET), f64::from(MAX_TRANSFORM_OFFSET)) as f32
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
            x: finite_or(x, 0.0)
                .clamp(-MAX_TRANSFORM_OFFSET, MAX_TRANSFORM_OFFSET),
            y: finite_or(y, 0.0)
                .clamp(-MAX_TRANSFORM_OFFSET, MAX_TRANSFORM_OFFSET),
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
        Self::new(self.x, self.y, self.scale * finite_or(factor, 1.0), self.rotation_deg)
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
    if let Some(marker) = crate::widget_markers::decode::<crate::widget_markers::SharedElementMarker>(detail) {
        return (!marker.key.is_empty()).then_some(marker.key);
    }
    let key = detail.strip_prefix("shared_element key=")?;
    (!key.is_empty()).then(|| key.to_owned())
}

/// Every shared-element marker in a built tree, in preorder.
pub fn shared_element_bindings(tree: &ViewTree) -> Vec<SharedElementBinding> {
    fn visit(node: &ViewNode, out: &mut Vec<SharedElementBinding>) {
        if let ViewKind::Cursor { name } = &node.kind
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
mod tests {
    use super::*;

    #[test]
    fn mapping_covers_each_declaration_once_with_distinct_markers() {
        assert_eq!(mappings().len(), DeclarationKind::ALL.len());
        let mut markers = std::collections::BTreeSet::new();
        for mapping in mappings() {
            assert!(DeclarationKind::ALL.contains(&mapping.declaration));
            assert_eq!(mapping.marker, mapping.declaration.marker_name());
            assert_eq!(mapping.role, mapping.declaration.role());
            assert_eq!(mapping.view_kind, "ViewKind::Cursor");
            assert!(
                mapping
                    .marker
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                && mapping.marker.len() <= 64,
                "marker must satisfy View::Cursor validation"
            );
            assert!(markers.insert(mapping.marker), "duplicate marker");
        }
    }

    fn path(slots: &[u32]) -> NodePath {
        use crate::view::NodePathSegment;
        NodePath {
            segments: slots
                .iter()
                .copied()
                .map(NodePathSegment::Slot)
                .collect(),
        }
    }

    #[test]
    fn scope_contains_is_prefix_containment() {
        assert!(scope_contains(&path(&[1, 2, 3]), &path(&[1, 2])));
        assert!(scope_contains(&path(&[1, 2]), &path(&[1, 2])));
        assert!(!scope_contains(&path(&[1]), &path(&[1, 2])));
        assert!(!scope_contains(&path(&[1, 3]), &path(&[1, 2])));
        assert!(scope_contains(&path(&[9]), &NodePath::default()), "root contains all");
    }

    #[test]
    fn innermost_scope_prefers_the_deepest_match() {
        let scopes = vec![path(&[1]), path(&[1, 2]), path(&[3])];
        assert_eq!(innermost_scope(&path(&[1, 2, 5]), &scopes), Some(&scopes[1]));
        assert_eq!(innermost_scope(&path(&[4]), &scopes), None);
    }

    #[test]
    fn focus_indices_and_cycle_wrap_inside_a_scope() {
        let targets = vec![path(&[0]), path(&[1, 0]), path(&[1, 1]), path(&[2])];
        assert_eq!(
            filter_focus_indices(&targets, Some(&path(&[1]))),
            vec![1, 2]
        );
        assert_eq!(filter_focus_indices(&targets, None), vec![0, 1, 2, 3]);
        assert_eq!(cycle_focus_index(Some(1), 2, false), Some(0));
        assert_eq!(cycle_focus_index(Some(0), 2, true), Some(1));
        assert_eq!(cycle_focus_index(None, 2, false), Some(0));
        assert_eq!(cycle_focus_index(None, 2, true), Some(1));
        assert_eq!(cycle_focus_index(Some(0), 0, false), None);
    }

    #[test]
    fn focus_scope_trap_flag_is_honoured() {
        assert!(focus_scope_trap_enabled("focus_scope trap=true"));
        assert!(!focus_scope_trap_enabled("focus_scope trap=false"));
    }

    #[test]
    fn transformable_detail_drives_handle_kinds_and_grid() {
        let spec = parse_transformable_detail(
            "transformable handles=nw,se,rotate preserve_aspect=true snap_grid=8",
        )
        .expect("detail parses");
        assert_eq!(
            spec.handles,
            vec![
                TransformHandleKind::NorthWest,
                TransformHandleKind::SouthEast,
                TransformHandleKind::Rotate,
            ]
        );
        assert!(spec.preserve_aspect);
        assert_eq!(spec.snap_grid, Some(8));
        assert_eq!(
            TransformHandleKind::SouthEast.anchor(10.0, 20.0, 100.0, 50.0),
            (110.0, 70.0)
        );
    }

    #[test]
    fn transform_handle_clamps_preserves_finiteness_and_snaps() {
        let handle = TransformHandle::new(f32::NAN, 3.0, 1000.0, 725.0);
        assert_eq!(handle.x, 0.0);
        assert_eq!(handle.scale, MAX_TRANSFORM_SCALE);
        assert!(handle.rotation_deg > 0.0 && handle.rotation_deg <= 180.0);
        assert_eq!(snap_to_grid(11.0, Some(8)), 8.0);
        assert_eq!(snap_to_grid(-11.0, Some(8)), -8.0);
        assert_eq!(snap_to_grid(11.0, None), 11.0);
        let spec = TransformSpec {
            handles: vec![TransformHandleKind::NorthWest],
            preserve_aspect: false,
            snap_grid: Some(8),
        };
        let moved = TransformHandle::IDENTITY.translated(7.0, -7.0, &spec);
        assert_eq!((moved.x, moved.y), (8.0, -8.0));
        assert_eq!(TransformHandle::IDENTITY.scaled(0.001).scale, MIN_TRANSFORM_SCALE);
        assert_eq!(TransformHandle::IDENTITY.rotated(190.0).rotation_deg, -170.0);
    }

    #[test]
    fn shared_element_detail_recovers_stable_id() {
        assert_eq!(
            parse_shared_element_detail("shared_element key=hero_banner").as_deref(),
            Some("hero_banner")
        );
        assert_eq!(parse_shared_element_detail("shared_element key="), None);
        assert_eq!(parse_shared_element_detail("tooltip text=x"), None);
    }

    fn marker_tree() -> ViewTree {
        let source = r#"
app MarkerProbe {
  window { title: "probe" size: 400, 300 min_size: 240, 160 }
  view {
    VStack(spacing: 8) {
      Text("probe")
        .focus_scope(trap: true)
        .transformable(handles: [se], preserve_aspect: preserve, snap_grid: 8)
        .shared_element("hero_key")
    }
  }
}
"#;
        let runtime = crate::lang::compile("marker_probe.ame", source)
            .unwrap_or_else(|error| panic!("compiles: {error}"));
        runtime.view_tree().expect("lowers")
    }

    #[test]
    fn all_three_semantic_markers_survive_lowering() {
        let tree = marker_tree();
        let focus = query(&tree, DeclarationKind::FocusScope).expect("focus marker");
        assert!(focus_scope_trap_enabled(&focus.detail));
        let transform = query(&tree, DeclarationKind::Transformable).expect("transform marker");
        let spec = parse_transformable_detail(&transform.detail).expect("transform detail");
        assert_eq!(spec.handles, vec![TransformHandleKind::SouthEast]);
        assert_eq!(spec.snap_grid, Some(8));
        let bindings = shared_element_bindings(&tree);
        assert_eq!(bindings.len(), 1);
        assert_eq!(bindings[0].key, "hero_key");
        let marker_node = tree.node(bindings[0].id).expect("binding points at node");
        assert!(matches!(
            marker_node.kind,
            ViewKind::Cursor { ref name } if name == SHARED_ELEMENT_MARKER
        ));
        assert_eq!(focus_scopes(&tree), vec![focus_scope_of(&tree)]);
        let marker_node = tree.node(transform.id).expect("transform node");
        assert!(
            transformable_marker(marker_node, [10.0, 20.0, 30.0, 40.0]).is_some(),
            "renderer bridge exposes a handle for the marked node"
        );
    }

    fn focus_scope_of(tree: &ViewTree) -> NodePath {
        let mut found = None;
        fn visit(node: &ViewNode, out: &mut Option<NodePath>) {
            if matches!(&node.kind, ViewKind::Cursor { name } if name == FOCUS_SCOPE_MARKER)
                && out.is_none()
            {
                *out = Some(node.identity.clone());
            }
            for child in &node.children {
                visit(child, out);
            }
        }
        visit(&tree.root, &mut found);
        found.expect("scope path")
    }
}
