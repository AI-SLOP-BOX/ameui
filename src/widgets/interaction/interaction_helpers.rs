use super::*;

/// Splits a query like `git: commit` into `("git", "commit")` when the text
/// before the first colon looks like a command-id scope (lowercase ascii
/// identifier) and at least one command id in the palette uses that scope
/// (`git.commit`). Returns `(None, query)` otherwise so unrecognized prefixes
/// like `todo:` fall back to ordinary substring matching.
fn split_palette_scope<'a>(
    query: &'a str,
    commands: &[crate::view::CommandEntry],
) -> (Option<&'a str>, &'a str) {
    let Some((scope, term)) = query.split_once(':') else {
        return (None, query);
    };
    let scope = scope.trim();
    if scope.is_empty()
        || !scope
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_' || c == '-')
    {
        return (None, query);
    }
    let prefix = format!("{scope}.");
    if commands
        .iter()
        .any(|command| command.id.starts_with(&prefix))
    {
        (Some(scope), term.trim())
    } else {
        (None, query)
    }
}

pub(crate) fn palette_filter(
    commands: &[crate::view::CommandEntry],
    query: &str,
    recent: &[String],
) -> Vec<usize> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        let mut ranked: Vec<usize> = Vec::with_capacity(commands.len());
        for id in recent {
            if let Some(index) = commands.iter().position(|command| command.id == *id)
                && !ranked.contains(&index)
            {
                ranked.push(index);
            }
        }
        let rest: Vec<usize> = (0..commands.len())
            .filter(|index| !ranked.contains(index))
            .collect();
        ranked.extend(rest);
        return ranked;
    }
    let (scope, filter_query) = split_palette_scope(&query, commands);
    let scope_prefix = scope.map(|scope| format!("{scope}."));
    let in_scope = |index: &usize| match &scope_prefix {
        Some(prefix) => commands[*index].id.starts_with(prefix.as_str()),
        None => true,
    };
    let query = filter_query.to_owned();
    let mut scored: Vec<(f64, usize)> = commands
        .iter()
        .enumerate()
        .filter(|(index, _)| in_scope(index))
        .filter_map(|(index, command)| {
            let label = command.label.to_lowercase();
            let score = if let Some(position) = label.find(&query) {
                if position == 0 {
                    0.0
                } else {
                    1.0 + position as f64 * 0.01
                }
            } else if let Some(m) = crate::fuzzy_palette::fuzzy_match(&query, &command.label) {
                let fuzzy_bonus = (m.score.clamp(0, 9_999) as f64) * 0.0001;
                2.0 - fuzzy_bonus
            } else {
                let hint = command
                    .hint
                    .as_deref()
                    .map_or(String::new(), |hint| format!(" {}", hint.to_lowercase()));
                if hint.contains(&query) {
                    3.0
                } else if command
                    .category
                    .as_deref()
                    .is_some_and(|category| category.to_lowercase().contains(&query))
                {
                    4.0
                } else {
                    return None;
                }
            };
            Some((score, index))
        })
        .collect();
    scored.sort_by(|(score_a, index_a), (score_b, index_b)| {
        score_a.total_cmp(score_b).then(index_a.cmp(index_b))
    });
    scored.into_iter().map(|(_, index)| index).collect()
}

/// Parses a gradient stop color (`#RRGGBB` or `#RRGGBBAA`) into RGBA bytes.
pub(crate) fn gradient_stop_rgba(color: &str) -> Option<[u8; 4]> {
    let hex = color.trim().strip_prefix('#')?;
    if !hex.is_ascii() {
        return None;
    }
    let bytes = hex.as_bytes();
    if bytes.len() != 6 && bytes.len() != 8 {
        return None;
    }
    let component = |start: usize| -> Option<u8> {
        let text = std::str::from_utf8(&bytes[start..start + 2]).ok()?;
        u8::from_str_radix(text, 16).ok()
    };
    let r = component(0)?;
    let g = component(2)?;
    let b = component(4)?;
    let a = if bytes.len() == 8 { component(6)? } else { 255 };
    Some([r, g, b, a])
}

