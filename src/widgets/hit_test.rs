use super::*;

pub(super) fn button_pressed_path(path: &crate::view::NodePath) -> crate::view::NodePath {
    let mut pressed_path = path.clone();
    pressed_path
        .segments
        .push(crate::view::NodePathSegment::Slot(u32::MAX));
    pressed_path
}

pub(super) fn contains(bounds: &ButtonBounds, x: f64, y: f64) -> bool {
    // Inverse-map the pointer into the button's local (pre-paint-transform)
    // space before doing rect math when a parent paint transform is active.
    // Clip groups are recorded absolute and are always tested globally.
    let (rect_x, rect_y) = paint_local_point(bounds.paint_transform, x, y);
    rect_x >= f64::from(bounds.x)
        && rect_y >= f64::from(bounds.y)
        && rect_x < f64::from(bounds.x + bounds.width)
        && rect_y < f64::from(bounds.y + bounds.height)
        && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
}

pub(super) fn drop_target_accepts_internal(
    accepts: &[crate::view::DropAccept],
    payload: &str,
) -> bool {
    use crate::view::DropAccept;
    accepts.is_empty()
        || accepts.contains(&DropAccept::Internal)
        || (accepts.contains(&DropAccept::DockPanel)
            && payload
                .strip_prefix("ame.dock.panel.")
                .is_some_and(|panel| !panel.is_empty()))
}

pub(super) fn drop_target_accepts_file(accepts: &[crate::view::DropAccept], path: &str) -> bool {
    use crate::view::DropAccept;
    if accepts.is_empty() || accepts.contains(&DropAccept::File) {
        return true;
    }
    let extension = std::path::Path::new(path)
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .unwrap_or_default()
        .to_ascii_lowercase();
    let category = match extension.as_str() {
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "svg" | "heic"
        | "avif" | "ico" | "icns" => Some(DropAccept::Image),
        "mp3" | "m4a" | "aac" | "wav" | "flac" | "ogg" | "oga" | "opus" | "aiff" | "mid"
        | "midi" => Some(DropAccept::Audio),
        "mp4" | "m4v" | "mov" | "mkv" | "webm" | "avi" | "wmv" | "mpeg" | "mpg" | "3gp" => {
            Some(DropAccept::Video)
        }
        "txt" | "md" | "markdown" | "csv" | "tsv" | "json" | "xml" | "yaml" | "yml" | "toml"
        | "ini" | "log" | "ame" | "rs" | "py" | "js" | "ts" | "jsx" | "tsx" | "css" | "html"
        | "htm" | "sh" | "c" | "h" | "cpp" => Some(DropAccept::Text),
        _ => None,
    };
    category.is_some_and(|category| accepts.contains(&category))
}

fn transformed_rect(affine: vello::kurbo::Affine, rect: vello::kurbo::Rect) -> vello::kurbo::Rect {
    let corners = [
        affine * vello::kurbo::Point::new(rect.x0, rect.y0),
        affine * vello::kurbo::Point::new(rect.x1, rect.y0),
        affine * vello::kurbo::Point::new(rect.x0, rect.y1),
        affine * vello::kurbo::Point::new(rect.x1, rect.y1),
    ];
    let (mut min_x, mut max_x, mut min_y, mut max_y) = (
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
    );
    for point in corners {
        min_x = min_x.min(point.x);
        max_x = max_x.max(point.x);
        min_y = min_y.min(point.y);
        max_y = max_y.max(point.y);
    }
    vello::kurbo::Rect::new(min_x, min_y, max_x, max_y)
}

pub(super) fn visible_interaction_center(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    clips: &[ClipBounds],
    paint_transform: vello::kurbo::Affine,
) -> Option<(f64, f64)> {
    let node_rect = transformed_rect(
        paint_transform,
        vello::kurbo::Rect::new(
            f64::from(x),
            f64::from(y),
            f64::from(x + width),
            f64::from(y + height),
        ),
    );
    let mut left = node_rect.x0;
    let mut top = node_rect.y0;
    let mut right = node_rect.x1;
    let mut bottom = node_rect.y1;
    if ![left, top, right, bottom].into_iter().all(f64::is_finite) {
        return None;
    }
    for clip in clips {
        let clip_rect = transformed_rect(
            clip.paint_transform,
            vello::kurbo::Rect::new(
                f64::from(clip.x),
                f64::from(clip.y),
                f64::from(clip.x + clip.width),
                f64::from(clip.y + clip.height),
            ),
        );
        left = left.max(clip_rect.x0);
        top = top.max(clip_rect.y0);
        right = right.min(clip_rect.x1);
        bottom = bottom.min(clip_rect.y1);
    }
    if right <= left || bottom <= top {
        return None;
    }
    let world = vello::kurbo::Point::new(left + (right - left) * 0.5, top + (bottom - top) * 0.5);
    let local = paint_transform.inverse() * world;
    Some((local.x, local.y))
}

