use super::*;

#[path = "indicators/date_and_badge.rs"]
mod date_and_badge;
#[path = "indicators/picker_and_accordion.rs"]
mod picker_and_accordion;
#[path = "indicators/stepper_and_pagination.rs"]
mod stepper_and_pagination;

impl WidgetRenderer {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_interactive_indicators(
        &mut self,
        scene: &mut Scene,
        layout: &crate::layout::LayoutTree,
        node: &ViewNode,
        bounds: &crate::layout::LayoutBox,
        x: f32,
        y: f32,
        states: &mut ViewStateStore,
        theme: &Theme,
        assets: &AssetStore,
        state_context: &StateContext,
        canvas: &mut dyn crate::app::CanvasSlotDispatch,
    ) -> Result<bool, String> {
        match &node.kind {
            ViewKind::DatePicker { .. } | ViewKind::Badge { .. } => {
                self.paint_date_and_badge(scene, node, bounds, x, y, states, theme)
            }
            ViewKind::Stepper { .. } | ViewKind::Pagination { .. } => {
                self.paint_stepper_and_pagination(scene, node, bounds, x, y, theme)
            }
            ViewKind::Accordion { .. } | ViewKind::ColorPicker { .. } => self
                .paint_picker_and_accordion(
                    scene,
                    layout,
                    node,
                    bounds,
                    x,
                    y,
                    states,
                    theme,
                    assets,
                    state_context,
                    canvas,
                ),
            _ => Ok(false),
        }
    }
}