/// Interpolates the gradient's color at position `t` (0..=1) across its
/// sorted stops; outside positions clamp to the end stops.
pub(crate) fn gradient_color_at(stops: &[crate::view::GradientStop], t: f64) -> Color {
    if stops.is_empty() {
        return Color::from_rgba8(128, 128, 128, 255);
    }
    let position = (t * 100.0) as f32;
    let mut left = &stops[0];
    let mut right = &stops[stops.len() - 1];
    for window in stops.windows(2) {
        if position >= window[0].position && position <= window[1].position {
            left = &window[0];
            right = &window[1];
            break;
        }
    }
    let lerp = |a: u8, b: u8| -> u8 {
        if right.position <= left.position {
            b
        } else {
            let span = right.position - left.position;
            let offset = (position - left.position).clamp(0.0, span);
            (a as f32 + (b as f32 - a as f32) * (offset / span)).round() as u8
        }
    };
    let old = gradient_stop_rgba(&left.color).unwrap_or([128, 128, 128, 255]);
    let new = gradient_stop_rgba(&right.color).unwrap_or([128, 128, 128, 255]);
    Color::from_rgba8(
        lerp(old[0], new[0]),
        lerp(old[1], new[1]),
        lerp(old[2], new[2]),
        lerp(old[3], new[3]),
    )
}

/// The gradient picker's fixed height: preview track plus handle lane.
pub(crate) const GRADIENT_PICKER_HEIGHT: f32 = 56.0;
/// Curve editor default and minimum canvas heights in logical pixels.
pub(crate) const CURVE_EDITOR_DEFAULT_HEIGHT: f32 = 160.0;
pub(crate) const CURVE_EDITOR_MIN_HEIGHT: f32 = 96.0;
/// Computes a preset-pill width that never clips the widest label. The equal
/// share of the plot width is used when it fits; otherwise the pill grows to
/// `widest_label + padding` so text stays intact (REQ-422).
pub(crate) fn curve_preset_pill_width(
    plot_w: f32,
    pill_count: usize,
    widest_label_w: f32,
    gap: f32,
    padding: f32,
) -> f32 {
    let count = pill_count.max(1) as f32;
    let share = (plot_w - gap * (count - 1.0)) / count;
    share.max(widest_label_w + padding).max(28.0)
}

pub(crate) const CURVE_EDITOR_PRESET_ROW_HEIGHT: f32 = 20.0;
pub(crate) const CURVE_EDITOR_INSET: f32 = 8.0;

/// Plot rectangle inside a curve editor slot, given the slot's painted
/// bounds. Shared by the painter and the pointer interaction code so
/// drag/hit geometry always matches what was painted.
pub(crate) fn curve_plot_rect(x: f32, y: f32, width: f32, height: f32) -> (f32, f32, f32, f32) {
    let inset = CURVE_EDITOR_INSET;
    let plot_x = x + inset;
    let plot_y = y + inset;
    let plot_w = (width - inset * 2.0).max(1.0);
    let plot_h = (height - inset * 2.0 - CURVE_EDITOR_PRESET_ROW_HEIGHT).max(1.0);
    (plot_x, plot_y, plot_w, plot_h)
}

/// Interaction geometry for a curve editor slot.
#[derive(Clone)]
pub(crate) struct CurveEditorBounds {
    pub(crate) id: ViewId,
    pub(crate) identity: crate::view::NodePath,
    pub(crate) points: Vec<crate::view::CurvePoint>,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) clips: Vec<ClipBounds>,
    pub(crate) paint_transform: vello::kurbo::Affine,
}
/// Interaction geometry for one of the easing preset buttons painted at the
/// bottom of a curve editor slot.
#[derive(Clone)]
pub(crate) struct CurvePresetBounds {
    pub(crate) id: ViewId,
    pub(crate) identity: crate::view::NodePath,
    pub(crate) preset: crate::view::CurvePreset,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) clips: Vec<ClipBounds>,
    pub(crate) paint_transform: vello::kurbo::Affine,
}
/// Interaction geometry for a gradient picker slot.
#[derive(Clone)]
pub(crate) struct GradientPickerBounds {
    pub(crate) id: ViewId,
    pub(crate) identity: crate::view::NodePath,
    pub(crate) angle: u16,
    pub(crate) stops: Vec<crate::view::GradientStop>,
    pub(crate) x: f32,
    pub(crate) y: f32,
    pub(crate) width: f32,
    pub(crate) height: f32,
    pub(crate) clips: Vec<ClipBounds>,
    pub(crate) paint_transform: vello::kurbo::Affine,
}

