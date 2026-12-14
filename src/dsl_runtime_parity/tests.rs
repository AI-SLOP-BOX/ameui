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
        segments: slots.iter().copied().map(NodePathSegment::Slot).collect(),
    }
}

#[test]
fn scope_contains_is_prefix_containment() {
    assert!(scope_contains(&path(&[1, 2, 3]), &path(&[1, 2])));
    assert!(scope_contains(&path(&[1, 2]), &path(&[1, 2])));
    assert!(!scope_contains(&path(&[1]), &path(&[1, 2])));
    assert!(!scope_contains(&path(&[1, 3]), &path(&[1, 2])));
    assert!(
        scope_contains(&path(&[9]), &NodePath::default()),
        "root contains all"
    );
}

#[test]
fn innermost_scope_prefers_the_deepest_match() {
    let scopes = vec![path(&[1]), path(&[1, 2]), path(&[3])];
    assert_eq!(
        innermost_scope(&path(&[1, 2, 5]), &scopes),
        Some(&scopes[1])
    );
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
    assert_eq!(
        TransformHandle::IDENTITY.scaled(0.001).scale,
        MIN_TRANSFORM_SCALE
    );
    assert_eq!(
        TransformHandle::IDENTITY.rotated(190.0).rotation_deg,
        -170.0
    );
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
    assert_eq!(
        marker_node
            .modifiers
            .as_deref()
            .and_then(|m| m.shared_element.as_ref())
            .map(|s| s.key.as_str()),
        Some("hero_key")
    );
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
        let has_scope = node
            .modifiers
            .as_deref()
            .is_some_and(|m| m.focus_scope.is_some())
            || matches!(&node.kind, ViewKind::Cursor { name } if name == FOCUS_SCOPE_MARKER);
        if has_scope && out.is_none() {
            *out = Some(node.identity.clone());
        }
        for child in &node.children {
            visit(child, out);
        }
    }
    visit(&tree.root, &mut found);
    found.expect("scope path")
}
