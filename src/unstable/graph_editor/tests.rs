//! REQ-545: graph editor pins (split for the 800-line budget).

use super::*;

mod tests {
    use super::*;

    const AUDIO: PortType = PortType::Named("audio");
    const FLOAT: PortType = PortType::Named("float");

    /// Two-port helper: one output (`out`) and one input (`in`) of the given
    /// output/input types.
    fn node(
        model: &mut GraphModel,
        label: &str,
        x: f32,
        y: f32,
        out: PortType,
        input: PortType,
    ) -> (NodeId, PortId, PortId) {
        let out_id = model.add_node(
            label,
            Point::new(x, y),
            [PortSpec::output("out", out), PortSpec::input("in", input)],
        );
        let ports = model.node(out_id).unwrap().ports.clone();
        (out_id, ports[0], ports[1])
    }

    /// PIN (REQ-545 completion condition): a type mismatch is rejected *before*
    /// connecting, with a reason, and leaves the model untouched. The `Any`
    /// wildcard is compatible with every concrete type.
    #[test]
    fn type_mismatch_rejected_with_reason_before_connecting() {
        let mut model = GraphModel::new();
        let (_, audio_out, _) = node(&mut model, "source", 0.0, 0.0, AUDIO, FLOAT);
        let (_, _, float_in) = node(&mut model, "sink", 300.0, 0.0, FLOAT, FLOAT);

        let err = model.can_connect(audio_out, float_in).unwrap_err();
        assert!(matches!(err, ConnectError::TypeMismatch { .. }));
        assert!(
            err.reason().to_lowercase().contains("type mismatch"),
            "reason must explain the mismatch: {}",
            err.reason()
        );
        assert_eq!(err.to_string(), err.reason());
        assert_eq!(model.edge_count(), 0, "can_connect must not mutate");

        // connect() performs the same check and also refuses to insert.
        assert!(model.connect(audio_out, float_in).is_err());
        assert_eq!(model.edge_count(), 0, "rejected connect adds no edge");

        // Wildcards accept both directions.
        let (_, any_out, _) = node(&mut model, "any", 0.0, 200.0, PortType::Any, FLOAT);
        let (_, _, any_in) = node(&mut model, "any-sink", 300.0, 200.0, AUDIO, PortType::Any);
        assert!(model.can_connect(any_out, float_in).is_ok());
        assert!(model.can_connect(audio_out, any_in).is_ok());
        assert!(model.connect(any_out, float_in).is_ok());
        assert_eq!(model.edge_count(), 1);
    }

    /// PIN (REQ-545 completion condition): a multi-hop cycle is rejected with
    /// a reason before connecting; a non-cycling cross edge is still allowed.
    #[test]
    fn cycle_rejected_with_reason_before_connecting() {
        let mut model = GraphModel::new();
        let (_a, a_out, a_in) = node(&mut model, "A", 0.0, 0.0, FLOAT, FLOAT);
        let (_, b_out, b_in) = node(&mut model, "B", 200.0, 0.0, FLOAT, FLOAT);
        let (_, c_out, c_in) = node(&mut model, "C", 400.0, 0.0, FLOAT, FLOAT);
        assert!(model.connect(a_out, b_in).is_ok());
        assert!(model.connect(b_out, c_in).is_ok());

        let err = model.can_connect(c_out, a_in).unwrap_err();
        assert!(matches!(err, ConnectError::Cycle { .. }));
        assert!(
            err.reason().to_lowercase().contains("cycle"),
            "reason must explain the cycle: {}",
            err.reason()
        );
        assert_eq!(model.edge_count(), 2, "can_connect must not mutate");
        assert!(model.connect(c_out, a_in).is_err());
        assert_eq!(model.edge_count(), 2, "rejected connect adds no edge");

        // A self-loop is a cycle of length one.
        let self_err = model.can_connect(a_out, a_in).unwrap_err();
        assert!(matches!(self_err, ConnectError::Cycle { .. }));

        // A forward cross edge A -> C is not a cycle.
        assert!(model.can_connect(a_out, c_in).is_ok());
    }