/// Layout constants for the font picker rows.
pub(crate) const FONT_PICKER_ROW_HEIGHT: f32 = 44.0;
pub(crate) const FONT_PICKER_MAX_ROWS: usize = 10;

/// Lists the available font family names from the runtime font system,
/// deduplicated case-insensitively, alphabetically sorted, and capped so a
/// pathological system font set cannot explode the tree.
pub(crate) fn font_picker_families(font_cx: &mut parley::FontContext) -> Vec<String> {
    crate::parley_raster::font_picker_families(font_cx)
}

/// Whether IME input is permitted for the current focus owner. Mirrors the
/// window runtime's focus routing: editable text, canvas, command palette and
/// searchable select all own an IME session (REQ-411).
pub(crate) fn ime_allowed_for_focus(text: bool, canvas: bool, palette: bool, select: bool) -> bool {
    text || canvas || palette || select
}

/// Whether a command palette's declared placeholder is the label a measure
/// interaction is targeting.
pub(crate) fn palette_label_matches(placeholder: Option<&str>, label: &str) -> bool {
    placeholder.is_some_and(|value| value == label)
}

/// Layout constants for the command palette panel.
pub(crate) const PALETTE_QUERY_ROW_HEIGHT: f32 = 44.0;
pub(crate) const PALETTE_ROW_HEIGHT: f32 = 32.0;
pub(crate) const PALETTE_MAX_ROWS: usize = 8;
/// Height reserved at the bottom of the palette when the highlighted row has
/// a hint describing what activating it does (action result preview).
pub(crate) const PALETTE_PREVIEW_ROW_HEIGHT: f32 = 26.0;

/// Accessible name for a command-palette row, combining label, optional
/// category, and optional hint/shortcut annotation.
#[doc(hidden)]
pub fn palette_command_accessible_name(entry: &crate::view::CommandEntry) -> String {
    let mut parts = vec![entry.label.clone()];
    if let Some(category) = entry
        .category
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        parts.push(category.to_owned());
    }
    if let Some(hint) = entry
        .hint
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    {
        parts.push(hint.to_owned());
    }
    parts.join(" — ")
}

