//! REQ-506: one text-shaping engine, selected deterministically.
//!
//! This crate currently shapes/paints text with `cosmic-text` and measures it
//! with `parley`. Two shaping stacks mean two sets of run/advance/bidi rules,
//! which is exactly where mixed CJK+Latin text drifts. This module is the pure
//! *selection + layout profile* half of collapsing them into one backend:
//!
//! * [`TextEngine`] names the two candidates, and [`select`] resolves exactly
//!   one of them for a requested preference plus a set of required features.
//! * [`mixed_layout`] / [`mixed_layout_for`] turn a string into deterministic
//!   script runs and per-character positions for the selected engine.
//!
//! Everything here is `std`-only and pure: no font files, no GPU, no clock, no
//! global state. The same input always yields byte-identical outputs. The
//! capability table in [`TextEngine::supports`] models this crate's build
//! profile (`parley` is compiled with `complex-scripts`; the per-span paint
//! path with `font_feature`/letter-spacing/metrics overrides goes through
//! `cosmic-text`) — it is a *selection policy*, not a claim about the libraries
//! in general.
//!
//! Residuals (honest): this module does not remove the `cosmic-text` or
//! `parley` dependencies from `Cargo.toml`, and it does not rewire the live
//! renderer. Real glyph rasterisation still happens in `widgets/render`; the
//! advances below are a stable, engine-independent metric model that the
//! selection pin can be measured against. Font-feature resolution beyond the
//! capability names listed here (e.g. arbitrary OpenType tags) is out of
//! scope.

/// The two candidate shaping backends. Only one may ever be selected.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum TextEngine {
    /// `cosmic-text` — the per-span paint/rich-text shaping path.
    #[default]
    Cosmic,
    /// `parley` — the intrinsic measurement / complex-script path.
    Parley,
}

impl TextEngine {
    /// Stable lowercase name (for diagnostics and pins).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Cosmic => "cosmic",
            Self::Parley => "parley",
        }
    }

    /// The *other* backend — the one that must not be selected alongside this
    /// one. Used by the pins to assert the duplicate stays inactive.
    pub const fn duplicate(self) -> Self {
        match self {
            Self::Cosmic => Self::Parley,
            Self::Parley => Self::Cosmic,
        }
    }

    /// Whether this engine covers `feature` in this crate's build profile.
    /// See the module docs for the rationale behind the one-sided entries.
    pub const fn supports(self, feature: EngineFeature) -> bool {
        match (self, feature) {
            // Both shape plain Latin, CJK and bidirectional text.
            (_, EngineFeature::Latin | EngineFeature::Cjk | EngineFeature::Bidi) => true,
            // `parley` is built with the `complex-scripts` cargo feature.
            (Self::Parley, EngineFeature::ComplexScripts) => true,
            (Self::Cosmic, EngineFeature::ComplexScripts) => false,
            // The per-span paint path (font_feature / letter-spacing /
            // per-span metrics overrides) is wired to `cosmic-text`.
            (Self::Cosmic, EngineFeature::RichTextSpans) => true,
            (Self::Parley, EngineFeature::RichTextSpans) => false,
        }
    }
}

impl std::fmt::Display for TextEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A capability that a shaping selection may be required to cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum EngineFeature {
    /// Basic Latin letters/digits/punctuation.
    Latin,
    /// CJK ideographs and kana (the Japanese+Latin mixed case).
    Cjk,
    /// Complex-script shaping (parley's `complex-scripts` feature).
    ComplexScripts,
    /// Per-span paint overrides (`font_feature`, letter spacing, metrics).
    RichTextSpans,
    /// Bidirectional text runs.
    Bidi,
}

impl EngineFeature {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Latin => "latin",
            Self::Cjk => "cjk",
            Self::ComplexScripts => "complex-scripts",
            Self::RichTextSpans => "rich-text-spans",
            Self::Bidi => "bidi",
        }
    }
}

