use super::*;
use crate::layout::LayoutBox;

#[path = "input_controls/checkbox.rs"]
mod checkbox;
#[path = "input_controls/text_input.rs"]
mod text_input;
/// REQ-456: how long the painted caret bar takes to glide to its new x. The
/// logical caret position and selection always update on the same frame; only
/// this paint-time interpolation spans multiple frames.
const CARET_MOTION_DURATION_MS: u64 = 120;
impl WidgetRenderer {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn paint_input_controls(
        &mut self,
        scene: &mut Scene,
        node: &ViewNode,
        bounds: &LayoutBox,
        x: f32,
        y: f32,
        states: &mut ViewStateStore,
        theme: &Theme,
    ) -> Result<bool, String> {
        match &node.kind {
            ViewKind::Checkbox {
                label,
                checked,
                indeterminate,
                disabled,
                ..
            } => {
                self.paint_checkbox_control(
                    scene,
                    node,
                    bounds,
                    x,
                    y,
                    label,
                    checked,
                    indeterminate,
                    disabled,
                    states,
                    theme,
                )
            }
            ViewKind::Switch {
                label,
                checked,
                disabled,
                ..
            } => self.paint_switch_control(
                scene, node, bounds, x, y, label, *checked, *disabled, states, theme,
            ),
            ViewKind::TextField {
                value, placeholder, ..
            }
            | ViewKind::TextArea {
                value, placeholder, ..
            } => {
                self.paint_text_input_control(
                    scene,
                    node,
                    bounds,
                    x,
                    y,
                    value,
                    placeholder,
                    states,
                    theme,
                )
            }
            _ => Ok(false),
        }
    }
}

#[path = "input_caret_motion.rs"]
mod input_caret_motion;
