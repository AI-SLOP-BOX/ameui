//! Direction-adaptive layout primitives (REQ-549).
//!
//! An RTL locale must mirror the *container and the interaction*, not the text
//! glyphs: inline start/end edges swap physical sides, arrow-key navigation
//! flips its horizontal sign (the same sign drives scroll stepping), while
//! glyphs whose meaning is semantic rather than spatial — play, back/previous,
//! digits, prose — keep their orientation. BiDi text shaping is a separate
//! concern; this module only models the logical-to-physical decisions a
//! container, an alignment rule or an input handler has to make.
//!
//! This is the pure, deterministic slice: no widget, event-dispatch, scroll
//! container or paint wiring lives here. Callers translate their concrete key
//! identifiers (e.g. the `"Named(ArrowLeft)"` strings used by
//! `core::window::event_keys`) and icon names into the small enums below, then
//! use the three resolvers to obtain direction-correct values. Every resolver
//! is total and allocation-free, which keeps the behaviour cheap to pin with
//! table-driven tests.
//!
//! Wiring status: view/layout alignment, key dispatch, scroll containers and
//! icon rendering are still pending. Only this pure API and its pins exist
//! today.

/// Reading direction of a container, run or interaction scope.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TextDirection {
    /// Left-to-right (the default, e.g. English, Japanese).
    #[default]
    Ltr,
    /// Right-to-left (e.g. Arabic, Hebrew).
    Rtl,
}

impl TextDirection {
    /// `true` only for [`TextDirection::Rtl`].
    pub const fn is_rtl(self) -> bool {
        matches!(self, Self::Rtl)
    }

    /// Builds a direction from a boolean "is RTL?" flag (useful at host boundaries).
    pub const fn from_rtl(is_rtl: bool) -> Self {
        if is_rtl { Self::Rtl } else { Self::Ltr }
    }

    /// Infers reading direction from a BCP-47 / POSIX locale tag (e.g. `"ar-EG"`, `"he_IL.UTF-8"`) (#1389).
    #[must_use]
    pub fn from_locale_tag(tag: &str) -> Self {
        let parts: Vec<String> = tag
            .split(['-', '_', '.', '@'])
            .map(|p| p.trim().to_ascii_lowercase())
            .collect();
        if let Some(script) = parts
            .iter()
            .skip(1)
            .take_while(|p| p.len() != 1)
            .find(|p| p.len() == 4 && p.bytes().all(|b| b.is_ascii_alphabetic()))
        {
            match script.as_str() {
                "arab" | "hebr" | "syrc" | "thaa" | "nkoo" | "adlm" | "rohg" => return Self::Rtl,
                "latn" | "cyrl" | "grek" | "hans" | "hant" | "jpan" | "kore" | "deva" | "beng"
                | "guru" => return Self::Ltr,
                _ => {}
            }
        }
        match parts.first().map(String::as_str).unwrap_or_default() {
            "ar" | "he" | "iw" | "fa" | "ur" | "ps" | "sd" | "ug" | "yi" | "dv" | "ckb" => Self::Rtl,
            _ => Self::Ltr,
        }
    }
}

/// Configured layout direction mode supporting automatic locale resolution (#1389).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum DirectionMode {
    /// Resolve direction automatically from the active locale tag.
    #[default]
    Auto,
    /// Force left-to-right layout regardless of locale.
    Ltr,
    /// Force right-to-left layout regardless of locale.
    Rtl,
}

impl DirectionMode {
    /// Resolves the effective [`TextDirection`], using `locale_tag` only in [`Self::Auto`].
    #[must_use]
    pub fn resolve(self, locale_tag: Option<&str>) -> TextDirection {
        match self {
            Self::Auto => locale_tag.map_or(TextDirection::Ltr, TextDirection::from_locale_tag),
            Self::Ltr => TextDirection::Ltr,
            Self::Rtl => TextDirection::Rtl,
        }
    }
}

