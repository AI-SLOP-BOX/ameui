use super::super::*;

impl WidgetRenderer {
    pub(crate) fn interaction_metadata_counts(&self) -> [usize; 32] {
        [
            self.canvas_bounds.len(),
            self.button_bounds.len(),
            self.hover_action_bounds.len(),
            self.cursor_bounds.len(),
            self.slider_bounds.len(),
            self.color_picker_bounds.len(),
            self.stepper_bounds.len(),
            self.timeline_bounds.len(),
            self.date_picker_bounds.len(),
            self.accordion_bounds.len(),
            self.pagination_bounds.len(),
            self.select_bounds.len(),
            self.context_menu_bounds.len(),
            self.palette_bounds.len(),
            self.font_picker_bounds.len(),
            self.gradient_picker_bounds.len(),
            self.curve_editor_bounds.len(),
            self.curve_preset_bounds.len(),
            self.selection_bounds.len(),
            self.table_cell_bounds.len(),
            self.table_column_resize_bounds.len(),
            self.split_pane_bounds.len(),
            self.drag_source_bounds.len(),
            self.drop_target_bounds.len(),
            self.gesture_surface_bounds.len(),
            self.transform_markers.len(),
            self.text_field_bounds.len(),
            self.focus_order.len(),
            self.scroll_bounds.len(),
            self.overlay_dismiss_bounds.len(),
            self.painted_modal_paths.len(),
            self.backdrop_blur_bounds.len(),
        ]
    }

    pub(crate) fn clear_hit_bounds_for_modal(&mut self) {
        self.canvas_bounds.clear();
        self.native_surfaces.clear();
        self.canvas_paint_transforms.clear();
        self.canvas_by_id.clear();
        self.canvas_hit_index.invalidate();
        self.button_bounds.clear();
        self.card_bounds.clear();
        self.hover_action_bounds.clear();
        self.cursor_bounds.clear();
        self.slider_bounds.clear();
        self.color_picker_bounds.clear();
        self.stepper_bounds.clear();
        self.timeline_bounds.clear();
        self.deck_switcher_bounds.clear();
        self.bottom_sheet_bounds.clear();
        self.date_picker_bounds.clear();
        self.accordion_bounds.clear();
        self.pagination_bounds.clear();
        self.select_bounds.clear();
        self.context_menu_bounds.clear();
        self.palette_bounds.clear();
        self.font_picker_bounds.clear();
        self.gradient_picker_bounds.clear();
        self.curve_editor_bounds.clear();
        self.curve_preset_bounds.clear();
        self.selection_bounds.clear();
        self.table_cell_bounds.clear();
        self.table_column_resize_bounds.clear();
        self.split_pane_bounds.clear();
        self.drag_source_bounds.clear();
        self.drop_target_bounds.clear();
        self.gesture_surface_bounds.clear();
        self.transform_markers.clear();
        self.text_field_bounds.clear();
        self.focus_order.clear();
        self.scroll_bounds.clear();
        self.overlay_dismiss_bounds.clear();
        self.button_hit_index.invalidate();
        self.text_field_hit_index.invalidate();
        self.scroll_hit_index.invalidate();
        self.overlay_hit_index.invalidate();
        self.split_pane_hit_index.invalidate();
        self.drag_source_hit_index.invalidate();
        self.drop_target_hit_index.invalidate();
        self.inspector_hit_index.invalidate();
        self.slider_hit_index.invalidate();
        self.date_picker_hit_index.invalidate();
        self.stepper_hit_index.invalidate();
        self.pagination_hit_index.invalidate();
        self.color_picker_hit_index.invalidate();
        self.select_hit_index.invalidate();
        self.selection_hit_index.invalidate();
    }

