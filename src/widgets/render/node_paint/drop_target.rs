use super::*;

pub(super) struct DropTargetPaintContext<'a> {
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) width: f32,
    pub(super) height: f32,
    pub(super) theme: &'a Theme,
}

impl WidgetRenderer {
    pub(super) fn paint_drop_target(
        &mut self,
        scene: &mut Scene,
        node: &ViewNode,
        context: DropTargetPaintContext<'_>,
    ) {
        let DropTargetPaintContext {
            x,
            y,
            width,
            height,
            theme,
        } = context;
        let ViewKind::DropTarget {
            accepts, preview, ..
        } = &node.kind
        else {
            return;
        };
        let pointer_position = self
            .pending_pointer_drag
            .as_ref()
            .filter(|drag| {
                drag.active
                    && !drag.suspended
                    && super::super::drop_target_accepts_internal(accepts, &drag.payload)
                    && super::super::contains_drop_target_region(
                        x,
                        y,
                        width,
                        height,
                        &self.active_clips,
                        drag.current_x,
                        drag.current_y,
                    )
            })
            .map(|drag| {
                super::super::drop_position_for_rect(
                    *preview,
                    [x, y, width, height],
                    drag.current_x,
                    drag.current_y,
                )
            });
        let file_position = self
            .external_file_drag
            .as_ref()
            .filter(|drag| {
                !drag.path.is_empty()
                    && super::super::drop_target_accepts_file(accepts, &drag.path)
                    && super::super::contains_drop_target_region(
                        x,
                        y,
                        width,
                        height,
                        &self.active_clips,
                        drag.x,
                        drag.y,
                    )
            })
            .map(|drag| {
                super::super::drop_position_for_rect(
                    *preview,
                    [x, y, width, height],
                    drag.x,
                    drag.y,
                )
            });
        let external_internal_position = self
            .external_internal_drag
            .as_ref()
            .filter(|drag| {
                !drag.payload.is_empty()
                    && super::super::drop_target_accepts_internal(accepts, &drag.payload)
                    && super::super::contains_drop_target_region(
                        x,
                        y,
                        width,
                        height,
                        &self.active_clips,
                        drag.x,
                        drag.y,
                    )
            })
            .map(|drag| {
                super::super::drop_position_for_rect(
                    *preview,
                    [x, y, width, height],
                    drag.x,
                    drag.y,
                )
            });
        let position = self
            .keyboard_drop_position(&node.identity)
            .or(pointer_position)
            .or(file_position)
            .or(external_internal_position);
        if width >= 2.0
            && height >= 2.0
            && let Some(position) = position
        {
            super::drop_preview::paint_drop_preview(
                scene,
                *preview,
                position,
                [x, y, width, height],
                theme,
            );
        }
    }
}
