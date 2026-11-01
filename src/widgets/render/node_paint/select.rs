use vello::kurbo::{Affine, PathEl, Point, Rect, RoundedRect};
use vello::peniko::Fill;
use vello::Scene;

use crate::theme::Theme;
use crate::widgets::SelectOption;

pub(crate) fn paint_select(
    scene: &mut Scene,
    theme: &Theme,
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    focused: bool,
    interactive: bool,
    options: &[SelectOption],
    selected: usize,
) {
    if interactive {
        if focused {
            let focus_rect = RoundedRect::new(
                f64::from(x - 2.0),
                f64::from(y - 2.0),
                f64::from(x + width + 2.0),
                f64::from(y + height + 2.0),
                theme.control_radius + 2.0,
            );
            scene.stroke(
                &vello::kurbo::Stroke::new(2.0),
                Affine::IDENTITY,
                theme.focus_ring,
                None,
                &focus_rect,
            );
        }
        let border_rect = RoundedRect::new(
            f64::from(x),
            f64::from(y),
            f64::from(x + width),
            f64::from(y + height),
            theme.control_radius,
        );
        scene.fill(Fill::NonZero, Affine::IDENTITY, theme.surface_border, None, &border_rect);
    }
    let body_rect = RoundedRect::new(
        f64::from(x + 1.0),
        f64::from(y + 1.0),
        f64::from(x + width - 1.0),
        f64::from(y + height - 1.0),
        (theme.control_radius - 1.0).max(0.0),
    );
    scene.fill(Fill::NonZero, Affine::IDENTITY, theme.surface, None, &body_rect);

    let chevron_x = x + width - 16.0;
    let chevron_y = y + height * 0.5;
    let chevron = [
        PathEl::MoveTo(Point::new(f64::from(chevron_x - 3.5), f64::from(chevron_y - 2.0))),
        PathEl::LineTo(Point::new(f64::from(chevron_x), f64::from(chevron_y + 1.5))),
        PathEl::LineTo(Point::new(f64::from(chevron_x + 3.5), f64::from(chevron_y - 2.0))),
    ];
    let stroke = vello::kurbo::Stroke::new(1.2).with_caps(vello::kurbo::Cap::Round).with_join(vello::kurbo::Join::Round);
    scene.stroke(&stroke, Affine::IDENTITY, theme.secondary_text, None, &chevron[..]);
}
