//! Pure geometry, labels, and layout summaries for the interactive inspector.

use super::*;

pub(in crate::widgets) fn inspector_edge_gaps(
    parent: &InspectorNodeBounds,
    child: &InspectorNodeBounds,
) -> [f32; 4] {
    [
        child.x - parent.x,
        child.y - parent.y,
        parent.x + parent.width - (child.x + child.width),
        parent.y + parent.height - (child.y + child.height),
    ]
}

/// Draws the selected child's distance from its nearest layout container.
pub(in crate::widgets) fn draw_inspector_inset_guides(
    scene: &mut Scene,
    parent: &InspectorNodeBounds,
    child: &InspectorNodeBounds,
) {
    let parent_rect = Rect::new(
        f64::from(parent.x),
        f64::from(parent.y),
        f64::from(parent.x + parent.width),
        f64::from(parent.y + parent.height),
    );
    let guide = Color::from_rgba8(84, 218, 198, 220);
    scene.stroke(
        &vello::kurbo::Stroke::new(1.25),
        Affine::IDENTITY,
        guide,
        None,
        &parent_rect,
    );
    let [left, top, right, bottom] = inspector_edge_gaps(parent, child);
    let child_right = child.x + child.width;
    let child_bottom = child.y + child.height;
    let center_x = child.x + child.width * 0.5;
    let center_y = child.y + child.height * 0.5;
    let lines = [
        Line::new(
            Point::new(parent.x.into(), center_y.into()),
            Point::new(child.x.into(), center_y.into()),
        ),
        Line::new(
            Point::new(center_x.into(), parent.y.into()),
            Point::new(center_x.into(), child.y.into()),
        ),
        Line::new(
            Point::new(child_right.into(), center_y.into()),
            Point::new((parent.x + parent.width).into(), center_y.into()),
        ),
        Line::new(
            Point::new(center_x.into(), child_bottom.into()),
            Point::new(center_x.into(), (parent.y + parent.height).into()),
        ),
    ];
    for (gap, line) in [left, top, right, bottom].into_iter().zip(lines) {
        if gap.abs() > 0.5 {
            scene.stroke(
                &vello::kurbo::Stroke::new(1.0),
                Affine::IDENTITY,
                guide,
                None,
                &line,
            );
        }
    }
}

pub(in crate::widgets) fn inspector_paint_center(node: &InspectorNodeBounds) -> Point {
    Point::new(
        f64::from(node.paint_x + node.paint_width * 0.5),
        f64::from(node.paint_y + node.paint_height * 0.5),
    )
}

pub(in crate::widgets) fn inspector_comparison_centers(
    anchor: &InspectorNodeBounds,
    selected: &InspectorNodeBounds,
) -> (Point, Point, bool) {
    match (anchor.ink_center, selected.ink_center) {
        (Some(anchor), Some(selected)) => (anchor, selected, true),
        _ => (
            inspector_paint_center(anchor),
            inspector_paint_center(selected),
            false,
        ),
    }
}

pub(in crate::widgets) fn draw_inspector_center(scene: &mut Scene, center: Point, color: Color) {
    let arm = 7.0;
    for line in [
        Line::new(
            Point::new(center.x - arm, center.y),
            Point::new(center.x + arm, center.y),
        ),
        Line::new(
            Point::new(center.x, center.y - arm),
            Point::new(center.x, center.y + arm),
        ),
    ] {
        scene.stroke(
            &vello::kurbo::Stroke::new(1.5),
            Affine::IDENTITY,
            color,
            None,
            &line,
        );
    }
    scene.fill(
        Fill::NonZero,
        Affine::IDENTITY,
        color,
        None,
        &Circle::new(center, 2.0),
    );
}

