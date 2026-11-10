use super::*;
use vello::kurbo::{Affine, RoundedRect};
use vello::peniko::Color;
use vello::Scene;

pub(crate) fn collect_table_focus_paths(
    node: &ViewNode,
    inside_table: bool,
    virtual_lists: &mut HashSet<crate::view::NodePath>,
    cells: &mut HashSet<crate::view::NodePath>,
) {
    let inside_table = inside_table
        || node
            .accessibility
            .as_ref()
            .is_some_and(|properties| properties.name.as_deref() == Some("Table"));
    if inside_table && matches!(node.kind, ViewKind::VirtualList { .. }) {
        virtual_lists.insert(node.identity.clone());
        for row in &node.children {
            collect_table_text_cells(row, cells);
        }
    }
    for child in &node.children {
        collect_table_focus_paths(child, inside_table, virtual_lists, cells);
    }
}

pub(crate) fn paint_table_cell_focus_ring(
    scene: &mut Scene,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    color: Color,
) {
    let ring = RoundedRect::new(
        f64::from(x - 1.0),
        f64::from(y - 1.0),
        f64::from(x + width + 1.0),
        f64::from(y + height + 1.0),
        3.0,
    );
    scene.stroke(
        &vello::kurbo::Stroke::new(2.0),
        Affine::IDENTITY,
        color,
        None,
        &ring,
    );
}

fn collect_table_text_cells(node: &ViewNode, cells: &mut HashSet<crate::view::NodePath>) {
    if matches!(
        node.kind,
        ViewKind::Text(_)
            | ViewKind::TextSized { .. }
            | ViewKind::TextWeighted { .. }
            | ViewKind::Title(_)
            | ViewKind::Caption(_)
    ) {
        cells.insert(node.identity.clone());
    }
    for child in &node.children {
        collect_table_text_cells(child, cells);
    }
}