pub(super) fn contains_selection(bounds: &SelectionBounds, x: f64, y: f64) -> bool {
    let (rect_x, rect_y) = paint_local_point(bounds.paint_transform, x, y);
    rect_x >= f64::from(bounds.x)
        && rect_y >= f64::from(bounds.y)
        && rect_x < f64::from(bounds.x + bounds.width)
        && rect_y < f64::from(bounds.y + bounds.height)
        && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
}

pub(super) fn contains_card(bounds: &CardBounds, x: f64, y: f64) -> bool {
    let (rect_x, rect_y) = paint_local_point(bounds.paint_transform, x, y);
    rect_x >= f64::from(bounds.x)
        && rect_y >= f64::from(bounds.y)
        && rect_x < f64::from(bounds.x + bounds.width)
        && rect_y < f64::from(bounds.y + bounds.height)
        && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
}

pub(super) fn contains_pagination(bounds: &PaginationBounds, x: f64, y: f64) -> bool {
    let (rect_x, rect_y) = paint_local_point(bounds.paint_transform, x, y);
    rect_x >= f64::from(bounds.x)
        && rect_y >= f64::from(bounds.y)
        && rect_x < f64::from(bounds.x + bounds.width)
        && rect_y < f64::from(bounds.y + bounds.height)
        && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
}

pub(super) fn contains_stepper(bounds: &StepperBounds, x: f64, y: f64) -> bool {
    let (rect_x, rect_y) = paint_local_point(bounds.paint_transform, x, y);
    rect_x >= f64::from(bounds.x)
        && rect_y >= f64::from(bounds.y)
        && rect_x < f64::from(bounds.x + bounds.width)
        && rect_y < f64::from(bounds.y + bounds.height)
        && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
}

pub(super) fn contains_hover_action(bounds: &HoverActionBounds, x: f64, y: f64) -> bool {
    let (rect_x, rect_y) = paint_local_point(bounds.paint_transform, x, y);
    rect_x >= f64::from(bounds.x)
        && rect_y >= f64::from(bounds.y)
        && rect_x < f64::from(bounds.x + bounds.width)
        && rect_y < f64::from(bounds.y + bounds.height)
        && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
}

pub(super) fn is_rating_button(bounds: &ButtonBounds) -> bool {
    let Some(tooltip) = bounds.tooltip.as_deref() else {
        return false;
    };
    let mut words = tooltip.split_whitespace();
    matches!(words.next(), Some("Rate"))
        && words.next().is_some_and(|word| word.parse::<u8>().is_ok())
        && matches!(words.next(), Some("of"))
        && words.next().is_some_and(|word| word.parse::<u8>().is_ok())
        && matches!(words.next(), Some("stars"))
}

pub(super) fn contains_select(bounds: &SelectBounds, x: f64, y: f64) -> bool {
    let (rect_x, rect_y) = paint_local_point(bounds.paint_transform, x, y);
    rect_x >= f64::from(bounds.x)
        && rect_y >= f64::from(bounds.y)
        && rect_x < f64::from(bounds.x + bounds.width)
        && rect_y < f64::from(bounds.y + bounds.height)
        && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
}

pub(super) fn contains_drag_source(bounds: &DragSourceBounds, x: f64, y: f64) -> bool {
    let (rect_x, rect_y) = paint_local_point(bounds.paint_transform, x, y);
    rect_x >= f64::from(bounds.x)
        && rect_y >= f64::from(bounds.y)
        && rect_x < f64::from(bounds.x + bounds.width)
        && rect_y < f64::from(bounds.y + bounds.height)
        && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
}

pub(super) fn contains_drop_target(bounds: &DropTargetBounds, x: f64, y: f64) -> bool {
    let (rect_x, rect_y) = paint_local_point(bounds.paint_transform, x, y);
    rect_x >= f64::from(bounds.x)
        && rect_y >= f64::from(bounds.y)
        && rect_x < f64::from(bounds.x + bounds.width)
        && rect_y < f64::from(bounds.y + bounds.height)
        && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
}