/// Maps logical inline `(start, end)` padding to physical `(left, right)` padding for `dir` (#1389).
#[must_use]
pub const fn resolve_horizontal_padding(start: f32, end: f32, dir: TextDirection) -> (f32, f32) {
    if dir.is_rtl() {
        (end, start)
    } else {
        (start, end)
    }
}

/// A direction-relative ("logical") layout edge.
///
/// [`Self::Start`] and [`Self::End`] are the *inline* edges: they follow the
/// reading direction and therefore swap physical sides in RTL. [`Self::Top`]
/// and [`Self::Bottom`] are the *block* edges: they are unaffected by text
/// direction and exist here so a caller can resolve all four edges through one
/// total function.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogicalEdge {
    /// Inline start: the edge where reading begins (left in LTR, right in RTL).
    Start,
    /// Inline end: the edge where reading ends (right in LTR, left in RTL).
    End,
    /// Block start: the top edge, independent of direction.
    Top,
    /// Block end: the bottom edge, independent of direction.
    Bottom,
}

/// A screen-absolute ("physical") layout edge.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PhysicalEdge {
    Left,
    Right,
    Top,
    Bottom,
}

/// Resolves a logical edge to the physical edge it lands on in `dir`.
///
/// Inline edges flip under RTL (`Start -> Right`, `End -> Left`); block edges
/// stay `Top`/`Bottom` in both directions. This is the single mapping a
/// start/end-aligned layout or a trailing-edge inset should go through.
pub fn resolve_edge(logical: LogicalEdge, dir: TextDirection) -> PhysicalEdge {
    use LogicalEdge as L;
    use PhysicalEdge as P;
    match (logical, dir) {
        (L::Start, TextDirection::Ltr) => P::Left,
        (L::Start, TextDirection::Rtl) => P::Right,
        (L::End, TextDirection::Ltr) => P::Right,
        (L::End, TextDirection::Rtl) => P::Left,
        (L::Top, _) => P::Top,
        (L::Bottom, _) => P::Bottom,
    }
}

/// A directional navigation key.
///
/// Each variant corresponds to one of the arrow key identifiers used by the
/// host event layer (`"Named(ArrowLeft)"`, `"Named(ArrowRight)"`, etc.).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArrowKey {
    Left,
    Right,
    Up,
    Down,
}

/// Returns the `(dx, dy)` step for `key` in `dir`, using screen coordinates
/// where `+x` is right and `+y` is down (matching `move_focus_direction`).
///
/// Horizontal arrows flip sign in RTL: `Right` advances by `-1` and `Left` by
/// `+1`, so "next in reading order" always follows the reading direction.
/// Vertical arrows are direction-neutral. The same `(dx, dy)` is suitable for
/// arrow-key-driven scroll stepping, so scroll inherits the flip without a
/// second policy.
pub fn key_delta(key: ArrowKey, dir: TextDirection) -> (i32, i32) {
    use ArrowKey as K;
    let horizontal = match key {
        K::Left => -1,
        K::Right => 1,
        K::Up | K::Down => 0,
    };
    let vertical = match key {
        K::Up => -1,
        K::Down => 1,
        K::Left | K::Right => 0,
    };
    if dir.is_rtl() {
        (-horizontal, vertical)
    } else {
        (horizontal, vertical)
    }
}

/// The kind of glyph an icon slot wants to display.
///
/// The variant is the host's *individual designation*: directional variants
/// are mirrored in RTL, neutral variants are declared as such and are never
/// mirrored. Grouping them in one enum keeps that designation next to the
/// glyph name rather than hidden in a global "flip everything" transform.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IconKind {
    /// Right-pointing disclosure/breadcrumb chevron. Mirrors in RTL.
    ChevronRight,
    /// Left-pointing disclosure/breadcrumb chevron. Mirrors in RTL.
    ChevronLeft,
    /// Play triangle: "start playback" is semantic, not spatial. Never mirrored.
    Play,
    /// Back/previous navigation: semantic ("go back"), not a spatial arrow.
    /// Never mirrored, even though its glyph may point left.
    Back,
    /// Digits / numeric run. Never mirrored (numbers read left-to-right).
    Numeric,
    /// Prose / text label. Never mirrored (shaping handles the script).
    Text,
}

