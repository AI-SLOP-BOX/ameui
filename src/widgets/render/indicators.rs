use super::*;

#[path = "indicators/date_and_badge.rs"]
mod date_and_badge;
#[path = "indicators/picker_and_accordion.rs"]
mod picker_and_accordion;
#[path = "indicators/stepper_and_pagination.rs"]
mod stepper_and_pagination;

pub(super) struct IndicatorPaintArgs<'a> {
    pub(super) scene: &'a mut Scene,
    pub(super) layout: &'a crate::layout::LayoutTree,
    pub(super) node: &'a ViewNode,
    pub(super) bounds: &'a crate::layout::LayoutBox,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) states: &'a mut ViewStateStore,
    pub(super) theme: &'a Theme,
    pub(super) assets: &'a AssetStore,
    pub(super) state_context: &'a StateContext,
    pub(super) canvas: &'a mut dyn crate::app::CanvasSlotDispatch,
}

impl WidgetRenderer {
    pub(super) fn paint_interactive_indicators(
        &mut self,
        args: IndicatorPaintArgs<'_>,
    ) -> Result<bool, String> {
        let IndicatorPaintArgs {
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
        } = args;
        match &node.kind {
            ViewKind::DatePicker { .. } | ViewKind::Badge { .. } => {
                self.paint_date_and_badge(scene, node, bounds, [x, y], states, theme)
            }
            ViewKind::Stepper { .. } | ViewKind::Pagination { .. } => {
                self.paint_stepper_and_pagination(scene, node, bounds, x, y, theme)
            }
            ViewKind::Accordion { .. } | ViewKind::ColorPicker { .. } => {
                self.paint_picker_and_accordion(ContainerPaintArgs {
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
                })
            }
            _ => Ok(false),
        }
    }
}