pub(super) fn drop_target_visible(bounds: &DropTargetBounds) -> bool {
    clipped_bounds_visible(
        bounds.x,
        bounds.y,
        bounds.width,
        bounds.height,
        &bounds.clips,
        bounds.paint_transform,
    )
}

pub(super) fn drag_source_visible(bounds: &DragSourceBounds) -> bool {
    clipped_bounds_visible(
        bounds.x,
        bounds.y,
        bounds.width,
        bounds.height,
        &bounds.clips,
        bounds.paint_transform,
    )
}

pub(super) fn clipped_bounds_visible(
    x: f32,
    y: f32,
    width: f32,
    height: f32,
    clips: &[ClipBounds],
    paint_transform: vello::kurbo::Affine,
) -> bool {
    if !x.is_finite()
        || !y.is_finite()
        || !width.is_finite()
        || !height.is_finite()
        || width <= 0.0
        || height <= 0.0
    {
        return false;
    }
    let node = transformed_rect(
        paint_transform,
        vello::kurbo::Rect::new(
            f64::from(x),
            f64::from(y),
            f64::from(x + width),
            f64::from(y + height),
        ),
    );
    if ![node.x0, node.x1, node.y0, node.y1]
        .into_iter()
        .all(f64::is_finite)
    {
        return false;
    }
    clips.iter().all(|clip| {
        let clip_rect = transformed_rect(
            clip.paint_transform,
            vello::kurbo::Rect::new(
                f64::from(clip.x),
                f64::from(clip.y),
                f64::from(clip.x + clip.width),
                f64::from(clip.y + clip.height),
            ),
        );
        node.x0 < clip_rect.x1
            && node.x1 > clip_rect.x0
            && node.y0 < clip_rect.y1
            && node.y1 > clip_rect.y0
    })
}

/// Dock-aware drop positioning: `Dock` previews split the target into four
/// edge zones plus a center tab zone; other previews keep the vertical
/// before/inside/after rows.
pub(super) fn drop_position_for_rect(
    preview: crate::view::DropPreview,
    bounds: [f32; 4],
    x: f64,
    y: f64,
) -> crate::event::DropPosition {
    let [left, top, width, height] = bounds;
    if preview == crate::view::DropPreview::Dock {
        let width = f64::from(width);
        let height = f64::from(height);
        if !width.is_finite() || width <= 0.0 || !height.is_finite() || height <= 0.0 {
            return crate::event::DropPosition::Inside;
        }
        let fraction_x = ((x - f64::from(left)) / width).clamp(0.0, 1.0);
        let fraction_y = ((y - f64::from(top)) / height).clamp(0.0, 1.0);
        let edge_x = fraction_x.min(1.0 - fraction_x);
        let edge_y = fraction_y.min(1.0 - fraction_y);
        if edge_x <= 0.24 && edge_x <= edge_y {
            return if fraction_x < 0.5 {
                crate::event::DropPosition::Left
            } else {
                crate::event::DropPosition::Right
            };
        }
        if edge_y <= 0.24 {
            return if fraction_y < 0.5 {
                crate::event::DropPosition::Top
            } else {
                crate::event::DropPosition::Bottom
            };
        }
        return crate::event::DropPosition::Inside;
    }
    drop_position_from_y(top, height, y)
}

pub(super) fn drop_position_from_y(top: f32, height: f32, y: f64) -> crate::event::DropPosition {
    let height = f64::from(height);
    if !height.is_finite() || height <= 0.0 {
        return crate::event::DropPosition::Inside;
    }
    let fraction = ((y - f64::from(top)) / height).clamp(0.0, 1.0);
    crate::selection::insertion_for_drop(crate::selection::DropTargetZones::default(), fraction)
        .drop_position()
}

pub(super) fn contains_overlay(bounds: &OverlayDismissBounds, x: f64, y: f64) -> bool {
    x >= f64::from(bounds.x)
        && x <= f64::from(bounds.x + bounds.width)
        && y >= f64::from(bounds.y)
        && y <= f64::from(bounds.y + bounds.height)
}

pub(super) fn contains_context_menu_target(bounds: &ContextMenuBounds, x: f64, y: f64) -> bool {
    let (rect_x, rect_y) = paint_local_point(bounds.paint_transform, x, y);
    rect_x >= f64::from(bounds.x)
        && rect_y >= f64::from(bounds.y)
        && rect_x < f64::from(bounds.x + bounds.width)
        && rect_y < f64::from(bounds.y + bounds.height)
        && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
}