pub(in crate::widgets) fn inspector_kind_name(kind: &ViewKind) -> &'static str {
    match kind {
        ViewKind::Canvas { .. } => "Canvas",
        ViewKind::DragSource { .. } => "DragSource",
        ViewKind::DropTarget { .. } => "DropTarget",
        ViewKind::ContextMenu { .. } => "ContextMenu",
        ViewKind::Tooltip { .. } => "Tooltip",
        ViewKind::CursorRegion { .. } => "CursorRegion",
        ViewKind::NotificationToast { .. } => "NotificationToast",
        ViewKind::FocusScope { .. } => "FocusScope",
        ViewKind::VStack => "VStack",
        ViewKind::HStack => "HStack",
        ViewKind::Stack { .. } => "Stack",
        ViewKind::AlignedStack { .. } => "Stack",
        ViewKind::Wrap { .. } => "Wrap",
        ViewKind::ZStack => "ZStack",
        ViewKind::Positioned { .. } => "Positioned",
        ViewKind::Offset { .. } => "Offset",
        ViewKind::SplitPane { .. } => "SplitPane",
        ViewKind::Opacity { .. } => "Opacity",
        ViewKind::IgnorePointer { .. } => "IgnorePointer",
        ViewKind::Scale { .. } => "Scale",
        ViewKind::HoverAction { .. } => "HoverAction",
        ViewKind::FocusAction { .. } => "FocusAction",
        ViewKind::Grid { .. } => "Grid",
        ViewKind::AdaptiveGrid { .. } => "AdaptiveGrid",
        ViewKind::Responsive { .. } => "Responsive",
        ViewKind::GridSpan { .. } => "GridSpan",
        ViewKind::VirtualList { .. } => "VirtualList",
        ViewKind::Center => "Center",
        ViewKind::Overlay { .. } => "Overlay",
        ViewKind::PortalAnchor { .. } => "PortalAnchor",
        ViewKind::Portal { .. } => "Portal",
        ViewKind::Card => "Card",
        ViewKind::CardStyled { .. } => "Card",
        ViewKind::TextAlignment { .. } => "Text alignment",
        ViewKind::Material { .. } => "Material",
        ViewKind::Spacer => "Spacer",
        ViewKind::ScrollView { .. } => "ScrollView",
        ViewKind::SyncScroll { .. } => "SyncScroll",
        ViewKind::HorizontalScrollView { .. } => "HorizontalScrollView",
        ViewKind::Frame { .. } => "Frame",
        ViewKind::RelativeFrame { .. } => "RelativeFrame",
        ViewKind::AspectRatio { .. } => "AspectRatio",
        ViewKind::Grow { .. } => "Grow",
        ViewKind::TableColumnTrack { .. } => "TableColumnTrack",
        ViewKind::Aligned { .. } => "Aligned",
        ViewKind::MaxWidth { .. } => "MaxWidth",
        ViewKind::LayoutLimits { .. } => "LayoutLimits",
        ViewKind::Padding { .. } => "Padding",
        ViewKind::ForEach => "ForEach",
        ViewKind::Conditional { .. } => "Conditional",
        ViewKind::Text(_) => "Text",
        ViewKind::SelectableText(_) => "SelectableText",
        ViewKind::Markdown { .. } => "Markdown",
        ViewKind::Title(_) => "Title",
        ViewKind::Caption(_) => "Caption",
        ViewKind::TextSized { .. } => "TextSized",
        ViewKind::StyledText { .. } => "StyledText",
        ViewKind::ProgressBar { .. } => "ProgressBar",
        ViewKind::Spinner { .. } => "Spinner",
        ViewKind::Slider { .. } => "Slider",
        ViewKind::Select { .. } => "Select",
        ViewKind::Svg { .. } => "Svg",
        ViewKind::Image { .. } => "Image",
        ViewKind::AssetImage { .. } => "AssetImage",
        ViewKind::Button { .. } => "Button",
        ViewKind::SelectionItem { .. } => "SelectionItem",
        ViewKind::ActionCard { .. } => "ActionCard",
        ViewKind::ActionArea { .. } => "ActionArea",
        ViewKind::Checkbox { .. } => "Checkbox",
        ViewKind::RadioButton { .. } => "RadioButton",
        ViewKind::Switch { .. } => "Switch",
        ViewKind::Divider { .. } => "Divider",
        ViewKind::TextField { .. } => "TextField",
        ViewKind::TextArea { .. } => "TextArea",
    }
}

pub(in crate::widgets) fn tree_contains_canvas(node: &ViewNode) -> bool {
    matches!(node.kind, ViewKind::Canvas { .. }) || node.children.iter().any(tree_contains_canvas)
}

pub(in crate::widgets) fn tree_contains_portal(node: &ViewNode) -> bool {
    matches!(
        node.kind,
        ViewKind::Portal { .. } | ViewKind::PortalAnchor { .. }
    ) || node.children.iter().any(tree_contains_portal)
}

