use super::*;
use crate::layout::LayoutBox;
use vello::Scene;
use vello::kurbo::{Affine, RoundedRect};
use vello::peniko::Fill;

/// Formats a ruler tick label: whole seconds and above as M:SS, sub-second
/// steps as M:SS.d with the precision the step implies.
pub(crate) fn format_tick_label(time: f64) -> String {
    let total_seconds = time.max(0.0);
    let minutes = (total_seconds / 60.0).floor();
    let seconds = total_seconds - minutes * 60.0;
    if seconds >= 59.95 {
        // Carry rounding artifacts into the next minute.
        let minutes = minutes + 1.0;
        return format!("{minutes:.0}:00");
    }
    format!("{minutes:.0}:{seconds:04.1}")
}

impl WidgetRenderer {
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn paint_timeline_node(
        &mut self,
        scene: &mut Scene,
        node: &ViewNode,
        bounds: LayoutBox,
        x: f32,
        y: f32,
        states: &mut ViewStateStore,
        theme: &Theme,
    ) {
        let ViewKind::Timeline {
            playhead,
            duration,
            zoom: declared_zoom,
            offset: declared_offset,
            height: declared_height,
            ruler_height,
            header_indent,
            axis,
            time_signature_changes,
            markers,
            loop_region,
            loop_gesture_band,
            selection,
            disabled,
            ..
        } = &node.kind
        else {
            return;
        };
        let width = bounds.size.width.max(120.0);
        let total_height = (*declared_height as f32).min(bounds.size.height.max(32.0));
        let ruler_h = (*ruler_height as f32).min(total_height);
        let indent_f = (*header_indent as f32).min(width.max(0.0));
        let timeline_w = (width - indent_f).max(0.0);
        let navigation = self.timeline_navigation(
            states,
            &node.identity,
            *duration,
            timeline_w,
            *declared_zoom,
            *declared_offset,
        );
        let zoom = navigation.zoom;
        let offset = navigation.offset;
        let time_to_x =
            |time: f64| -> f32 { x + indent_f + ((time - offset) * f64::from(zoom)) as f32 };
        let track_top = y + ruler_h;

        // Ruler background and baseline.
        let ruler_rect = RoundedRect::new(
            f64::from(x),
            f64::from(y),
            f64::from(x + width),
            f64::from(track_top),
            0.0,
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            theme.secondary_button,
            None,
            &ruler_rect,
        );
        scene.stroke(
            &vello::kurbo::Stroke::new(1.0),
            Affine::IDENTITY,
            theme.surface_border,
            None,
            &vello::kurbo::Line::new(
                (f64::from(x), f64::from(track_top)),
                (f64::from(x + width), f64::from(track_top)),
            ),
        );

        // Header indent divider line (if indented)
        if indent_f > 0.0 {
            scene.stroke(
                &vello::kurbo::Stroke::new(1.0),
                Affine::IDENTITY,
                theme.surface_border,
                None,
                &vello::kurbo::Line::new(
                    (f64::from(x + indent_f), f64::from(y)),
                    (f64::from(x + indent_f), f64::from(y + total_height)),
                ),
            );
        }

        // Ruler tick spacing and labels.
        let label_font = self.theme.caption_font_size;
        let (label_width, min_major_px) = self.timeline_ruler_metrics_for_axis(axis);

        match axis {
            crate::view::TimelineTimeAxis::Beats {
                bpm,
                numerator,
                denominator,
            } => {
                let sec_per_beat = 60.0 / bpm.max(1.0);
                let beats_per_measure = *numerator as f64;
                let sec_per_measure =
                    sec_per_beat * beats_per_measure * (4.0 / *denominator as f64);
                let px_per_measure = sec_per_measure * f64::from(zoom);

                // Adaptive measure subdivision: whole measures if enough room, or N measures
                let measures_step = if px_per_measure >= min_major_px {
                    1.0
                } else {
                    (min_major_px / px_per_measure.max(1.0)).ceil()
                };
                let major_step_sec = sec_per_measure * measures_step;
                let beat_step_sec = if px_per_measure >= min_major_px * 2.0 {
                    sec_per_beat
                } else {
                    major_step_sec
                };

                let mut tick_time = (offset / beat_step_sec).floor() * beat_step_sec;
                while tick_time <= offset + f64::from(timeline_w) / f64::from(zoom) {
                    if tick_time >= 0.0 && tick_time <= *duration {
                        let tick_x = time_to_x(tick_time);
                        if tick_x >= x + indent_f {
                            let measure_num = (tick_time / sec_per_measure).round();
                            let is_major = (tick_time - measure_num * sec_per_measure).abs() < 1e-6
                                && (measure_num % measures_step).abs() < 1e-6;
                            let tick_top = if is_major { y + 4.0 } else { y + ruler_h - 6.0 };
                            scene.stroke(
                                &vello::kurbo::Stroke::new(1.0),
                                Affine::IDENTITY,
                                if is_major {
                                    theme.secondary_text
                                } else {
                                    theme.surface_border
                                },
                                None,
                                &vello::kurbo::Line::new(
                                    (f64::from(tick_x), f64::from(tick_top)),
                                    (f64::from(tick_x), f64::from(track_top)),
                                ),
                            );
                            if is_major {
                                let label = format!("{}", measure_num as i64 + 1);
                                self.draw_text(
                                    scene,
                                    &label,
                                    tick_x + 3.0,
                                    y + 2.0,
                                    label_width + 8.0,
                                    ruler_h - 10.0,
                                    label_font,
                                    theme.secondary_text,
                                    Wrap::None,
                                );
                            }
                        }
                    }
                    tick_time += beat_step_sec;
                }
            }
            crate::view::TimelineTimeAxis::BeatsDomain {
                numerator,
                denominator,
            } => {
                // Pure beat space: ticks land on exact beat fractions
                // regardless of tempo, so the ruler stays aligned with
                // a host canvas that grids in musical position.
                let visible_end = offset + f64::from(timeline_w) / f64::from(zoom);
                if time_signature_changes.is_empty() {
                    let beats_per_measure = f64::from(*numerator) * (4.0 / f64::from(*denominator));
                    let (major_step, minor_step) =
                        timeline_beat_domain_steps(zoom, min_major_px, *numerator, *denominator);
                    let mut tick_beat = (offset / minor_step).floor() * minor_step;
                    while tick_beat <= visible_end {
                        if tick_beat >= 0.0 && tick_beat <= *duration {
                            let tick_x = time_to_x(tick_beat);
                            if tick_x >= x + indent_f {
                                let major_index = (tick_beat / major_step).round();
                                let is_major = (tick_beat - major_index * major_step).abs() < 1e-6;
                                let tick_top = if is_major { y + 4.0 } else { y + ruler_h - 6.0 };
                                scene.stroke(
                                    &vello::kurbo::Stroke::new(1.0),
                                    Affine::IDENTITY,
                                    if is_major {
                                        theme.secondary_text
                                    } else {
                                        theme.surface_border
                                    },
                                    None,
                                    &vello::kurbo::Line::new(
                                        (f64::from(tick_x), f64::from(tick_top)),
                                        (f64::from(tick_x), f64::from(track_top)),
                                    ),
                                );
                                if is_major {
                                    let measure_num = (tick_beat / beats_per_measure).round();
                                    let label = format!("{}", measure_num as i64 + 1);
                                    self.draw_text(
                                        scene,
                                        &label,
                                        tick_x + 3.0,
                                        y + 2.0,
                                        label_width + 8.0,
                                        ruler_h - 10.0,
                                        label_font,
                                        theme.secondary_text,
                                        Wrap::None,
                                    );
                                }
                            }
                        }
                        tick_beat += minor_step;
                    }
                } else {
                    for tick in compute_beats_domain_ticks(
                        offset,
                        visible_end,
                        *duration,
                        zoom,
                        min_major_px,
                        *numerator,
                        *denominator,
                        time_signature_changes,
                    ) {
                        let tick_x = time_to_x(tick.beat);
                        if tick_x < x + indent_f {
                            continue;
                        }
                        let tick_top = if tick.is_major {
                            y + 4.0
                        } else {
                            y + ruler_h - 6.0
                        };
                        scene.stroke(
                            &vello::kurbo::Stroke::new(1.0),
                            Affine::IDENTITY,
                            if tick.is_major {
                                theme.secondary_text
                            } else {
                                theme.surface_border
                            },
                            None,
                            &vello::kurbo::Line::new(
                                (f64::from(tick_x), f64::from(tick_top)),
                                (f64::from(tick_x), f64::from(track_top)),
                            ),
                        );
                        if let Some(measure_num) = tick.measure_number {
                            let label = format!("{measure_num}");
                            self.draw_text(
                                scene,
                                &label,
                                tick_x + 3.0,
                                y + 2.0,
                                label_width + 8.0,
                                ruler_h - 10.0,
                                label_font,
                                theme.secondary_text,
                                Wrap::None,
                            );
                        }
                    }
                }
            }
            crate::view::TimelineTimeAxis::Seconds => {
                let step = timeline_major_tick_step(zoom, min_major_px);
                let minor_step = step / 5.0;
                let mut tick_time = (offset / minor_step).floor() * minor_step;
                while tick_time <= offset + f64::from(timeline_w) / f64::from(zoom) {
                    if tick_time >= 0.0 && tick_time <= *duration {
                        let tick_x = time_to_x(tick_time);
                        if tick_x >= x + indent_f {
                            let is_major = (tick_time / step - (tick_time / step).round()).abs()
                                < 1e-9
                                && (tick_time / step).round() * step == tick_time;
                            let tick_top = if is_major { y + 4.0 } else { y + ruler_h - 6.0 };
                            scene.stroke(
                                &vello::kurbo::Stroke::new(1.0),
                                Affine::IDENTITY,
                                theme.surface_border,
                                None,
                                &vello::kurbo::Line::new(
                                    (f64::from(tick_x), f64::from(tick_top)),
                                    (f64::from(tick_x), f64::from(track_top)),
                                ),
                            );
                            if is_major {
                                let label = format_tick_label(tick_time);
                                self.draw_text(
                                    scene,
                                    &label,
                                    tick_x + 3.0,
                                    y + 2.0,
                                    label_width + 8.0,
                                    ruler_h - 10.0,
                                    label_font,
                                    theme.secondary_text,
                                    Wrap::None,
                                );
                            }
                        }
                    }
                    tick_time += minor_step;
                }
            }
        }

        // Track background.
        let track_rect = RoundedRect::new(
            f64::from(x),
            f64::from(track_top),
            f64::from(x + width),
            f64::from(y + total_height),
            0.0,
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            theme.background,
            None,
            &track_rect,
        );

        // Subtle idle band when loop_gesture_band is enabled and no loop is set yet.
        if *loop_gesture_band && loop_region.is_none() && timeline_w > 0.0 {
            let idle_band = RoundedRect::new(
                f64::from(x + indent_f),
                f64::from(track_top),
                f64::from(x + width),
                f64::from(y + total_height),
                0.0,
            );
            scene.fill(
                vello::peniko::Fill::EvenOdd,
                Affine::IDENTITY,
                theme.accent.multiply_alpha(0.06),
                None,
                &idle_band,
            );
        }

        // Loop and selection bands span the full track height.
        for (idx, (start, end, color)) in [
            loop_region.map(|(start, end)| (start, end, theme.accent)),
            selection.map(|(start, end)| (start, end, theme.focus_ring)),
        ]
        .into_iter()
        .enumerate()
        .filter_map(|(idx, opt)| opt.map(|v| (idx, v)))
        {
            let band_x = time_to_x(start);
            let band_right = time_to_x(end);
            let visible_left = band_x.max(x);
            let visible_right = band_right.min(x + width);
            if visible_right > visible_left {
                let band = RoundedRect::new(
                    f64::from(visible_left),
                    f64::from(track_top),
                    f64::from(visible_right),
                    f64::from(y + total_height),
                    0.0,
                );
                scene.fill(
                    vello::peniko::Fill::EvenOdd,
                    Affine::IDENTITY,
                    color.multiply_alpha(0.25),
                    None,
                    &band,
                );
                // Always-visible locator handles at loop endpoints (REQ-678).
                if idx == 0 {
                    let handle_h = (y + total_height - track_top).min(8.0);
                    for (hx, dir) in [(band_x, 1.0_f64), (band_right, -1.0_f64)] {
                        if hx >= x - 2.0 && hx <= x + width + 2.0 {
                            scene.stroke(
                                &vello::kurbo::Stroke::new(2.0),
                                Affine::IDENTITY,
                                color,
                                None,
                                &vello::kurbo::Line::new(
                                    (f64::from(hx), f64::from(track_top)),
                                    (f64::from(hx), f64::from(y + total_height)),
                                ),
                            );
                            if handle_h > 2.0 {
                                let mut flag = vello::kurbo::BezPath::new();
                                flag.move_to((f64::from(hx), f64::from(track_top)));
                                flag.line_to((f64::from(hx) + dir * 6.0, f64::from(track_top)));
                                flag.line_to((f64::from(hx), f64::from(track_top) + f64::from(handle_h)));
                                flag.close_path();
                                scene.fill(Fill::NonZero, Affine::IDENTITY, color, None, &flag);
                            }
                        }
                    }
                }
            }
        }

        // Markers: a full-height line (and optional range span band) plus a flag label in the ruler.
        for marker in markers {
            let marker_color = parse_marker_color(marker.color.as_deref(), theme.accent);
            let marker_x = time_to_x(marker.time);
            if let Some(end) = marker.end
                && end > marker.time
            {
                let end_x = time_to_x(end);
                let left = marker_x.max(x);
                let right = end_x.min(x + width);
                if right > left {
                    let span_rect = Rect::new(
                        f64::from(left),
                        f64::from(y),
                        f64::from(right),
                        f64::from(y + total_height),
                    );
                    scene.fill(
                        Fill::NonZero,
                        Affine::IDENTITY,
                        marker_color.multiply_alpha(0.16),
                        None,
                        &span_rect,
                    );
                }
                if end_x >= x - 2.0 && end_x <= x + width + 2.0 {
                    scene.stroke(
                        &vello::kurbo::Stroke::new(1.5),
                        Affine::IDENTITY,
                        marker_color.multiply_alpha(0.85),
                        None,
                        &vello::kurbo::Line::new(
                            (f64::from(end_x), f64::from(y)),
                            (f64::from(end_x), f64::from(y + total_height)),
                        ),
                    );
                }
            }
            if marker_x < x - 2.0 || marker_x > x + width + 2.0 {
                continue;
            }
            scene.stroke(
                &vello::kurbo::Stroke::new(1.5),
                Affine::IDENTITY,
                marker_color,
                None,
                &vello::kurbo::Line::new(
                    (f64::from(marker_x), f64::from(y)),
                    (f64::from(marker_x), f64::from(y + total_height)),
                ),
            );
            let (label_width, label_height) = self.measure_text(&marker.label, label_font);
            if f64::from(label_width + 8.0) < min_major_px {
                let flag = RoundedRect::new(
                    f64::from(marker_x + 2.0),
                    f64::from(y + 2.0),
                    f64::from(marker_x + 6.0 + label_width),
                    f64::from(y + 4.0 + label_height),
                    2.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    marker_color.multiply_alpha(0.85),
                    None,
                    &flag,
                );
                self.draw_text(
                    scene,
                    &marker.label,
                    marker_x + 4.0,
                    y + 3.0,
                    label_width + 4.0,
                    label_height + 2.0,
                    label_font,
                    theme.background,
                    Wrap::None,
                );
            }
        }

        // Playhead: a full-height line with a triangular ruler head.
        let focused = self.focused_timeline.as_ref() == Some(&node.identity);
        if focused {
            let focus = RoundedRect::new(
                f64::from(x + 1.0),
                f64::from(y + 1.0),
                f64::from(x + width - 1.0),
                f64::from(y + total_height - 1.0),
                4.0,
            );
            scene.stroke(
                &vello::kurbo::Stroke::new(1.5),
                Affine::IDENTITY,
                theme.focus_ring,
                None,
                &focus,
            );
        }
        let head_min = x + indent_f;
        let head_max = (x + width).max(head_min);
        let raw_head_x = time_to_x(*playhead);
        let head_x = if raw_head_x.is_finite() {
            raw_head_x.clamp(head_min, head_max)
        } else {
            head_min
        };
        scene.stroke(
            &vello::kurbo::Stroke::new(1.5),
            Affine::IDENTITY,
            if *disabled {
                theme.disabled_text
            } else {
                theme.accent
            },
            None,
            &vello::kurbo::Line::new(
                (f64::from(head_x), f64::from(y)),
                (f64::from(head_x), f64::from(y + total_height)),
            ),
        );
        if !*disabled {
            let mut head = vello::kurbo::BezPath::new();
            head.move_to((f64::from(head_x - 5.0), f64::from(y)));
            head.line_to((f64::from(head_x + 5.0), f64::from(y)));
            head.line_to((f64::from(head_x), f64::from(y + 8.0_f32.min(ruler_h))));
            head.close_path();
            scene.fill(Fill::NonZero, Affine::IDENTITY, theme.accent, None, &head);
        }

        if !self.preserve_interaction_metadata {
            self.timeline_bounds.push(TimelineBounds {
                id: node.id,
                identity: node.identity.clone(),
                playhead: *playhead,
                duration: *duration,
                zoom: *declared_zoom,
                offset: *declared_offset,
                header_indent: indent_f,
                axis: *axis,
                markers: markers.clone(),
                loop_region: *loop_region,
                loop_gesture_band: *loop_gesture_band,
                selection: *selection,
                x,
                y,
                width,
                height: total_height,
                ruler_height: ruler_h,
                disabled: *disabled,
                clips: self.active_clips.clone(),
            });
            if !disabled {
                self.focus_order.push(FocusTarget {
                    id: node.id,
                    identity: node.identity.clone(),
                    is_text_field: false,
                    is_slider: false,
                    is_timeline: true,
                    is_split_pane: false,
                    is_drag_source: false,

                    is_pagination: false,
                });
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct BeatDomainTick {
    pub beat: f64,
    pub is_major: bool,
    pub measure_number: Option<i64>,
}

pub(crate) fn compute_beats_domain_ticks(
    offset: f64,
    visible_end: f64,
    duration: f64,
    zoom: f32,
    min_major_px: f64,
    default_num: u32,
    default_den: u32,
    changes: &[crate::view::TimeSignatureChange],
) -> Vec<BeatDomainTick> {
    let end_limit = visible_end.min(duration);
    let min_visible = offset.max(0.0);
    if end_limit < min_visible {
        return Vec::new();
    }
    let mut cur_num = default_num;
    let mut cur_den = default_den;
    let mut segments: Vec<(f64, u32, u32)> = Vec::new();
    for change in changes {
        if change.beat <= 1e-6 {
            cur_num = change.numerator;
            cur_den = change.denominator;
        } else if change.beat <= end_limit + 1e-6 {
            segments.push((change.beat, change.numerator, change.denominator));
        }
    }
    segments.push((end_limit, cur_num, cur_den));

    let mut ticks = Vec::new();
    let mut cur_beat = 0.0_f64;
    let mut measure_num = 1_i64;
    for (next_beat, next_num, next_den) in segments {
        let seg_end = next_beat.min(end_limit);
        if seg_end > cur_beat - 1e-6 {
            let beats_per_measure =
                (f64::from(cur_num) * (4.0 / f64::from(cur_den))).max(0.125);
            let (_major_step, minor_step) =
                timeline_beat_domain_steps(zoom, min_major_px, cur_num, cur_den);
            let mut m_start = cur_beat;
            while m_start < seg_end - 1e-6 || (m_start - seg_end).abs() <= 1e-6 && m_start == cur_beat {
                if m_start > end_limit + 1e-6 {
                    break;
                }
                if m_start >= min_visible - 1e-6 && m_start <= end_limit + 1e-6 {
                    ticks.push(BeatDomainTick {
                        beat: m_start,
                        is_major: true,
                        measure_number: Some(measure_num),
                    });
                }
                let mut sub = m_start + minor_step;
                let m_end = (m_start + beats_per_measure).min(seg_end);
                while sub < m_end - 1e-6 {
                    if sub >= min_visible - 1e-6 && sub <= end_limit + 1e-6 {
                        ticks.push(BeatDomainTick {
                            beat: sub,
                            is_major: false,
                            measure_number: None,
                        });
                    }
                    sub += minor_step;
                }
                if m_start + beats_per_measure <= seg_end + 1e-6 {
                    m_start += beats_per_measure;
                    measure_num += 1;
                } else {
                    measure_num += 1;
                    break;
                }
            }
            cur_beat = next_beat;
        }
        cur_num = next_num;
        cur_den = next_den;
    }
    ticks
}

#[cfg(test)]
mod time_signature_map_tests {
    use super::*;

    #[test]
    fn beats_domain_time_signature_changes_update_measure_numbers_and_minor_steps() {
        // 4/4 for beats 0..16 (4 bars: bars 1..=4), then 7/8 (3.5 beats/bar) @ beat 16 -> bar 5 @ 16.0, bar 6 @ 19.5
        let changes = [
            crate::view::TimeSignatureChange {
                beat: 0.0,
                numerator: 4,
                denominator: 4,
            },
            crate::view::TimeSignatureChange {
                beat: 16.0,
                numerator: 7,
                denominator: 8,
            },
        ];
        let ticks = compute_beats_domain_ticks(0.0, 24.0, 32.0, 80.0, 60.0, 4, 4, &changes);
        let majors: Vec<(f64, i64)> = ticks
            .iter()
            .filter_map(|t| t.measure_number.map(|m| (t.beat, m)))
            .collect();
        assert_eq!(
            majors,
            vec![
                (0.0, 1),
                (4.0, 2),
                (8.0, 3),
                (12.0, 4),
                (16.0, 5),
                (19.5, 6),
                (23.0, 7),
            ]
        );
        // Minor step in 7/8 segment (beat 16..19.5) should include eighth-note ticks (0.5 beat step).
        assert!(ticks.iter().any(|t| !t.is_major && (t.beat - 16.5).abs() < 1e-6));
    }
}

fn parse_marker_color(hex: Option<&str>, fallback: Color) -> Color {
    let Some(raw) = hex.and_then(|s| s.strip_prefix('#')) else {
        return fallback;
    };
    let bytes = raw.as_bytes();
    if bytes.len() == 6 {
        let Ok(r) = u8::from_str_radix(&raw[0..2], 16) else { return fallback; };
        let Ok(g) = u8::from_str_radix(&raw[2..4], 16) else { return fallback; };
        let Ok(b) = u8::from_str_radix(&raw[4..6], 16) else { return fallback; };
        Color::from_rgb8(r, g, b)
    } else if bytes.len() == 8 {
        let Ok(r) = u8::from_str_radix(&raw[0..2], 16) else { return fallback; };
        let Ok(g) = u8::from_str_radix(&raw[2..4], 16) else { return fallback; };
        let Ok(b) = u8::from_str_radix(&raw[4..6], 16) else { return fallback; };
        let Ok(a) = u8::from_str_radix(&raw[6..8], 16) else { return fallback; };
        Color::from_rgba8(r, g, b, a)
    } else {
        fallback
    }
}
