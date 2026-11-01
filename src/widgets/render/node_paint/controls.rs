use vello::kurbo::{Affine, PathEl, Point, Rect, RoundedRect};
use vello::peniko::Fill;
use vello::Scene;

use crate::theme::Theme;
use crate::view::ViewKind;
use crate::widgets::render::node_paint::paint_focus_ring;
use crate::widgets::render::node_paint::button_pressed_path;
use crate::widgets::render::node_paint::RenderState;

impl RenderState {
    pub(crate) fn paint_control(
        &self,
        scene: &mut Scene,
        theme: &Theme,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        kind: &ViewKind,
        node: &crate::view::ViewNode,
        states: &crate::widgets::render::node_paint::StateLookup,
    ) -> Result<(), String> {
        match kind {
            ViewKind::Checkbox {
                checked,
                indeterminate,
                disabled,
                ..
            } => {
                let hovered = states
                    .state_for(&node.identity, false)
                    .map_err(|error| error.to_string())?;
                let pressed = states
                    .state_for(&button_pressed_path(&node.identity), false)
                    .map_err(|error| error.to_string())?;
                let focused = !disabled && self.focused_button.as_ref() == Some(&node.identity);
                if focused {
                    paint_focus_ring(
                        scene,
                        x,
                        y,
                        width,
                        height,
                        theme.control_radius,
                        theme.focus_ring,
                    );
                }
                let box_size = 14.0_f32;
                let box_y = y + (height - box_size) / 2.0;
                let box_rect = RoundedRect::new(
                    f64::from(x),
                    f64::from(box_y),
                    f64::from(x + box_size),
                    f64::from(box_y + box_size),
                    theme.control_radius,
                );
                let (fill, border_color) = if *disabled {
                    (theme.disabled_button, theme.surface_border)
                } else if *checked {
                    (theme.surface, theme.secondary_text)
                } else if hovered.get() {
                    (theme.surface, theme.secondary_text)
                } else {
                    (theme.input_background, theme.surface_border)
                };
                scene.fill(Fill::NonZero, Affine::IDENTITY, fill, None, &box_rect);
                scene.stroke(
                    &vello::kurbo::Stroke::new(1.0),
                    Affine::IDENTITY,
                    border_color,
                    None,
                    &box_rect,
                );
                if *checked {
                    let check_mark = [
                        PathEl::MoveTo(Point::new(f64::from(x + 3.0), f64::from(box_y + 7.0))),
                        PathEl::LineTo(Point::new(f64::from(x + 5.5), f64::from(box_y + 10.5))),
                        PathEl::LineTo(Point::new(f64::from(x + 11.0), f64::from(box_y + 3.5))),
                    ];
                    let stroke = vello::kurbo::Stroke::new(1.4)
                        .with_caps(vello::kurbo::Cap::Round)
                        .with_join(vello::kurbo::Join::Round);
                    scene.stroke(&stroke, Affine::IDENTITY, theme.text, None, &check_mark[..]);
                } else if *indeterminate {
                    let dash = [
                        PathEl::MoveTo(Point::new(f64::from(x + 3.5), f64::from(box_y + 7.0))),
                        PathEl::LineTo(Point::new(f64::from(x + 10.5), f64::from(box_y + 7.0))),
                    ];
                    let stroke = vello::kurbo::Stroke::new(1.4);
                    scene.stroke(&stroke, Affine::IDENTITY, theme.secondary_text, None, &dash[..]);
                }
            }
            _ => {}
        }
        Ok(())
    }
}