    /// PIN: duplicate edges and invalid directions/unknown ports are rejected
    /// with reasons too.
    #[test]
    fn duplicate_direction_and_unknown_port_rejected() {
        let mut model = GraphModel::new();
        let (_, out, _) = node(&mut model, "src", 0.0, 0.0, FLOAT, FLOAT);
        let (_, _, input) = node(&mut model, "dst", 200.0, 0.0, FLOAT, FLOAT);
        let edge = model.connect(out, input).unwrap();

        let dup = model.can_connect(out, input).unwrap_err();
        assert!(matches!(dup, ConnectError::Duplicate { .. }));
        assert!(dup.reason().to_lowercase().contains("duplicate"));
        assert_eq!(model.edge_count(), 1);

        let bad_dir = model.can_connect(input, out).unwrap_err();
        assert!(matches!(bad_dir, ConnectError::InvalidDirection { .. }));
        assert!(bad_dir.reason().contains("direction"));

        let unknown = model.can_connect(PortId(9999), input).unwrap_err();
        assert!(matches!(unknown, ConnectError::UnknownPort { .. }));

        assert!(model.delete_edge(edge));
        assert!(!model.delete_edge(edge), "deleting twice is a no-op");
        assert_eq!(model.edge_count(), 0);
    }

    /// PIN: IDs are stable and never reused after deletion or duplication.
    #[test]
    fn ids_are_stable_and_never_reused() {
        let mut model = GraphModel::new();
        let (n1, p1, _) = node(&mut model, "n1", 0.0, 0.0, FLOAT, FLOAT);
        let copy = model.duplicate_node(n1, Point::new(10.0, 10.0)).unwrap();
        assert_ne!(copy, n1);
        let copy_ports = model.node(copy).unwrap().ports.clone();
        assert!(copy_ports.iter().all(|p| *p != p1));

        assert!(model.delete_node(n1));
        assert!(model.node(n1).is_none());
        assert!(model.port(p1).is_none());
        assert!(!model.delete_node(n1));

        let (n3, p3, _) = node(&mut model, "n3", 0.0, 0.0, FLOAT, FLOAT);
        assert!(
            n3 > copy && p3 > p1,
            "fresh ids exceed all previously used ids"
        );
        assert_eq!(model.node_count(), 2);
    }

    /// PIN: move / delete / rewire behave atomically. A rewire that would cycle
    /// is rejected and leaves the original edge intact; rewiring the sole edge
    /// in reverse is allowed because the old edge is excluded from the check.
    #[test]
    fn move_delete_and_rewire_are_atomic() {
        let mut model = GraphModel::new();
        let (_, a_out, a_in) = node(&mut model, "A", 0.0, 0.0, FLOAT, FLOAT);
        let (b, b_out, b_in) = node(&mut model, "B", 200.0, 0.0, FLOAT, FLOAT);
        let (c, c_out, c_in) = node(&mut model, "C", 400.0, 0.0, FLOAT, FLOAT);

        let ab = model.connect(a_out, b_in).unwrap();
        let bc = model.connect(b_out, c_in).unwrap();
        let ac = model.connect(a_out, c_in).unwrap();

        assert!(model.move_node(c, Point::new(500.0, 500.0)));
        assert_eq!(model.node(c).unwrap().position, Point::new(500.0, 500.0));
        assert!(!model.move_node(NodeId(9999), Point::new(0.0, 0.0)));

        // Rewiring BC as C -> A would close A -> C -> A: the surviving A -> C
        // edge (not the one being rewired) is what makes this a cycle.
        let cycle = model.rewire(bc, c_out, a_in).unwrap_err();
        assert!(matches!(cycle, ConnectError::Cycle { .. }));
        assert_eq!(model.edge(bc).unwrap().from, b_out, "original edge kept");

        // In a fresh model the sole B -> C edge can be reversed: the old edge
        // is excluded from the checks, so C -> B is legal.
        let mut solo = GraphModel::new();
        let (_, b_out2, b_in2) = node(&mut solo, "B", 0.0, 0.0, FLOAT, FLOAT);
        let (_, c_out2, c_in2) = node(&mut solo, "C", 100.0, 0.0, FLOAT, FLOAT);
        let only = solo.connect(b_out2, c_in2).unwrap();
        assert!(solo.rewire(only, c_out2, b_in2).is_ok());
        assert_eq!(solo.edge(only).unwrap().from, c_out2);

        assert!(model.delete_node(b));
        assert!(model.edge(ab).is_none());
        assert!(model.edge(bc).is_none());
        assert!(model.edge(ac).is_some(), "unrelated edge survives");
        assert_eq!(model.edge_count(), 1);
    }

