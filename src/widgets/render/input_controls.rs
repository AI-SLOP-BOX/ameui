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
pub(super) struct InputControlPaintArgs<'a> {
    pub(super) scene: &'a mut Scene,
    pub(super) node: &'a ViewNode,
    pub(super) bounds: &'a LayoutBox,
    pub(super) x: f32,
    pub(super) y: f32,
    pub(super) states: &'a mut ViewStateStore,
    pub(super) theme: &'a Theme,
}

impl WidgetRenderer {
    pub(super) fn paint_input_controls(
        &mut self,
        args: InputControlPaintArgs<'_>,
    ) -> Result<bool, String> {
        let InputControlPaintArgs {
            scene,
            node,
            bounds,
            x,
            y,
            states,
            theme,
        } = args;
        match &node.kind {
            ViewKind::Checkbox {
                label,
                checked,
                indeterminate,
                disabled,
                strikethrough,
                ..
            } => self.paint_checkbox_control(checkbox::CheckboxPaintArgs {
                scene,
                node,
                bounds,
                x,
                y,
                label,
                checked: *checked,
                indeterminate: *indeterminate,
                disabled: *disabled,
                strikethrough: *strikethrough,
                states,
                theme,
            }),
            ViewKind::Switch {
                label,
                checked,
                disabled,
                ..
            } => self.paint_switch_control(super::input_controls_switch::SwitchPaintArgs {
                scene,
                node,
                bounds,
                x,
                y,
                label,
                checked: *checked,
                disabled: *disabled,
                states,
                theme,
            }),
            ViewKind::TextField {
                value, placeholder, ..
            }
            | ViewKind::TextArea {
                value, placeholder, ..
            } => self.paint_text_input_control(text_input::TextInputPaintArgs {
                scene,
                node,
                bounds,
                x,
                y,
                value,
                placeholder,
                states,
                theme,
            }),
            _ => Ok(false),
        }
    }
}

#[path = "input_caret_motion.rs"]
mod input_caret_motion;
