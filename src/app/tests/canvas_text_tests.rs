use super::canvas_text::{
    elide_canvas_text, elide_canvas_text_with_overflow, measure_canvas_text, rasterize_canvas_text,
};

#[test]
fn measure_matches_rasterize_for_the_same_family() {
    let text = "Clip name 01";
    let size = 22.0;
    let measured = measure_canvas_text(text, size, None);
    let (width, height, _) =
        rasterize_canvas_text(text, size, [255, 255, 255, 255], None).expect("rasterizes");
    assert_eq!(measured, (width, height));
    // Naming the default family explicitly must measure identically to
    // None, and the raster must agree with the measurement.
    let family = crate::widgets::DEFAULT_UI_FONT_FAMILY;
    assert_eq!(measure_canvas_text(text, size, Some(family)), measured);
    let (family_width, family_height, _) =
        rasterize_canvas_text(text, size, [255, 255, 255, 255], Some(family))
            .expect("rasterizes with the explicit family");
    assert_eq!((family_width, family_height), measured);
}

#[cfg(target_os = "macos")]
#[test]
fn measure_honors_a_different_family() {
    // Menlo ships with macOS; its digits are wider than the UI font's.
    let text = "0000000000";
    let default = measure_canvas_text(text, 24.0, None).0;
    let menlo = measure_canvas_text(text, 24.0, Some("Menlo")).0;
    assert_ne!(default, menlo, "the family parameter must reach shaping");
}

#[test]
fn ellipsis_keeps_the_longest_fitting_prefix() {
    let text = "A very long clip name that will not fit";
    let size = 20.0;
    let full = measure_canvas_text(text, size, None).0;
    let max = full / 2;
    let elided = elide_canvas_text(text, max as f32, size, None);
    assert!(elided.ends_with('…'), "elided text ends with the ellipsis");
    assert!(elided.chars().count() < text.chars().count());
    let width = measure_canvas_text(&elided, size, None).0;
    assert!(width <= max, "elided width {width} exceeds {max}");
    // One more character would overflow: the kept prefix is maximal.
    let kept = elided.chars().count() - 1;
    let longer: String = text.chars().take(kept + 1).collect();
    let trial = format!("{longer}…");
    assert!(
        measure_canvas_text(&trial, size, None).0 > max,
        "a longer prefix must not fit"
    );
}

#[test]
fn ellipsis_edge_cases() {
    assert_eq!(elide_canvas_text("", 100.0, 20.0, None), "");
    assert_eq!(elide_canvas_text("abc", 0.0, 20.0, None), "");
    assert_eq!(elide_canvas_text("abc", -5.0, 20.0, None), "");
    assert_eq!(elide_canvas_text("ab", 10_000.0, 20.0, None), "ab");
    // Even the ellipsis alone is too wide: keep it as the minimum marker.
    assert_eq!(elide_canvas_text("abcdef", 1.0, 20.0, None), "…");
}

#[test]
fn text_overflow_modes_trim_appropriately() {
    use crate::view::TextOverflow;
    let text = "abcdefghijklmnopqrstuvwxyz";
    let size = 16.0;
    let full = measure_canvas_text(text, size, None).0;
    let half = full / 2;

    let visible =
        elide_canvas_text_with_overflow(text, half as f32, size, None, TextOverflow::Visible);
    assert_eq!(visible, text);

    let clipped =
        elide_canvas_text_with_overflow(text, half as f32, size, None, TextOverflow::Clip);
    assert!(!clipped.contains('…'));
    assert!(measure_canvas_text(&clipped, size, None).0 <= half);

    let end_elided =
        elide_canvas_text_with_overflow(text, half as f32, size, None, TextOverflow::Ellipsis);
    assert!(end_elided.ends_with('…'));
    assert!(measure_canvas_text(&end_elided, size, None).0 <= half);

    let start_elided =
        elide_canvas_text_with_overflow(text, half as f32, size, None, TextOverflow::StartEllipsis);
    assert!(start_elided.starts_with('…'));
    assert!(measure_canvas_text(&start_elided, size, None).0 <= half);

    let center_elided = elide_canvas_text_with_overflow(
        text,
        half as f32,
        size,
        None,
        TextOverflow::CenterEllipsis,
    );
    assert!(center_elided.contains('…'));
    assert!(!center_elided.starts_with('…'));
    assert!(!center_elided.ends_with('…'));
    assert!(measure_canvas_text(&center_elided, size, None).0 <= half);
}

#[test]
fn elision_never_splits_a_grapheme_cluster() {
    use crate::view::TextOverflow;
    use unicode_segmentation::UnicodeSegmentation;

    let cluster = "👩‍💻";
    let text = format!("{cluster}{cluster}");
    let size = 20.0;
    let cluster_width = measure_canvas_text(cluster, size, None).0;
    assert!(cluster_width > 0, "the fixture cluster must shape");
    let clipped = elide_canvas_text_with_overflow(
        &text,
        cluster_width as f32,
        size,
        None,
        TextOverflow::Clip,
    );
    assert!(
        clipped.is_empty() || clipped == cluster,
        "clip split the grapheme cluster: {clipped:?}"
    );
    assert!(
        text.grapheme_indices(true)
            .any(|(index, _)| index == clipped.len())
            || clipped.is_empty(),
        "clip must end on a grapheme boundary"
    );
}