/// The set of capabilities the caller needs for a given text selection.
///
/// `None` means "no hard requirement", which keeps the preferred engine.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct TextFeatures {
    pub latin: bool,
    pub cjk: bool,
    pub complex_scripts: bool,
    pub rich_text_spans: bool,
    pub bidi: bool,
}

impl TextFeatures {
    /// The mixed Japanese+Latin case that REQ-506 pins.
    pub const fn mixed() -> Self {
        Self {
            latin: true,
            cjk: true,
            complex_scripts: false,
            rich_text_spans: false,
            bidi: false,
        }
    }

    /// No requirements at all — the preferred engine always wins.
    pub const fn none() -> Self {
        Self {
            latin: false,
            cjk: false,
            complex_scripts: false,
            rich_text_spans: false,
            bidi: false,
        }
    }

    /// Require one extra capability (builder style, `Copy` so it is cheap).
    pub const fn with(mut self, feature: EngineFeature) -> Self {
        match feature {
            EngineFeature::Latin => self.latin = true,
            EngineFeature::Cjk => self.cjk = true,
            EngineFeature::ComplexScripts => self.complex_scripts = true,
            EngineFeature::RichTextSpans => self.rich_text_spans = true,
            EngineFeature::Bidi => self.bidi = true,
        }
        self
    }

    /// Required capabilities in a fixed, deterministic order.
    pub fn required(self) -> Vec<EngineFeature> {
        let mut out = Vec::with_capacity(5);
        if self.latin {
            out.push(EngineFeature::Latin);
        }
        if self.cjk {
            out.push(EngineFeature::Cjk);
        }
        if self.complex_scripts {
            out.push(EngineFeature::ComplexScripts);
        }
        if self.rich_text_spans {
            out.push(EngineFeature::RichTextSpans);
        }
        if self.bidi {
            out.push(EngineFeature::Bidi);
        }
        out
    }
}

/// Why a particular engine was chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SelectionReason {
    /// The preferred engine already covered every required feature.
    Preferred,
    /// The preferred engine lacked a feature; the other covers all of them.
    Fallback,
    /// No single engine covers every feature, so the preference is kept.
    Forced,
}

/// Outcome of resolving a preference + feature set into one backend.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Selection {
    /// The one selected engine.
    pub engine: TextEngine,
    /// What the caller asked for (kept for diagnostics).
    pub preferred: TextEngine,
    pub reason: SelectionReason,
    /// Required features the selected engine still does not cover.
    pub unresolved: Vec<EngineFeature>,
}

impl Selection {
    /// Exactly one active engine. The array length is part of the pin: a
    /// duplicate-selection regression cannot be represented by this type.
    pub const fn active_engines(&self) -> [TextEngine; 1] {
        [self.engine]
    }

    /// Is `engine` the selected backend? Its [`TextEngine::duplicate`] must
    /// always answer `false` here.
    pub fn is_selected(&self, engine: TextEngine) -> bool {
        self.engine == engine
    }

    /// The engine that is *not* selected.
    pub const fn duplicate(&self) -> TextEngine {
        self.engine.duplicate()
    }

    /// Human-readable one-line summary for logs.
    pub fn summary(&self) -> String {
        format!(
            "text-engine={} (preferred={}, reason={:?}, unresolved={})",
            self.engine,
            self.preferred,
            self.reason,
            self.unresolved.len()
        )
    }
}

/// Resolve `preferred` + `features` into a single backend.
///
/// The preferred engine is kept when it covers every required feature; if it
/// cannot, the other engine is chosen only when it covers *all* of them. If
/// neither covers everything the preference is still returned (with the gaps
/// recorded in [`Selection::unresolved`]) so that exactly one engine is always
/// selected — the whole point of the request.
pub fn resolve(preferred: TextEngine, features: TextFeatures) -> Selection {
    let required = features.required();
    let preferred_gaps: Vec<EngineFeature> = required
        .iter()
        .copied()
        .filter(|feature| !preferred.supports(*feature))
        .collect();
    let other = preferred.duplicate();
    let other_covers = required.iter().all(|feature| other.supports(*feature));

    let (engine, reason) = if preferred_gaps.is_empty() {
        (preferred, SelectionReason::Preferred)
    } else if other_covers {
        (other, SelectionReason::Fallback)
    } else {
        (preferred, SelectionReason::Forced)
    };
    let unresolved = required
        .into_iter()
        .filter(|feature| !engine.supports(*feature))
        .collect();
    Selection {
        engine,
        preferred,
        reason,
        unresolved,
    }
}

