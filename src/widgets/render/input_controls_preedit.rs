use vello::{
    Scene,
    kurbo::{Affine, Rect},
    peniko::Fill,
};

use super::super::{TextEditorState, WidgetRenderer, clamp_boundary};
use crate::theme::Theme;

#[allow(clippy::too_many_arguments)]
pub(super) fn draw_ime_preedit_segments(
    renderer: &mut WidgetRenderer,
    scene: &mut Scene,
    theme: &Theme,
    editor_value: &TextEditorState,
    display_value: &str,
    comp_start: usize,
    comp_end: usize,
    masked: bool,
    multiline: bool,
    text_x: f32,
    y: f32,
    single_line_top: f32,
    content_width: f32,
    editor_font_size: f32,
    editor_line_height: f32,
    horizontal_scroll: f32,
    vertical_scroll: f32,
) {
    let active_clause = (!masked)
        .then_some(editor_value.preedit_cursor)
        .flatten()
        .and_then(|(seg_start, seg_end)| {
            let start = clamp_boundary(display_value, comp_start + seg_start).min(comp_end);
            let end = clamp_boundary(display_value, comp_start + seg_end).min(comp_end);
            (start < end).then_some((start, end))
        });

    if multiline {
        if let Some((active_start, active_end)) = active_clause {
            // Draw unselected segments with a thinner muted underline and a small gap
            // at the clause boundary so active vs. trailing segments read clearly
            // without a muddy background highlight box.
            for (seg_s, seg_e) in [(comp_start, active_start), (active_end, comp_end)] {
                if seg_s < seg_e {
                    for (span_x, line_top, span_width, span_line_height) in renderer
                        .text_area_selection_spans(
                            display_value,
                            content_width,
                            seg_s,
                            seg_e,
                            editor_font_size,
                        )
                    {
                        let underline_top =
                            y + 12.0 + line_top + span_line_height - vertical_scroll - 2.5;
                        let left = text_x + span_x + if seg_s == active_end { 1.5 } else { 0.0 };
                        let right = text_x + span_x + span_width.max(1.0)
                            - if seg_e == active_start { 1.5 } else { 0.0 };
                        let underline = Rect::new(
                            f64::from(left),
                            f64::from(underline_top),
                            f64::from(right.max(left + 1.0)),
                            f64::from(underline_top + 1.5),
                        );
                        scene.fill(
                            Fill::NonZero,
                            Affine::IDENTITY,
                            theme.secondary_text,
                            None,
                            &underline,
                        );
                    }
                }
            }
            for (span_x, line_top, span_width, span_line_height) in renderer
                .text_area_selection_spans(
                    display_value,
                    content_width,
                    active_start,
                    active_end,
                    editor_font_size,
                )
            {
                let underline_top = y + 12.0 + line_top + span_line_height - vertical_scroll - 2.5;
                let left = text_x + span_x + if comp_start < active_start { 1.5 } else { 0.0 };
                let right = text_x + span_x + span_width.max(1.0)
                    - if active_end < comp_end { 1.5 } else { 0.0 };
                let underline = Rect::new(
                    f64::from(left),
                    f64::from(underline_top),
                    f64::from(right.max(left + 1.0)),
                    f64::from(underline_top + 2.5),
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.ime_underline,
                    None,
                    &underline,
                );
            }
        } else {
            for (span_x, line_top, span_width, span_line_height) in renderer
                .text_area_selection_spans(
                    display_value,
                    content_width,
                    comp_start,
                    comp_end,
                    editor_font_size,
                )
            {
                let underline_top = y + 12.0 + line_top + span_line_height - vertical_scroll - 2.5;
                let underline = Rect::new(
                    f64::from(text_x + span_x),
                    f64::from(underline_top),
                    f64::from(text_x + span_x + span_width.max(1.0)),
                    f64::from(underline_top + 2.0),
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    theme.ime_underline,
                    None,
                    &underline,
                );
            }
        }
        return;
    }

    let underline_top = single_line_top + editor_line_height - 2.5;
    if let Some((active_start, active_end)) = active_clause {
        for (seg_s, seg_e) in [(comp_start, active_start), (active_end, comp_end)] {
            if seg_s < seg_e {
                for (span_x, span_w) in renderer.text_field_selection_spans(
                    display_value,
                    seg_s,
                    seg_e,
                    editor_font_size,
                    content_width,
                ) {
                    let left = text_x + span_x - horizontal_scroll
                        + if seg_s == active_end { 1.5 } else { 0.0 };
                    let right = text_x + span_x + span_w.max(1.0)
                        - horizontal_scroll
                        - if seg_e == active_start { 1.5 } else { 0.0 };
                    let underline = Rect::new(
                        f64::from(left),
                        f64::from(underline_top),
                        f64::from(right.max(left + 1.0)),
                        f64::from(underline_top + 1.5),
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        theme.secondary_text,
                        None,
                        &underline,
                    );
                }
            }
        }
        for (span_x, span_w) in renderer.text_field_selection_spans(
            display_value,
            active_start,
            active_end,
            editor_font_size,
            content_width,
        ) {
            let left = text_x + span_x - horizontal_scroll
                + if comp_start < active_start { 1.5 } else { 0.0 };
            let right = text_x + span_x + span_w.max(1.0)
                - horizontal_scroll
                - if active_end < comp_end { 1.5 } else { 0.0 };
            let active_line = Rect::new(
                f64::from(left),
                f64::from(underline_top),
                f64::from(right.max(left + 1.0)),
                f64::from(underline_top + 2.5),
            );
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                theme.ime_underline,
                None,
                &active_line,
            );
        }
    } else {
        for (span_x, span_w) in renderer.text_field_selection_spans(
            display_value,
            comp_start,
            comp_end,
            editor_font_size,
            content_width,
        ) {
            let start_x = text_x + span_x - horizontal_scroll;
            let end_x = text_x + span_x + span_w.max(1.0) - horizontal_scroll;
            let underline = Rect::new(
                f64::from(start_x),
                f64::from(underline_top),
                f64::from(end_x.max(start_x + 1.0)),
                f64::from(underline_top + 2.0),
            );
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                theme.ime_underline,
                None,
                &underline,
            );
        }
    }
}