pub(super) fn paint_local_point(transform: vello::kurbo::Affine, x: f64, y: f64) -> (f64, f64) {
    if transform == vello::kurbo::Affine::IDENTITY {
        return (x, y);
    }
    let det = transform.determinant();
    if !det.is_finite() || det.abs() <= 1e-12 {
        return (f64::NAN, f64::NAN);
    }
    let point = transform.inverse() * vello::kurbo::Point::new(x, y);
    (point.x, point.y)
}

pub(super) fn contains_slider(bounds: &SliderBounds, x: f64, y: f64) -> bool {
    let (rect_x, rect_y) = paint_local_point(bounds.paint_transform, x, y);
    rect_x >= f64::from(bounds.x)
        && rect_y >= f64::from(bounds.y)
        && rect_x <= f64::from(bounds.x + bounds.width)
        && rect_y <= f64::from(bounds.y + bounds.height)
        && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
}

pub(super) fn split_divider_contains(
    bounds: &SplitPaneBounds,
    x: f64,
    y: f64,
    direction: crate::rtl_layout::TextDirection,
) -> bool {
    let (local_x, local_y) = paint_local_point(bounds.paint_transform, x, y);
    let in_clip = bounds.clips.iter().all(|clip| contains_clip(clip, x, y));
    let near_divider = if bounds.axis == crate::view::StackAxis::Horizontal {
        let divider_x = if direction.is_rtl() {
            bounds.x + bounds.width * (1.0 - bounds.ratio)
        } else {
            bounds.x + bounds.width * bounds.ratio
        };
        (local_x as f32 - divider_x).abs() <= 6.0
            && local_y as f32 >= bounds.y
            && local_y as f32 <= bounds.y + bounds.height
    } else {
        (local_y as f32 - (bounds.y + bounds.height * bounds.ratio)).abs() <= 6.0
            && local_x as f32 >= bounds.x
            && local_x as f32 <= bounds.x + bounds.width
    };
    in_clip && near_divider
}

pub(super) fn contains_field(bounds: &TextFieldBounds, x: f64, y: f64) -> bool {
    let (rect_x, rect_y) = paint_local_point(bounds.paint_transform, x, y);
    rect_x >= f64::from(bounds.x)
        && rect_y >= f64::from(bounds.y)
        && rect_x < f64::from(bounds.x + bounds.width)
        && rect_y < f64::from(bounds.y + bounds.height)
        && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
}

pub(super) fn contains_clip(bounds: &ClipBounds, x: f64, y: f64) -> bool {
    let (local_x, local_y) = paint_local_point(bounds.paint_transform, x, y);
    local_x >= f64::from(bounds.x)
        && local_y >= f64::from(bounds.y)
        && local_x < f64::from(bounds.x + bounds.width)
        && local_y < f64::from(bounds.y + bounds.height)
}

pub(super) fn usable_scale_factor(scale_factor: f32) -> f32 {
    if scale_factor.is_finite() && scale_factor > 0.0 {
        scale_factor
    } else {
        1.0
    }
}

pub(super) fn selection_range(editor: &TextEditorState, value: &str) -> (usize, usize) {
    let cursor = clamp_boundary(value, editor.cursor);
    let anchor = clamp_boundary(value, editor.anchor);
    (cursor.min(anchor), cursor.max(anchor))
}

pub(super) fn line_at_byte(value: &str, index: usize) -> (usize, usize) {
    let index = clamp_boundary(value, index);
    let line = value[..index].bytes().filter(|byte| *byte == b'\n').count();
    let start = value[..index].rfind('\n').map_or(0, |newline| newline + 1);
    (line, start)
}

pub(super) fn contains_gesture_surface(bounds: &GestureSurfaceBounds, x: f64, y: f64) -> bool {
    let (rect_x, rect_y) = paint_local_point(bounds.paint_transform, x, y);
    rect_x >= f64::from(bounds.x)
        && rect_y >= f64::from(bounds.y)
        && rect_x < f64::from(bounds.x + bounds.width)
        && rect_y < f64::from(bounds.y + bounds.height)
        && bounds.clips.iter().all(|clip| contains_clip(clip, x, y))
}

