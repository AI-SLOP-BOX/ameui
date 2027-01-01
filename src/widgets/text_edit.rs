use super::*;

#[derive(Clone, Copy)]
pub(crate) enum TextSelectionUnit {
    Word,
    Line,
}

#[path = "text_edit/part01.rs"]
mod part01;
#[path = "text_edit/part02.rs"]
mod part02;
#[path = "text_edit/part03.rs"]
mod part03;
#[path = "text_edit/part04.rs"]
mod part04;
#[path = "text_edit/part05.rs"]
mod part05;
#[path = "text_edit/touch_selection.rs"]
pub mod touch_selection;

fn scroll_edge_speed(bounds: &ScrollBounds, x: f64, y: f64) -> Option<f32> {
    let (lx, ly) = crate::widgets::hit_test::paint_local_point(bounds.paint_transform, x, y);
    if bounds.max_offset <= 0.0
        || lx < f64::from(bounds.x)
        || ly < f64::from(bounds.y)
        || lx >= f64::from(bounds.x + bounds.width)
        || ly >= f64::from(bounds.y + bounds.height)
        || !bounds
            .clips
            .iter()
            .all(|clip| super::contains_clip(clip, x, y))
    {
        return None;
    }
    let (start, span, coordinate) = if bounds.horizontal {
        (bounds.x, bounds.width, lx as f32)
    } else {
        (bounds.y, bounds.height, ly as f32)
    };
    let band = (span * 0.12).clamp(18.0, 56.0).min(span * 0.5);
    if band <= 0.0 {
        return None;
    }
    let leading_distance = coordinate - start;
    let trailing_distance = start + span - coordinate;
    let (direction, distance) = if leading_distance < band {
        (-1.0, leading_distance)
    } else if trailing_distance < band {
        (1.0, trailing_distance)
    } else {
        return None;
    };
    let proximity = (1.0 - (distance / band).clamp(0.0, 1.0)).powi(2);
    let signed_speed = direction * 900.0 * proximity;
    let offset = bounds.motion.get().offset;
    if (signed_speed < 0.0 && offset <= 0.0) || (signed_speed > 0.0 && offset >= bounds.max_offset)
    {
        None
    } else {
        Some(signed_speed)
    }
}

fn word_selection_range(value: &str, cursor: usize) -> std::ops::Range<usize> {
    if value.is_empty() {
        return 0..0;
    }
    let cursor = clamp_boundary(value, cursor);
    let probe = if cursor == value.len() {
        value
            .grapheme_indices(true)
            .next_back()
            .map_or(0, |(start, _)| start)
    } else {
        cursor
    };
    let mut fallback = None;
    let mut word_ending_at_probe = None;
    for (start, segment) in value.split_word_bound_indices() {
        let end = start + segment.len();
        let is_word = segment.chars().any(char::is_alphanumeric);
        if probe >= start && probe < end {
            if is_word {
                return start..end;
            }
            fallback = Some(start..end);
            break;
        }
        if is_word && end == probe {
            word_ending_at_probe = Some(start..end);
        }
    }
    if let Some(range) = word_ending_at_probe {
        return range;
    }
    fallback.unwrap_or_else(|| {
        value
            .grapheme_indices(true)
            .find(|(start, grapheme)| probe >= *start && probe < *start + grapheme.len())
            .map_or(probe..probe, |(start, grapheme)| {
                start..start + grapheme.len()
            })
    })
}

fn line_selection_range(value: &str, cursor: usize) -> std::ops::Range<usize> {
    let cursor = clamp_boundary(value, cursor);
    let start = value[..cursor].rfind('\n').map_or(0, |index| index + 1);
    let end = value[cursor..]
        .find('\n')
        .map_or(value.len(), |index| cursor + index + 1);
    start..end
}

#[cfg(test)]
mod word_selection_tests {
    use super::*;

    #[test]
    fn word_selection_at_word_end_selects_the_preceding_word() {
        assert_eq!(word_selection_range("alpha beta", 5), 0..5);
        assert_eq!(word_selection_range("alpha beta", 4), 0..5);
        assert_eq!(word_selection_range("alpha beta", 6), 6..10);
    }

    #[test]
    fn word_selection_keeps_combining_clusters_whole() {
        let text = "e\u{301}clair";
        let end = "e\u{301}clair".len();
        assert_eq!(word_selection_range(text, "e\u{301}".len()), 0..end);
        assert_eq!(word_selection_range(text, end), 0..end);
    }

    /// PIN (#3174): triple-click selects the whole current line, including
    /// the trailing newline, and works on any cursor position within the line.
    #[test]
    fn line_selection_covers_the_whole_line() {
        let text = "first line\nsecond line\nthird";
        assert_eq!(line_selection_range(text, 0), 0..11);
        assert_eq!(line_selection_range(text, 5), 0..11);
        assert_eq!(line_selection_range(text, 13), 11..23);
        assert_eq!(line_selection_range(text, 26), 23..28);
    }
}
