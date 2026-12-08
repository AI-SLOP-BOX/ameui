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
/// exactly one engine and the duplicate is never selected. Also pins the
/// fallback direction and the "one covers all" rule.
#[test]
fn selection_pins_single_engine_and_inactive_duplicate() {
    let cases = [
        (TextEngine::Cosmic, TextFeatures::none()),
        (TextEngine::Parley, TextFeatures::none()),
        (TextEngine::Cosmic, TextFeatures::mixed()),
        (TextEngine::Parley, TextFeatures::mixed()),
        (
            TextEngine::Cosmic,
            TextFeatures::mixed().with(EngineFeature::ComplexScripts),
        ),
        (
            TextEngine::Parley,
            TextFeatures::mixed().with(EngineFeature::RichTextSpans),
        ),
        (
            TextEngine::Cosmic,
            TextFeatures::mixed()
                .with(EngineFeature::ComplexScripts)
                .with(EngineFeature::RichTextSpans),
        ),
    ];
    for (preferred, features) in cases {
        let selection = resolve(preferred, features);
        let chosen = selection.engine;
        let duplicate = chosen.duplicate();

        assert_eq!(selection.active_engines(), [chosen]);
        assert!(selection.is_selected(chosen));
        assert!(!selection.is_selected(duplicate), "duplicate was selected");
        assert_eq!(selection.duplicate(), duplicate);
        assert_ne!(duplicate, chosen);
        assert_eq!(select(preferred, features), chosen);
        assert!(selection.summary().contains(chosen.as_str()));
    }

    // Mixed CJK+Latin is covered by both, so the preference is honoured.
    assert_eq!(
        resolve(TextEngine::Cosmic, TextFeatures::mixed()).reason,
        SelectionReason::Preferred
    );
    assert_eq!(
        resolve(TextEngine::Parley, TextFeatures::mixed()).reason,
        SelectionReason::Preferred
    );
    assert_eq!(
        select(TextEngine::Cosmic, TextFeatures::mixed()),
        TextEngine::Cosmic
    );
    assert_eq!(
        select(TextEngine::Parley, TextFeatures::mixed()),
        TextEngine::Parley
    );

    // A feature only parley has forces a fallback away from cosmic.
    let complex = TextFeatures::none().with(EngineFeature::ComplexScripts);
    assert_eq!(select(TextEngine::Cosmic, complex), TextEngine::Parley);
    assert_eq!(
        resolve(TextEngine::Cosmic, complex).reason,
        SelectionReason::Fallback
    );
    assert_eq!(resolve(TextEngine::Cosmic, complex).unresolved, vec![]);

    // A feature only cosmic has forces a fallback away from parley.
    let spans = TextFeatures::none().with(EngineFeature::RichTextSpans);
    assert_eq!(select(TextEngine::Parley, spans), TextEngine::Cosmic);

    // Neither covers both, so exactly one engine is still selected (the
    // preference) and the gap is reported instead of selecting both.
    let impossible = TextFeatures::none()
        .with(EngineFeature::ComplexScripts)
        .with(EngineFeature::RichTextSpans);
    let forced = resolve(TextEngine::Parley, impossible);
    assert_eq!(forced.engine, TextEngine::Parley);
    assert_eq!(forced.reason, SelectionReason::Forced);
    assert_eq!(forced.unresolved, vec![EngineFeature::RichTextSpans]);
    assert_eq!(forced.active_engines(), [TextEngine::Parley]);
}

/// PIN (REQ-506 completion condition, layout): the single selected backend
/// produces deterministic runs and per-character positions for mixed
/// Japanese+Latin text, with the duplicate engine inactive.
#[test]
fn selected_engine_produces_mixed_cjk_latin_positions() {
    let selection = resolve(TextEngine::Parley, TextFeatures::mixed());
    assert_eq!(selection.engine, TextEngine::Parley);
    assert_eq!(selection.active_engines(), [TextEngine::Parley]);
    assert!(!selection.is_selected(selection.duplicate()));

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

    // Per-character x positions are cumulative advances:
    // a=0.00 b=0.55 日=1.10 本=2.10 ' '=3.10 c=3.42 d=3.97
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

    // Sums are consistent: run advances and glyph advances both total width.
    let run_sum: f32 = layout.runs.iter().map(|run| run.advance).sum();
    let glyph_sum: f32 = layout.positions.iter().map(|pos| pos.advance).sum();
    assert_close!(run_sum, layout.width);
    assert_close!(glyph_sum, layout.width);
}

/// The default `mixed_layout` uses the same single-backend selection and is
/// byte-for-byte repeatable, including on a different selected engine.
#[test]
fn mixed_layout_is_deterministic_and_records_the_selected_engine() {
    let default = mixed_layout("日本語 Latin 123");
    assert_eq!(default.engine, TextEngine::default());
    assert_eq!(default, mixed_layout("日本語 Latin 123"));

    let parley = mixed_layout_for(TextEngine::Parley, "日本語 Latin 123");
    let cosmic = mixed_layout_for(TextEngine::Cosmic, "日本語 Latin 123");
    assert_eq!(parley.engine, TextEngine::Parley);
    assert_eq!(cosmic.engine, TextEngine::Cosmic);
    // The metric model is shared; only the recorded backend differs.
    let mut by_engine = parley.clone();
    by_engine.engine = cosmic.engine;
    assert_eq!(by_engine, cosmic);
    assert_ne!(parley, cosmic);

    // Uppercase/digits/wide Latin advances are pinned too.
    // 'A' upper=0.72, 'm' wide=0.90, 'W' wide=0.90, '7' digit=0.60.
    let widths = mixed_layout_for(TextEngine::Cosmic, "AmW7");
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

    // `with` order does not change which features are required.
    let a = TextFeatures::none()
        .with(EngineFeature::RichTextSpans)
        .with(EngineFeature::Latin);
    let b = TextFeatures::none()
        .with(EngineFeature::Latin)
        .with(EngineFeature::RichTextSpans);
    assert_eq!(a.required(), b.required());
    assert_eq!(select(TextEngine::Parley, a), TextEngine::Cosmic);
}