impl WidgetRenderer {
    /// Return the topmost visible canvas slot under a logical pointer position.
    /// The mutable borrow allows lazy construction of the current-layout index.
    pub fn canvas_at(&mut self, x: f64, y: f64) -> Option<(&str, crate::app::CanvasBounds)> {
        if !x.is_finite() || !y.is_finite() {
            return None;
        }
        let any_transformed = self
            .canvas_paint_transforms
            .iter()
            .any(|t| *t != vello::kurbo::Affine::IDENTITY);
        let indices: Vec<usize> = if any_transformed {
            (0..self.canvas_bounds.len()).collect()
        } else {
            self.canvas_hit_index
                .candidates(
                    self.canvas_bounds.len(),
                    |index| {
                        let (_, bounds) = &self.canvas_bounds[index];
                        [
                            bounds.clip_x,
                            bounds.clip_y,
                            bounds.clip_width,
                            bounds.clip_height,
                        ]
                    },
                    x,
                    y,
                )
                .into_iter()
                .collect()
        };
        let index = indices.into_iter().rev().find(|index| {
            self.canvas_bounds.get(*index).is_some_and(|(_, bounds)| {
                let transform = self
                    .canvas_paint_transforms
                    .get(*index)
                    .copied()
                    .unwrap_or(vello::kurbo::Affine::IDENTITY);
                let (lx, ly) = paint_local_point(transform, x, y);
                lx >= f64::from(bounds.clip_x)
                    && ly >= f64::from(bounds.clip_y)
                    && lx < f64::from(bounds.clip_x + bounds.clip_width)
                    && ly < f64::from(bounds.clip_y + bounds.clip_height)
            })
        })?;
        self.canvas_bounds
            .get(index)
            .map(|(id, bounds)| (id.as_str(), *bounds))
    }

    pub fn canvas_local_point(&self, canvas_id: &str, x: f64, y: f64) -> (f64, f64) {
        let Some(&index) = self.canvas_by_id.get(canvas_id) else {
            return (x, y);
        };
        let Some((_, bounds)) = self.canvas_bounds.get(index) else {
            return (x, y);
        };
        let transform = self
            .canvas_paint_transforms
            .get(index)
            .copied()
            .unwrap_or(vello::kurbo::Affine::IDENTITY);
        let (lx, ly) = paint_local_point(transform, x, y);
        (lx - f64::from(bounds.x), ly - f64::from(bounds.y))
    }
}

#[cfg(test)]
mod reorder_drop_position_tests {
    use super::*;
    use crate::event::DropPosition;

    #[test]
    fn row_drop_zones_match_the_pure_insertion_policy() {
        for (fraction, expected) in [
            (0.0, DropPosition::Before),
            (0.25, DropPosition::Before),
            (0.5, DropPosition::Inside),
            (0.75, DropPosition::After),
            (1.0, DropPosition::After),
        ] {
            assert_eq!(
                drop_position_from_y(100.0, 40.0, 100.0 + 40.0 * fraction),
                expected,
                "fraction {fraction} drifted from the shared insertion policy"
            );
        }
    }

    #[test]
    fn degenerate_row_height_is_inside_not_a_panic() {
        assert_eq!(drop_position_from_y(0.0, 0.0, 10.0), DropPosition::Inside);
        assert_eq!(
            drop_position_from_y(0.0, f32::NAN, 10.0),
            DropPosition::Inside
        );
    }
}

#[cfg(test)]
mod clipped_visibility_tests {
    use super::*;

    #[test]
    fn non_finite_bounds_are_never_visible() {
        let no_clips: &[ClipBounds] = &[];
        for (x, y, width, height) in [
            (f32::NAN, 0.0, 10.0, 10.0),
            (0.0, f32::INFINITY, 10.0, 10.0),
            (0.0, 0.0, f32::NAN, 10.0),
            (0.0, 0.0, 10.0, f32::INFINITY),
        ] {
            assert!(!clipped_bounds_visible(
                x,
                y,
                width,
                height,
                no_clips,
                vello::kurbo::Affine::IDENTITY
            ));
        }
    }
}

#[cfg(test)]
mod paint_local_point_tests {
    use super::paint_local_point;
    use vello::kurbo::Affine;

    #[test]
    fn singular_transform_returns_nan_instead_of_panicking_or_inf() {
        let (lx, ly) = paint_local_point(Affine::scale(0.0), 10.0, 20.0);
        assert!(lx.is_nan() && ly.is_nan());
    }
}