pub(in crate::widgets) fn inspector_node_label(node: &ViewNode) -> String {
    if let Some(properties) = node.accessibility.as_ref()
        && properties.role == Some(crate::view::AccessibilityRole::Group)
        && let Some(name) = properties
            .name
            .as_deref()
            .filter(|name| !name.trim().is_empty())
    {
        return name.to_owned();
    }

    match &node.kind {
        ViewKind::Text(text)
        | ViewKind::SelectableText(text)
        | ViewKind::Title(text)
        | ViewKind::Caption(text) => text.clone(),
        ViewKind::TextSized { text, .. } => text.clone(),
        ViewKind::StyledText { text, .. } => text.clone(),
        ViewKind::Button { label, .. } | ViewKind::Checkbox { label, .. } => label.clone(),
        ViewKind::ActionCard { label, .. } => label.clone(),
        ViewKind::ActionArea { label, .. } => label.clone(),
        ViewKind::TextField {
            value, placeholder, ..
        }
        | ViewKind::TextArea {
            value, placeholder, ..
        } => {
            if value.is_empty() {
                placeholder.clone()
            } else {
                value.clone()
            }
        }
        ViewKind::AssetImage { asset_id, .. } => asset_id.clone(),
        ViewKind::Image { source, .. } | ViewKind::Svg { source, .. } => {
            source.chars().take(56).collect()
        }
        _ => inspector_kind_name(&node.kind).to_owned(),
    }
}

pub(in crate::widgets) fn inspector_layout_summary(
    kind: &ViewKind,
    width: f32,
    child_count: usize,
) -> Option<String> {
    match kind {
        ViewKind::AdaptiveGrid {
            min_item_width,
            max_item_width,
            max_columns,
            spacing,
        } => {
            let min_width = (*min_item_width).max(1) as f32;
            let spacing = *spacing as f32;
            let columns = (((width.max(0.0) + spacing) / (min_width + spacing)).floor() as u32)
                .clamp(1, (*max_columns).max(1));
            if width < min_width {
                Some(format!(
                    "adaptive grid · min width overflow ({:.0}px < {:.0}px)",
                    width, min_width
                ))
            } else {
                let track = ((width - spacing * columns.saturating_sub(1) as f32) / columns as f32)
                    .min(max_item_width.map_or(f32::INFINITY, |limit| limit as f32));
                let spare = (width
                    - (track * columns as f32 + spacing * columns.saturating_sub(1) as f32))
                    .max(0.0);
                Some(format!(
                    "adaptive grid · {columns} cols × {:.0}px · {:.0}px spare",
                    track, spare
                ))
            }
        }
        ViewKind::Grid { columns, spacing } => {
            Some(format!("grid · {columns} cols · {spacing}px spacing"))
        }
        ViewKind::VirtualList {
            total_count,
            start_index,
            row_height,
            height,
            ..
        } => Some(format!(
            "virtual list · {total_count} rows · row {start_index} · row height {row_height} · viewport {height}"
        )),
        ViewKind::Frame { width, height, .. } => Some(format!(
            "frame · {}w × {}h",
            width.map_or_else(|| "auto".to_owned(), |v| format!("{v}px")),
            height.map_or_else(|| "auto".to_owned(), |v| format!("{v}px"))
        )),
        ViewKind::RelativeFrame {
            width,
            height,
            min_width,
            max_width,
            min_height,
            max_height,
            ..
        } => Some(format!(
            "relative frame · {:.0}%w × {:.0}%h · min {}×{} · max {}×{}",
            width.unwrap_or(1.0) * 100.0,
            height.unwrap_or(1.0) * 100.0,
            min_width.map_or_else(|| "auto".into(), |v| v.to_string()),
            min_height.map_or_else(|| "auto".into(), |v| v.to_string()),
            max_width.map_or_else(|| "auto".into(), |v| v.to_string()),
            max_height.map_or_else(|| "auto".into(), |v| v.to_string())
        )),
        ViewKind::Grow { weight } => Some(format!("grow · weight {weight}")),
        ViewKind::Aligned { alignment } => Some(format!("alignment · {alignment:?}")),
        ViewKind::MaxWidth { width } => Some(format!("maximum width · {width}")),
        ViewKind::ScrollView { height, .. } => Some(format!("vertical scroll · height {height}")),
        ViewKind::HorizontalScrollView { width, .. } => {
            Some(format!("horizontal scroll · width {width}"))
        }
        ViewKind::SplitPane { axis, ratio, .. } => {
            Some(format!("split pane · {axis:?} · ratio {:.3}", ratio))
        }
        ViewKind::VStack
        | ViewKind::HStack
        | ViewKind::ZStack
        | ViewKind::Stack { .. }
        | ViewKind::AlignedStack { .. }
        | ViewKind::Wrap { .. } => Some(format!("{} children", child_count)),
        _ => None,
    }
}