/// Select the single backend for `features` (thin wrapper over [`resolve`]).
pub fn select(preferred: TextEngine, features: TextFeatures) -> TextEngine {
    resolve(preferred, features).engine
}

// ---- deterministic mixed-script layout -----------------------------------

/// Script class of one character, used to group runs and pick an advance.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ScriptClass {
    Latin,
    Cjk,
    Whitespace,
    Other,
}

impl ScriptClass {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Latin => "latin",
            Self::Cjk => "cjk",
            Self::Whitespace => "whitespace",
            Self::Other => "other",
        }
    }
}

/// Exact advance of a class/character in milli-em (1/1000 of an em). Stored as
/// integers so cumulative `x` positions are exact before the final f32 cast.
const LATIN_ADVANCE: u32 = 550;
const NARROW_LATIN_ADVANCE: u32 = 350;
const WIDE_LATIN_ADVANCE: u32 = 900;
const UPPER_LATIN_ADVANCE: u32 = 720;
const DIGIT_ADVANCE: u32 = 600;
const SPACE_ADVANCE: u32 = 320;
const CJK_ADVANCE: u32 = 1000;
const OTHER_ADVANCE: u32 = 1000;
const LINE_HEIGHT_EM: f32 = 1.35;

fn milli_to_em(milli: u32) -> f32 {
    milli as f32 / 1000.0
}

/// Classify a character by Unicode code point. Deliberately dependency-free
/// (no `unicode-script`) so this policy slice stays self-contained; the ranges
/// cover the Japanese+Latin cases the pins exercise.
fn script_class(ch: char) -> ScriptClass {
    if ch.is_whitespace() {
        return ScriptClass::Whitespace;
    }
    let cp = ch as u32;
    let cjk = (0x3000..=0x30ff).contains(&cp) // kana + CJK punctuation (、。「」)
        || (0x3400..=0x4dbf).contains(&cp) // CJK extension A
        || (0x4e00..=0x9fff).contains(&cp) // unified ideographs
        || (0xf900..=0xfaff).contains(&cp) // compatibility ideographs
        || (0x20000..=0x2fa1f).contains(&cp) // extensions B..F
        || (0xac00..=0xd7af).contains(&cp) // Hangul syllables
        || (0x1100..=0x11ff).contains(&cp) // Hangul jamo
        || (0xff01..=0xff60).contains(&cp); // fullwidth forms
    if cjk {
        return ScriptClass::Cjk;
    }
    let latin = ch.is_ascii()
        || (0x00c0..=0x024f).contains(&cp) // Latin-1 letters + Latin Extended
        || (0x1e00..=0x1eff).contains(&cp); // Latin Extended Additional
    if latin {
        return ScriptClass::Latin;
    }
    ScriptClass::Other
}

fn advance_milli(script: ScriptClass, ch: char) -> u32 {
    match script {
        ScriptClass::Whitespace => SPACE_ADVANCE,
        ScriptClass::Cjk => CJK_ADVANCE,
        ScriptClass::Other => OTHER_ADVANCE,
        ScriptClass::Latin => {
            if matches!(
                ch,
                'i' | 'j' | 'l' | 't' | 'f' | '.' | ',' | ':' | ';' | '\'' | '!' | '|'
            ) {
                NARROW_LATIN_ADVANCE
            } else if matches!(ch, 'm' | 'w' | 'M' | 'W') {
                WIDE_LATIN_ADVANCE
            } else if ch.is_ascii_uppercase() {
                UPPER_LATIN_ADVANCE
            } else if ch.is_ascii_digit() {
                DIGIT_ADVANCE
            } else {
                LATIN_ADVANCE
            }
        }
    }
}