/// Computes the query-row label/rect and visible command rows/rects inside a
/// `CommandPalette` using the same geometry rules as painting and hit-testing.
#[doc(hidden)]
#[allow(clippy::type_complexity)]
pub fn palette_visible_layout<'a>(
    commands: &'a [crate::view::CommandEntry],
    placeholder: Option<&str>,
    bounds: [f32; 4],
    query: &str,
    selected: usize,
    recent: &[String],
) -> (
    String,
    [f32; 4],
    Vec<(&'a crate::view::CommandEntry, [f32; 4])>,
) {
    let [x, y, width, height] = bounds;
    let query_label = palette_query_display_text(query, "", placeholder);
    let query_height = PALETTE_QUERY_ROW_HEIGHT.min(height.max(0.0));
    let query_rect = [x, y, width, query_height];
    let filtered = palette_filter(commands, query, recent);
    let preview_height = if palette_preview_text(commands, &filtered, selected).is_some() {
        PALETTE_PREVIEW_ROW_HEIGHT
    } else {
        0.0
    };
    let rows_area = (height - PALETTE_QUERY_ROW_HEIGHT - 12.0 - preview_height).max(0.0);
    let visible_rows = ((rows_area / PALETTE_ROW_HEIGHT).floor() as usize).min(PALETTE_MAX_ROWS);
    let selected_clamped = selected.min(filtered.len().saturating_sub(1));
    let scroll_offset = if visible_rows == 0 || selected_clamped < visible_rows {
        0
    } else {
        selected_clamped + 1 - visible_rows
    };
    let mut rows = Vec::with_capacity(visible_rows);
    for row_index in 0..visible_rows {
        let Some(&command_index) = filtered.get(scroll_offset + row_index) else {
            break;
        };
        let Some(entry) = commands.get(command_index) else {
            continue;
        };
        let row_y = y + PALETTE_QUERY_ROW_HEIGHT + (row_index as f32) * PALETTE_ROW_HEIGHT;
        rows.push((entry, [x, row_y, width, PALETTE_ROW_HEIGHT]));
    }
    (query_label, query_rect, rows)
}
/// Text shown in a command-palette query row. When the query and IME preedit
/// are both empty, the configured placeholder (REQ-412) is shown instead of a
/// hard-coded string; otherwise the typed text plus preedit is shown.
pub(crate) fn palette_query_display_text(
    query: &str,
    preedit: &str,
    placeholder: Option<&str>,
) -> String {
    if query.is_empty() && preedit.is_empty() {
        placeholder.unwrap_or("Search commands…").to_owned()
    } else {
        format!("{query}{preedit}")
    }
}
/// Whether a command hint is a compact key badge (e.g. `⌘B`, `Ctrl+K`)
/// rather than a descriptive action-result sentence. Key badges are already
/// painted inline at the right edge of their row, so they must not also be
/// duplicated in the footer preview strip (REQ-413).
pub(crate) fn palette_hint_is_key_badge(hint: &str) -> bool {
    let hint = hint.trim();
    if hint.is_empty() || hint.chars().count() > 16 {
        return false;
    }
    // Descriptive hints are sentences with spaces; key badges are a single
    // compact token of modifier glyphs plus a key.
    !hint.chars().any(char::is_whitespace)
}

/// Pure accessor for the painted-preview text. Shown when the highlighted
/// row's command declares a descriptive hint. Empty hints and compact key
/// badges already drawn inline are hidden (REQ-413).
pub(crate) fn palette_preview_text(
    commands: &[crate::view::CommandEntry],
    filtered: &[usize],
    selected: usize,
) -> Option<String> {
    let selected = selected.min(filtered.len().saturating_sub(1));
    let command_index = filtered.get(selected).copied()?;
    commands
        .get(command_index)
        .and_then(|command| command.hint.clone())
        .map(|hint| hint.trim().to_owned())
        .filter(|hint| !hint.is_empty() && !palette_hint_is_key_badge(hint))
}
/// Clamps a color-picker SV cursor center so its circular handle (radius
/// `radius`) stays fully inside the saturation/value field. Without this a
/// fully saturated/bright color (e.g. `#ff8a2a`) places the handle exactly on
/// the top/right edge, letting half of it spill outside (REQ-417).
pub(crate) fn clamp_picker_cursor_position(
    raw_x: f32,
    raw_y: f32,
    area_x: f32,
    area_y: f32,
    area_width: f32,
    area_height: f32,
    radius: f32,
) -> (f32, f32) {
    let safe_w = if area_width.is_finite() {
        area_width.max(0.0)
    } else {
        0.0
    };
    let safe_h = if area_height.is_finite() {
        area_height.max(0.0)
    } else {
        0.0
    };
    let safe_r = if radius.is_finite() {
        radius.max(0.0)
    } else {
        0.0
    };
    let ax = if area_x.is_finite() { area_x } else { 0.0 };
    let ay = if area_y.is_finite() { area_y } else { 0.0 };
    let half_w = safe_r.min(safe_w * 0.5);
    let half_h = safe_r.min(safe_h * 0.5);
    let min_x = ax + half_w;
    let max_x = (ax + safe_w - half_w).max(min_x);
    let min_y = ay + half_h;
    let max_y = (ay + safe_h - half_h).max(min_y);
    (
        if raw_x.is_finite() {
            raw_x.clamp(min_x, max_x)
        } else {
            min_x
        },
        if raw_y.is_finite() {
            raw_y.clamp(min_y, max_y)
        } else {
            min_y
        },
    )
}

/// The number of recently activated command ids a palette remembers.
pub(crate) const PALETTE_RECENT_LIMIT: usize = 32;

/// Returns whether every character of `needle` appears in `haystack` in
/// order (a fuzzy subsequence match used by command palette filtering).
pub(crate) fn is_ordered_subsequence(needle: &str, haystack: &str) -> bool {
    let mut chars = haystack.chars();
    needle
        .chars()
        .all(|expected| chars.by_ref().any(|actual| actual == expected))
}

/// The default command palette height: query row, eight result rows, padding.
pub(crate) fn palette_default_height() -> f32 {
    PALETTE_QUERY_ROW_HEIGHT + PALETTE_ROW_HEIGHT * PALETTE_MAX_ROWS as f32 + 12.0
}

/// The smallest sensible command palette height: query row plus one result row.
pub(crate) fn palette_min_height() -> f32 {
    PALETTE_QUERY_ROW_HEIGHT + PALETTE_ROW_HEIGHT + 12.0
}

/// REQ-259: maximum extra scale (15%) a drag source may gain on release, and
/// the release speed (logical px/s) that maps to that full stretch budget.
pub(crate) const DRAG_RELEASE_STRETCH_MAX: f32 = 0.15;
pub(crate) const DRAG_RELEASE_REFERENCE_SPEED: f32 = 1200.0;
/// Trailing pointer-sample window used to estimate the release speed.
pub(crate) const DRAG_RELEASE_SAMPLE_WINDOW: std::time::Duration =
    std::time::Duration::from_millis(150);
/// Spring decay constants for the recorded stretch: exponential time constant
/// and the horizon past which the entry is dropped entirely.
pub(crate) const DRAG_RELEASE_STRETCH_TAU_SECS: f32 = 0.12;
pub(crate) const DRAG_RELEASE_STRETCH_HORIZON: std::time::Duration =
    std::time::Duration::from_millis(500);

/// REQ-259: maps an instantaneous drag-release speed (logical px/s, sign
/// ignored) to a bounded pseudo-stretch factor in `1.0..=1.15`.
///
/// The result is the *initial* displacement of a critically damped spring
/// whose rest length is `1.0`: a stationary release yields exactly `1.0`,
/// faster releases stretch proportionally until the 15% ceiling saturates,
/// and every subsequent paint decays the factor back toward `1.0` (see
/// `WidgetRenderer::sample_drag_release_stretch`). Clamping the magnitude
/// keeps a bogus host-reported velocity (NaN, infinity, or an absurd value)
/// from producing a grotesque scale.
pub(crate) fn drag_release_stretch(velocity: f32) -> f32 {
    if !velocity.is_finite() {
        return 1.0;
    }
    let fraction = (velocity.abs() / DRAG_RELEASE_REFERENCE_SPEED).min(1.0);
    1.0 + fraction * DRAG_RELEASE_STRETCH_MAX
}

pub(crate) fn timeline_major_tick_step(zoom: f32, min_major_px: f64) -> f64 {
    const TICK_STEPS: [f64; 15] = [
        0.01, 0.05, 0.1, 0.25, 0.5, 1.0, 2.0, 5.0, 10.0, 15.0, 30.0, 60.0, 300.0, 900.0, 1800.0,
    ];
    TICK_STEPS
        .iter()
        .copied()
        .find(|step| *step * f64::from(zoom) >= min_major_px)
        .unwrap_or(3600.0)
}

/// How many measures one major ruler tick spans: one measure when a measure
/// already meets the minimum label spacing, otherwise the smallest multiple
/// that does. Measures narrower than one pixel must still accumulate until
/// they reach the spacing budget instead of clamping the denominator to 1.
pub(crate) fn timeline_measure_groups(px_per_measure: f64, min_major_px: f64) -> f64 {
    if px_per_measure >= min_major_px {
        return 1.0;
    }
    if px_per_measure.is_finite()
        && px_per_measure > 0.0
        && min_major_px.is_finite()
        && min_major_px > 0.0
    {
        (min_major_px / px_per_measure).ceil().max(1.0)
    } else {
        1.0
    }
}

/// Major/minor tick steps in beats for the pure beats-domain axis: majors are
/// whole measures (or N measures when zoomed out), minors subdivide down to
/// half/quarter beats when zoomed in. Tempo-independent by construction; one
/// beat is one quarter note, so a measure spans `numerator * 4 / denominator`
/// beats (e.g. 3 beats in 6/8), matching the seconds-based `Beats` axis.
pub(crate) fn timeline_beat_domain_steps(
    zoom: f32,
    min_major_px: f64,
    numerator: u32,
    denominator: u32,
) -> (f64, f64) {
    let beats_per_measure = f64::from(numerator.max(1)) * (4.0 / f64::from(denominator.max(1)));
    let px_per_measure = beats_per_measure * f64::from(zoom);
    let measures_step = timeline_measure_groups(px_per_measure, min_major_px);
    let major = beats_per_measure * measures_step;
    let mut minor = major;
    for step in [1.0, 0.5, 0.25] {
        if step < minor && step * f64::from(zoom) >= min_major_px * 0.5 {
            minor = step;
        }
    }
    (major, minor)
}