    pub(crate) fn cursor_icon_at(&mut self, x: f64, y: f64) -> winit::window::CursorIcon {
        if let Some(identity) = &self.active_split_pane
            && let Some(index) = self.split_pane_identity_index.index_of(
                self.split_pane_bounds.len(),
                |index| self.split_pane_bounds[index].identity.clone(),
                identity,
            )
            && let Some(bounds) = self.split_pane_bounds.get(index)
        {
            return if bounds.axis == crate::view::StackAxis::Horizontal {
                winit::window::CursorIcon::EwResize
            } else {
                winit::window::CursorIcon::NsResize
            };
        }
        if self.active_scrollbar.is_some() {
            return winit::window::CursorIcon::Default;
        }
        if self.active_slider.is_some() || self.active_table_column_drag.is_some() {
            return winit::window::CursorIcon::EwResize;
        }
        if self.pointer_drag_active() {
            return winit::window::CursorIcon::Grabbing;
        }
        if self.select_menu_contains(x, y) {
            return winit::window::CursorIcon::Pointer;
        }
        if self.scrollbar_hovered_at(x, y) {
            return winit::window::CursorIcon::Default;
        }
        if self.table_column_resize_bounds.iter().rev().any(|bounds| {
            let (rect_x, rect_y) = paint_local_point(bounds.paint_transform, x, y);
            let edge = f64::from(self.logical_edge_x(
                bounds.x,
                bounds.width,
                crate::rtl_layout::LogicalEdge::End,
            ));
            (rect_x - edge).abs() <= 5.0
                && rect_y >= f64::from(bounds.y)
                && rect_y < f64::from(bounds.y + bounds.height)
                && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
        }) {
            return winit::window::CursorIcon::EwResize;
        }
        let split_direction = self.text_direction;
        let split = self
            .split_pane_hit_index
            .candidates_transformed(
                self.split_pane_bounds.len(),
                |index| {
                    let bounds = &self.split_pane_bounds[index];
                    (
                        [bounds.x, bounds.y, bounds.width, bounds.height],
                        bounds.paint_transform,
                    )
                },
                x,
                y,
            )
            .into_iter()
            .rev()
            .filter_map(|index| self.split_pane_bounds.get(index))
            .find(|bounds| split_divider_contains(bounds, x, y, split_direction));
        if let Some(bounds) = split {
            return if bounds.axis == crate::view::StackAxis::Horizontal {
                winit::window::CursorIcon::EwResize
            } else {
                winit::window::CursorIcon::NsResize
            };
        }
        let text_field_indices: Vec<usize> = if self
            .text_field_bounds
            .iter()
            .any(|bounds| bounds.paint_transform != vello::kurbo::Affine::IDENTITY)
        {
            (0..self.text_field_bounds.len()).collect()
        } else {
            self.text_field_hit_index
                .candidates(
                    self.text_field_bounds.len(),
                    |index| {
                        let bounds = &self.text_field_bounds[index];
                        [bounds.x, bounds.y, bounds.width, bounds.height]
                    },
                    x,
                    y,
                )
                .into_iter()
                .collect()
        };
        let text_field_hovered = text_field_indices
            .into_iter()
            .rev()
            .filter_map(|index| self.text_field_bounds.get(index))
            .any(|bounds| (bounds.editable || !bounds.password) && contains_field(bounds, x, y));
        if text_field_hovered {
            return winit::window::CursorIcon::Text;
        }
        let button_hovered = self
            .button_hit_index
            .candidates(&self.button_bounds, x, y)
            .into_iter()
            .rev()
            .filter_map(|index| self.button_bounds.get(index))
            .any(|bounds| !bounds.disabled && contains(bounds, x, y));
        let select_indices: Vec<usize> = if self
            .select_bounds
            .iter()
            .any(|bounds| bounds.paint_transform != vello::kurbo::Affine::IDENTITY)
        {
            (0..self.select_bounds.len()).collect()
        } else {
            self.select_hit_index
                .candidates(
                    self.select_bounds.len(),
                    |index| {
                        let bounds = &self.select_bounds[index];
                        [bounds.x, bounds.y, bounds.width, bounds.height]
                    },
                    x,
                    y,
                )
                .into_iter()
                .collect()
        };
        let select_hovered = select_indices
            .into_iter()
            .rev()
            .filter_map(|index| self.select_bounds.get(index))
            .any(|bounds| !bounds.disabled && contains_select(bounds, x, y));
        let slider_hovered = self
            .slider_bounds
            .iter()
            .rev()
            .any(|bounds| !bounds.disabled && contains_slider(bounds, x, y));
        if slider_hovered {
            return winit::window::CursorIcon::EwResize;
        }
        let selection_hovered = self
            .selection_bounds
            .iter()
            .rev()
            .any(|bounds| contains_selection(bounds, x, y));
        let stepper_hovered = self
            .stepper_bounds
            .iter()
            .rev()
            .any(|bounds| !bounds.disabled && contains_stepper(bounds, x, y));
        let pagination_hovered = self
            .pagination_bounds
            .iter()
            .rev()
            .any(|bounds| contains_pagination(bounds, x, y));
        if button_hovered
            || select_hovered
            || selection_hovered
            || stepper_hovered
            || pagination_hovered
        {
            return winit::window::CursorIcon::Pointer;
        }
        winit::window::CursorIcon::Default
    }
}
