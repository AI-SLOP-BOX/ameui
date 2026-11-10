use super::*;

/// Paints the active-drop highlight for a compatible drag position.
pub fn paint_drop_preview(
    scene: &mut Scene,
    preview: crate::view::DropPreview,
    position: crate::event::DropPosition,
    bounds: [f32; 4],
    theme: &Theme,
) {
    let [x, y, width, height] = bounds;
    match preview {
        crate::view::DropPreview::None => {}
        crate::view::DropPreview::Outline => {
            let target = RoundedRect::new(
                f64::from(x + 1.0),
                f64::from(y + 1.0),
                f64::from(x + width - 1.0),
                f64::from(y + height - 1.0),
                theme.control_radius,
            );
            scene.stroke(
                &vello::kurbo::Stroke::new(2.0),
                Affine::IDENTITY,
                theme.accent,
                None,
                &target,
            );
        }
        crate::view::DropPreview::Highlight => {
            let target = RoundedRect::new(
                f64::from(x + 1.0),
                f64::from(y + 1.0),
                f64::from(x + width - 1.0),
                f64::from(y + height - 1.0),
                theme.control_radius,
            );
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                theme.accent.with_alpha(0.14),
                None,
                &target,
            );
            scene.stroke(
                &vello::kurbo::Stroke::new(1.5),
                Affine::IDENTITY,
                theme.accent,
                None,
                &target,
            );
        }
        crate::view::DropPreview::Ghost => {
            let target = RoundedRect::new(
                f64::from(x + 1.0),
                f64::from(y + 1.0),
                f64::from(x + width - 1.0),
                f64::from(y + height - 1.0),
                theme.control_radius,
            );
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                theme.accent.with_alpha(0.08),
                None,
                &target,
            );
            scene.stroke(
                &vello::kurbo::Stroke::new(1.0),
                Affine::IDENTITY,
                theme.accent.with_alpha(0.65),
                None,
                &target,
            );
        }
        crate::view::DropPreview::Dock => {
            let inset_x = width * 0.24;
            let inset_y = height * 0.24;
            let (left, top, right, bottom) = match position {
                crate::event::DropPosition::Left => (x, y, x + inset_x, y + height),
                crate::event::DropPosition::Right => {
                    (x + width - inset_x, y, x + width, y + height)
                }
                crate::event::DropPosition::Top | crate::event::DropPosition::Before => {
                    (x, y, x + width, y + inset_y)
                }
                crate::event::DropPosition::Bottom | crate::event::DropPosition::After => {
                    (x, y + height - inset_y, x + width, y + height)
                }
                crate::event::DropPosition::Inside => (
                    x + inset_x,
                    y + inset_y,
                    x + width - inset_x,
                    y + height - inset_y,
                ),
            };
            // Dock zones can be narrow near a target's edge. Scale the inset
            // to the zone itself so small panes never produce inverted
            // rounded bounds.
            let zone_width = (right - left).max(0.0);
            let zone_height = (bottom - top).max(0.0);
            let zone_inset_x = zone_width.min(2.0) * 0.25;
            let zone_inset_y = zone_height.min(2.0) * 0.25;
            let radius = theme.control_radius.min(f64::from(
                ((zone_width - zone_inset_x * 2.0).min(zone_height - zone_inset_y * 2.0) * 0.5)
                    .max(0.0),
            ));
            let target = RoundedRect::new(
                f64::from(left + zone_inset_x),
                f64::from(top + zone_inset_y),
                f64::from(right - zone_inset_x),
                f64::from(bottom - zone_inset_y),
                radius,
            );
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                theme.accent.with_alpha(0.18),
                None,
                &target,
            );
            scene.stroke(
                &vello::kurbo::Stroke::new(1.5),
                Affine::IDENTITY,
                theme.accent,
                None,
                &target,
            );
        }
        crate::view::DropPreview::InsertionMarker => match position {
            crate::event::DropPosition::Before => {
                let marker_y = f64::from(y + 2.0);
                let marker = vello::kurbo::Line::new(
                    (f64::from(x + 7.0), marker_y),
                    (f64::from(x + width - 7.0), marker_y),
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(3.0),
                    Affine::IDENTITY,
                    theme.accent,
                    None,
                    &marker,
                );
            }
            crate::event::DropPosition::After => {
                let marker_y = f64::from(y + height - 2.0);
                let marker = vello::kurbo::Line::new(
                    (f64::from(x + 7.0), marker_y),
                    (f64::from(x + width - 7.0), marker_y),
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(3.0),
                    Affine::IDENTITY,
                    theme.accent,
                    None,
                    &marker,
                );
            }
            crate::event::DropPosition::Inside => {
                let target = RoundedRect::new(
                    f64::from(x + 1.0),
                    f64::from(y + 1.0),
                    f64::from(x + width - 1.0),
                    f64::from(y + height - 1.0),
                    theme.control_radius,
                );
                scene.stroke(
                    &vello::kurbo::Stroke::new(2.0),
                    Affine::IDENTITY,
                    theme.accent,
                    None,
                    &target,
                );
            }
            crate::event::DropPosition::Left
            | crate::event::DropPosition::Right
            | crate::event::DropPosition::Top
            | crate::event::DropPosition::Bottom => {}
        },
    }
}