/// A maximal run of one [`ScriptClass`].
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutRun {
    pub script: ScriptClass,
    /// The exact substring of the run.
    pub text: String,
    /// Character index of the first character (inclusive).
    pub start: usize,
    /// Character index just past the last character (exclusive).
    pub end: usize,
    /// UTF-8 byte range in the original string (`byte_start..byte_end`).
    pub byte_start: usize,
    pub byte_end: usize,
    /// Sum of this run's per-character advances, in em.
    pub advance: f32,
}

/// Position of one character. `x` is the pen position before drawing it; `y`
/// is `0.0` for this single-line profile.
#[derive(Debug, Clone, PartialEq)]
pub struct GlyphPosition {
    pub char_index: usize,
    pub byte_start: usize,
    pub codepoint: u32,
    pub script: ScriptClass,
    pub x: f32,
    pub y: f32,
    pub advance: f32,
}

/// Deterministic layout of one line for a single selected backend.
#[derive(Debug, Clone, PartialEq)]
pub struct MixedLayout {
    pub engine: TextEngine,
    pub runs: Vec<LayoutRun>,
    pub positions: Vec<GlyphPosition>,
    /// Total advance, in em.
    pub width: f32,
    /// Line height, in em (`1.35`, matching the renderer's metric).
    pub line_height: f32,
}

impl MixedLayout {
    pub fn glyph_count(&self) -> usize {
        self.positions.len()
    }

    pub fn run_scripts(&self) -> Vec<ScriptClass> {
        self.runs.iter().map(|run| run.script).collect()
    }

    /// Pen position immediately after character `char_index`.
    pub fn trailing_x(&self, char_index: usize) -> Option<f32> {
        self.positions
            .get(char_index)
            .map(|pos| pos.x + pos.advance)
    }
}

/// Lay out `text` for a specific, already-selected engine.
///
/// The metric model is shared (engine-independent); `engine` is recorded so a
/// caller can prove which backend produced the layout. Pure and deterministic.
pub fn mixed_layout_for(engine: TextEngine, text: &str) -> MixedLayout {
    let mut runs: Vec<LayoutRun> = Vec::new();
    let mut positions: Vec<GlyphPosition> = Vec::with_capacity(text.chars().count());
    let mut x_milli: u32 = 0;
    let mut run_advance_milli: u32 = 0;

    for (char_index, (byte_start, ch)) in text.char_indices().enumerate() {
        let byte_end = byte_start + ch.len_utf8();
        let script = script_class(ch);
        let advance = advance_milli(script, ch);

        if runs.last().is_some_and(|run| run.script == script) {
            let run = runs.last_mut().expect("run exists");
            run.text.push(ch);
            run.end = char_index + 1;
            run.byte_end = byte_end;
            run_advance_milli = run_advance_milli.saturating_add(advance);
            run.advance = milli_to_em(run_advance_milli);
        } else {
            run_advance_milli = advance;
            runs.push(LayoutRun {
                script,
                text: ch.to_string(),
                start: char_index,
                end: char_index + 1,
                byte_start,
                byte_end,
                advance: milli_to_em(advance),
            });
        }

        positions.push(GlyphPosition {
            char_index,
            byte_start,
            codepoint: ch as u32,
            script,
            x: milli_to_em(x_milli),
            y: 0.0,
            advance: milli_to_em(advance),
        });
        x_milli = x_milli.saturating_add(advance);
    }

    MixedLayout {
        engine,
        runs,
        positions,
        width: milli_to_em(x_milli),
        line_height: LINE_HEIGHT_EM,
    }
}

/// Lay out `text` using the default single-backend selection.
pub fn mixed_layout(text: &str) -> MixedLayout {
    mixed_layout_for(select(TextEngine::default(), TextFeatures::mixed()), text)
}

#[cfg(test)]
mod tests;