impl IconKind {
    /// Every kind, for exhaustive table-driven checks.
    pub const ALL: [Self; 6] = [
        Self::ChevronRight,
        Self::ChevronLeft,
        Self::Play,
        Self::Back,
        Self::Numeric,
        Self::Text,
    ];

    /// `true` for glyphs whose meaning is not a spatial direction.
    pub const fn is_direction_neutral(self) -> bool {
        matches!(self, Self::Play | Self::Back | Self::Numeric | Self::Text)
    }
}

/// Returns the icon orientation appropriate for `dir`.
///
/// Directional chevrons swap left/right in RTL; direction-neutral icons are
/// returned unchanged in *both* directions. In LTR every kind is returned
/// unchanged. Mirroring is an involution, so applying it twice yields the
/// original kind.
pub fn mirror_icon(kind: IconKind, dir: TextDirection) -> IconKind {
    if !dir.is_rtl() {
        return kind;
    }
    match kind {
        IconKind::ChevronRight => IconKind::ChevronLeft,
        IconKind::ChevronLeft => IconKind::ChevronRight,
        // Neutral glyphs (play/back/numbers/text) keep their orientation.
        other => other,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rtl_maps_logical_start_to_right_and_end_to_left() {
        // The core REQ-549 pin: inline edges swap physical sides under RTL.
        assert_eq!(
            resolve_edge(LogicalEdge::Start, TextDirection::Rtl),
            PhysicalEdge::Right
        );
        assert_eq!(
            resolve_edge(LogicalEdge::End, TextDirection::Rtl),
            PhysicalEdge::Left
        );
    }

    #[test]
    fn ltr_keeps_the_natural_start_left_end_right_mapping() {
        // Guards against an implementation that merely flips unconditionally.
        assert_eq!(
            resolve_edge(LogicalEdge::Start, TextDirection::Ltr),
            PhysicalEdge::Left
        );
        assert_eq!(
            resolve_edge(LogicalEdge::End, TextDirection::Ltr),
            PhysicalEdge::Right
        );
    }

    #[test]
    fn block_edges_stay_top_and_bottom_in_both_directions() {
        for dir in [TextDirection::Ltr, TextDirection::Rtl] {
            assert_eq!(resolve_edge(LogicalEdge::Top, dir), PhysicalEdge::Top);
            assert_eq!(resolve_edge(LogicalEdge::Bottom, dir), PhysicalEdge::Bottom);
        }
    }

    #[test]
    fn rtl_flips_horizontal_arrow_key_deltas() {
        assert_eq!(key_delta(ArrowKey::Right, TextDirection::Ltr), (1, 0));
        assert_eq!(key_delta(ArrowKey::Left, TextDirection::Ltr), (-1, 0));
        assert_eq!(key_delta(ArrowKey::Right, TextDirection::Rtl), (-1, 0));
        assert_eq!(key_delta(ArrowKey::Left, TextDirection::Rtl), (1, 0));
    }

    #[test]
    fn vertical_arrow_key_deltas_are_direction_neutral() {
        // A blanket "negate every delta in RTL" would fail these.
        for dir in [TextDirection::Ltr, TextDirection::Rtl] {
            assert_eq!(key_delta(ArrowKey::Up, dir), (0, -1));
            assert_eq!(key_delta(ArrowKey::Down, dir), (0, 1));
        }
    }

    #[test]
    fn direction_neutral_icons_keep_their_orientation_in_rtl() {
        // Discriminating pin: a blanket horizontal flip would break these.
        for kind in [
            IconKind::Play,
            IconKind::Back,
            IconKind::Numeric,
            IconKind::Text,
        ] {
            assert!(kind.is_direction_neutral(), "{kind:?} should be neutral");
            assert_eq!(mirror_icon(kind, TextDirection::Ltr), kind);
            assert_eq!(
                mirror_icon(kind, TextDirection::Rtl),
                kind,
                "RTL must not alter neutral {kind:?}"
            );
        }
    }

    #[test]
    fn directional_icons_mirror_only_in_rtl_and_are_involutive() {
        for dir in [TextDirection::Ltr, TextDirection::Rtl] {
            for kind in IconKind::ALL {
                let result = mirror_icon(kind, dir);
                if kind.is_direction_neutral() || !dir.is_rtl() {
                    assert_eq!(result, kind, "{kind:?} must be unchanged in {dir:?}");
                } else {
                    assert_ne!(result, kind, "{kind:?} must mirror in {dir:?}");
                    assert_eq!(
                        mirror_icon(result, dir),
                        kind,
                        "mirroring must be an involution"
                    );
                }
            }
        }
    }

    #[test]
    fn text_direction_flag_round_trips() {
        assert!(!TextDirection::from_rtl(false).is_rtl());
        assert!(TextDirection::from_rtl(true).is_rtl());
        assert_eq!(TextDirection::default(), TextDirection::Ltr);
    }

    #[test]
    fn direction_mode_and_locale_inference_resolve_rtl_and_padding() {
        for tag in ["ar", "ar-EG", "HE_IL.UTF-8", "fa", "ur-PK"] {
            assert_eq!(
                TextDirection::from_locale_tag(tag),
                TextDirection::Rtl,
                "{tag}"
            );
        }
        for tag in ["en", "en-US", "ja_JP.UTF-8", "fr", ""] {
            assert_eq!(
                TextDirection::from_locale_tag(tag),
                TextDirection::Ltr,
                "{tag}"
            );
        }
        assert_eq!(
            DirectionMode::Auto.resolve(Some("ar-SA")),
            TextDirection::Rtl
        );
        assert_eq!(DirectionMode::Auto.resolve(Some("ja")), TextDirection::Ltr);
        assert_eq!(DirectionMode::Auto.resolve(None), TextDirection::Ltr);
        assert_eq!(DirectionMode::Ltr.resolve(Some("ar")), TextDirection::Ltr);
        assert_eq!(DirectionMode::Rtl.resolve(Some("en")), TextDirection::Rtl);
        assert_eq!(
            resolve_horizontal_padding(12.0, 24.0, TextDirection::Ltr),
            (12.0, 24.0)
        );
        assert_eq!(
            resolve_horizontal_padding(12.0, 24.0, TextDirection::Rtl),
            (24.0, 12.0)
        );
    }
}

#[cfg(test)]
mod bcp47_script_tests {
    use super::*;

    #[test]
    fn kurdish_sorani_and_rohingya_locale_tags_are_rtl() {
        assert_eq!(
            TextDirection::from_locale_tag("ckb-IQ"),
            TextDirection::Rtl
        );
        assert_eq!(
            TextDirection::from_locale_tag("rhg-Rohg"),
            TextDirection::Rtl
        );
    }

    #[test]
    fn explicit_bcp47_script_subtags_override_language_default() {
        assert_eq!(
            TextDirection::from_locale_tag("az-Arab"),
            TextDirection::Rtl
        );
        assert_eq!(
            TextDirection::from_locale_tag("az-Latn"),
            TextDirection::Ltr
        );
        assert_eq!(
            TextDirection::from_locale_tag("pa-Arab"),
            TextDirection::Rtl
        );
        assert_eq!(
            TextDirection::from_locale_tag("ar-Latn"),
            TextDirection::Ltr
        );
        assert_eq!(
            TextDirection::from_locale_tag("ku-Arab"),
            TextDirection::Rtl
        );
    }
}
