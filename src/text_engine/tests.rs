use super::*;

macro_rules! assert_close {
    ($actual:expr, $expected:expr) => {{
        let (actual, expected) = ($actual, $expected);
        assert!(
            (actual - expected).abs() < 1e-6,
            "expected {expected}, got {actual}"
        );
    }};
}

/// PIN (REQ-506 completion condition, selection): resolution always yields
/// the unified Parley engine with zero unresolved features.
#[test]
fn selection_pins_single_engine_parley() {
    let cases = [
        TextFeatures::none(),
        TextFeatures::mixed(),
        TextFeatures::mixed().with(EngineFeature::ComplexScripts),
        TextFeatures::mixed().with(EngineFeature::RichTextSpans),
        TextFeatures::mixed()
            .with(EngineFeature::ComplexScripts)
            .with(EngineFeature::RichTextSpans)
            .with(EngineFeature::Bidi),
    ];
    for features in cases {
        let selection = resolve(TextEngine::Parley, features);
        assert_eq!(selection.engine, TextEngine::Parley);
        assert_eq!(selection.reason, SelectionReason::Preferred);
        assert!(selection.unresolved.is_empty());
        assert_eq!(selection.active_engines(), [TextEngine::Parley]);
        assert!(selection.is_selected(TextEngine::Parley));
        assert_eq!(select(TextEngine::Parley, features), TextEngine::Parley);
        assert!(selection.summary().contains("parley"));
    }
}

/// PIN (REQ-506 completion condition, layout): the single selected backend
/// produces deterministic runs and per-character positions for mixed
/// Japanese+Latin text.
#[test]
fn selected_engine_produces_mixed_cjk_latin_positions() {
    let selection = resolve(TextEngine::Parley, TextFeatures::mixed());
    assert_eq!(selection.engine, TextEngine::Parley);
    assert_eq!(selection.active_engines(), [TextEngine::Parley]);

    let layout = mixed_layout_for(selection.engine, "ab日本 cd");

    assert_eq!(layout.engine, TextEngine::Parley);
    assert_eq!(layout.glyph_count(), 7);
    assert_eq!(
        layout.run_scripts(),
        vec![
            ScriptClass::Latin,
            ScriptClass::Cjk,
            ScriptClass::Whitespace,
            ScriptClass::Latin,
        ]
    );

    // Runs: "ab" | "日本" | " " | "cd".
    assert_eq!(layout.runs[0].text, "ab");
    assert_eq!((layout.runs[0].start, layout.runs[0].end), (0, 2));
    assert_eq!((layout.runs[0].byte_start, layout.runs[0].byte_end), (0, 2));
    assert_close!(layout.runs[0].advance, 1.10);

    assert_eq!(layout.runs[1].text, "日本");
    assert_eq!((layout.runs[1].start, layout.runs[1].end), (2, 4));
    assert_eq!((layout.runs[1].byte_start, layout.runs[1].byte_end), (2, 8));
    assert_close!(layout.runs[1].advance, 2.00);

    assert_eq!(layout.runs[2].text, " ");
    assert_eq!(layout.runs[2].script, ScriptClass::Whitespace);
    assert_close!(layout.runs[2].advance, 0.32);

    assert_eq!(layout.runs[3].text, "cd");
    assert_eq!((layout.runs[3].start, layout.runs[3].end), (5, 7));
    assert_close!(layout.runs[3].advance, 1.10);

    let expected: [(usize, u32, ScriptClass, f32, f32); 7] = [
        (0, 'a' as u32, ScriptClass::Latin, 0.00, 0.55),
        (1, 'b' as u32, ScriptClass::Latin, 0.55, 0.55),
        (2, '日' as u32, ScriptClass::Cjk, 1.10, 1.00),
        (3, '本' as u32, ScriptClass::Cjk, 2.10, 1.00),
        (4, ' ' as u32, ScriptClass::Whitespace, 3.10, 0.32),
        (5, 'c' as u32, ScriptClass::Latin, 3.42, 0.55),
        (6, 'd' as u32, ScriptClass::Latin, 3.97, 0.55),
    ];
    for (pos, (index, cp, script, x, advance)) in layout.positions.iter().zip(expected) {
        assert_eq!(pos.char_index, index);
        assert_eq!(pos.codepoint, cp);
        assert_eq!(pos.script, script);
        assert_eq!(pos.y, 0.0);
        assert_close!(pos.x, x);
        assert_close!(pos.advance, advance);
    }
    assert_close!(layout.width, 4.52);
    assert_close!(layout.line_height, 1.35);
    assert_close!(layout.trailing_x(6).unwrap(), 4.52);
    assert!(layout.trailing_x(7).is_none());

    let run_sum: f32 = layout.runs.iter().map(|run| run.advance).sum();
    let glyph_sum: f32 = layout.positions.iter().map(|pos| pos.advance).sum();
    assert_close!(run_sum, layout.width);
    assert_close!(glyph_sum, layout.width);
}

#[test]
fn mixed_layout_is_deterministic_and_records_the_selected_engine() {
    let default = mixed_layout("日本語 Latin 123");
    assert_eq!(default.engine, TextEngine::Parley);
    assert_eq!(default, mixed_layout("日本語 Latin 123"));

    let widths = mixed_layout_for(TextEngine::Parley, "AmW7");
    assert_close!(widths.positions[0].advance, 0.72);
    assert_close!(widths.positions[1].advance, 0.90);
    assert_close!(widths.positions[2].advance, 0.90);
    assert_close!(widths.positions[3].advance, 0.60);
    assert_close!(widths.width, 3.12);
}

#[test]
fn empty_text_and_feature_order_are_stable() {
    let empty = mixed_layout("");
    assert!(empty.runs.is_empty());
    assert!(empty.positions.is_empty());
    assert_eq!(empty.width, 0.0);
    assert_close!(empty.line_height, 1.35);

    let a = TextFeatures::none()
        .with(EngineFeature::RichTextSpans)
        .with(EngineFeature::Latin);
    let b = TextFeatures::none()
        .with(EngineFeature::Latin)
        .with(EngineFeature::RichTextSpans);
    assert_eq!(a.required(), b.required());
    assert_eq!(select(TextEngine::Parley, a), TextEngine::Parley);
}