    /// PIN (REQ-545 completion condition): only visible nodes/edges are drawn.
    #[test]
    fn only_visible_nodes_and_edges_are_drawn() {
        let mut model = GraphModel::new();
        // Two nodes inside the viewport, one far below it.
        let (a, a_out, _) = node(&mut model, "A", 0.0, 0.0, FLOAT, FLOAT);
        let (b, _, b_in) = node(&mut model, "B", 200.0, 0.0, FLOAT, FLOAT);
        let (far, far_out, _) = node(&mut model, "far", 0.0, 1000.0, FLOAT, FLOAT);
        let ab = model.connect(a_out, b_in).unwrap();
        let far_edge = model.connect(far_out, b_in).unwrap();

        let view = Rect::new(0.0, 0.0, 400.0, 100.0);
        assert_eq!(model.visible_nodes(view), vec![a, b]);
        assert_eq!(
            model.visible_edges(view),
            vec![ab],
            "edge to offscreen node hidden"
        );

        // Moving the far node into range makes both it and its edge visible.
        assert!(model.move_node(far, Point::new(300.0, 10.0)));
        assert_eq!(model.visible_nodes(view), vec![a, b, far]);
        assert_eq!(model.visible_edges(view), vec![ab, far_edge]);

        // Moving it back out removes it again.
        assert!(model.move_node(far, Point::new(300.0, 5000.0)));
        assert_eq!(model.visible_nodes(view), vec![a, b]);
        assert!(!model.visible_edges(view).contains(&far_edge));

        // Rect intersection uses boxes, not centres: a partially overlapping
        // box still counts, a merely touching one does not.
        let partial = Rect::new(150.0, 0.0, 100.0, 100.0);
        assert!(model.visible_nodes(partial).contains(&b));
        let touching = Rect::new(360.0, 0.0, 100.0, 100.0);
        assert!(!model.visible_nodes(touching).contains(&b));
        assert!(Rect::new(0.0, 0.0, 0.0, 10.0).is_empty());
    }

    /// PIN: content bounds and minimap mapping are affine and letterboxed.
    #[test]
    fn minimap_maps_content_and_viewport() {
        let mut model = GraphModel::new();
        node(&mut model, "A", 0.0, 0.0, FLOAT, FLOAT);
        node(&mut model, "B", 300.0, 100.0, FLOAT, FLOAT);
        let content = model.content_bounds();
        assert_eq!(content, Rect::new(0.0, 0.0, 460.0, 164.0));

        let mini = Size::new(200.0, 100.0);
        // Width is the capping axis: 200/460 < 100/164, so height is letterboxed.
        let scale = minimap_scale(content, mini);
        assert!((scale - 200.0 / 460.0).abs() < 1e-6);
        let mapped = minimap_map(content, mini, content);
        assert!((mapped.x).abs() < 1e-6, "fills the width axis");
        assert!(mapped.y > 0.0, "letterboxed on the height axis");
        assert!(mapped.width > 0.0 && mapped.height > 0.0);

        let viewport = Rect::new(0.0, 0.0, 200.0, 100.0);
        assert_eq!(
            model.minimap_viewport(viewport, mini),
            minimap_map(content, mini, viewport)
        );

        let empty = GraphModel::new();
        assert!(empty.content_bounds().is_empty());
        assert_eq!(minimap_scale(empty.content_bounds(), mini), 0.0);
        assert_eq!(
            minimap_map(content, Size::new(0.0, 0.0), viewport),
            Rect::new(0.0, 0.0, 0.0, 0.0)
        );
    }

    #[test]
    fn auto_layout_dag_positions_nodes_by_topological_layer() {
        let mut model = GraphModel::new();
        let a = model.add_node(
            "A",
            Point::new(0.0, 0.0),
            [PortSpec::output("out", PortType::Any)],
        );
        let b = model.add_node(
            "B",
            Point::new(0.0, 0.0),
            [
                PortSpec::input("in", PortType::Any),
                PortSpec::output("out", PortType::Any),
            ],
        );
        let c = model.add_node(
            "C",
            Point::new(0.0, 0.0),
            [PortSpec::input("in", PortType::Any)],
        );
        let a_out = model.node(a).unwrap().ports[0];
        let b_in = model.node(b).unwrap().ports[0];
        let b_out = model.node(b).unwrap().ports[1];
        let c_in = model.node(c).unwrap().ports[0];
        model.connect(a_out, b_in).unwrap();
        model.connect(b_out, c_in).unwrap();

        let layout = model.auto_layout_dag(180.0, 90.0);
        assert_eq!(layout.len(), 3);
        let pa = model.node(a).unwrap().position;
        let pb = model.node(b).unwrap().position;
        let pc = model.node(c).unwrap().position;
        assert!(pc.x > pb.x && pb.x > pa.x);
    }
}
