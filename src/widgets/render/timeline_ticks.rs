use super::*;

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct BeatDomainTick {
    pub beat: f64,
    pub is_major: bool,
    pub measure_number: Option<i64>,
}

pub(crate) fn compute_beats_domain_ticks(
    range: [f64; 3],
    zoom: f32,
    min_major_px: f64,
    default_sig: [u32; 2],
    changes: &[crate::view::TimeSignatureChange],
) -> Vec<BeatDomainTick> {
    let [offset, visible_end, duration] = range;
    let [default_num, default_den] = default_sig;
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
            let den = if cur_den == 0 {
                4.0
            } else {
                f64::from(cur_den)
            };
            let beats_per_measure = (f64::from(cur_num) * (4.0 / den)).max(0.125);
            let (_major_step, minor_step) =
                timeline_beat_domain_steps(zoom, min_major_px, cur_num, cur_den);
            let mut m_start = cur_beat;
            while m_start < seg_end - 1e-6
                || (m_start - seg_end).abs() <= 1e-6 && m_start == cur_beat
            {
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
                while minor_step.is_finite() && minor_step > 0.0 && sub < m_end - 1e-6 {
                    if sub >= min_visible - 1e-6 && sub <= end_limit + 1e-6 {
                        ticks.push(BeatDomainTick {
                            beat: sub,
                            is_major: false,
                            measure_number: None,
                        });
                    }
                    let next_sub = sub + minor_step;
                    if !next_sub.is_finite() || next_sub <= sub {
                        break;
                    }
                    sub = next_sub;
                }
                if m_start + beats_per_measure <= seg_end + 1e-6 {
                    let next_m = m_start + beats_per_measure;
                    if !next_m.is_finite() || next_m <= m_start {
                        break;
                    }
                    m_start = next_m;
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

pub(super) fn parse_marker_color(hex: Option<&str>, fallback: Color) -> Color {
    let Some(raw) = hex.and_then(|s| s.strip_prefix('#')) else {
        return fallback;
    };
    if !raw.is_ascii() {
        return fallback;
    }
    let bytes = raw.as_bytes();
    if bytes.len() == 6 {
        let Ok(r) = u8::from_str_radix(&raw[0..2], 16) else {
            return fallback;
        };
        let Ok(g) = u8::from_str_radix(&raw[2..4], 16) else {
            return fallback;
        };
        let Ok(b) = u8::from_str_radix(&raw[4..6], 16) else {
            return fallback;
        };
        Color::from_rgb8(r, g, b)
    } else if bytes.len() == 8 {
        let Ok(r) = u8::from_str_radix(&raw[0..2], 16) else {
            return fallback;
        };
        let Ok(g) = u8::from_str_radix(&raw[2..4], 16) else {
            return fallback;
        };
        let Ok(b) = u8::from_str_radix(&raw[4..6], 16) else {
            return fallback;
        };
        let Ok(a) = u8::from_str_radix(&raw[6..8], 16) else {
            return fallback;
        };
        Color::from_rgba8(r, g, b, a)
    } else {
        fallback
    }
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
        let ticks = compute_beats_domain_ticks([0.0, 24.0, 32.0], 80.0, 60.0, [4, 4], &changes);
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
        assert!(
            ticks
                .iter()
                .any(|t| !t.is_major && (t.beat - 16.5).abs() < 1e-6)
        );
    }
}
