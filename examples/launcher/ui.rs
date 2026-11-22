//! Visual helpers split out of `launcher.rs` so the example stays under its
//! 800-line cap. Pure view construction only: no app state, no I/O, no clocks.
//!
//! These were originally private free functions in `launcher.rs`; moving them
//! verbatim keeps the rendered tree (and therefore E2E frame hashes) unchanged.

use ame_ui::{
    launcher_model::Command,
    launcher_preview::PreviewContent,
    launcher_theme::{LauncherTheme, ResolvedTheme, Rgba},
    view::{AssetImageWithFit, ButtonView, EdgeInsets, ImageFit, StackAxis, View},
};

/// Row geometry. Subtitles get their own line inside ~44px, so they never
/// overlap the next row.
pub(crate) const ROW_HEIGHT: u32 = 44;
pub(crate) const RESULT_COLUMN_WIDTH: u32 = 470;
pub(crate) const PREVIEW_COLUMN_WIDTH: u32 = 280;

/// Resolve the shipped Raycast preset once per call. All panel, border and
/// selection paints below use these same tokens, so the declared theme and
/// the actual pixels agree.
pub(crate) fn theme_tokens() -> ResolvedTheme {
    LauncherTheme::raycast_dark().resolve()
}

/// `#RRGGBB` paint string from a resolved token. `CardStyled` paints an opaque
/// fill, so the token's alpha is intentionally ignored here.
pub(crate) fn hex(color: Rgba) -> String {
    let c = color.sanitized();
    format!("#{:02X}{:02X}{:02X}", (c.r * 255.0).round() as u8, (c.g * 255.0).round() as u8,
             (c.b * 255.0).round() as u8)
}

/// Prominent inline calculator answer, inserted at the top of the results
/// stack when the query parses as arithmetic or a unit conversion.
pub(crate) fn calc_line(answer: &str, tokens: &ResolvedTheme) -> View {
    quiet_surface(
        vec![View::Padding {
            insets: EdgeInsets { top: 4, right: 10, bottom: 4, left: 10 },
            child: Box::new(View::Text(format!("= {answer}")).font_size(20)),
        }],
        &hex(tokens.selection),
        &hex(tokens.accent),
        tokens.pill_radius,
    )
    .frame(Some(RESULT_COLUMN_WIDTH), Some(28))
}

/// A single 44px result row: accent icon tile, title + subtitle on separate
/// lines, and a full (never truncated) category caption on the right.
///
/// `icon` is `(asset_id, revision)` for a real rasterized app icon; `None`
/// keeps the original glyph tile. `pill_offset` is the selection highlight's
/// target-relative spring offset in logical pixels. It is applied with
/// `View::offset` (paint/hit-test only, layout slot unchanged) and clamped to
/// one row height so the glide stays subtle and never moves a sibling row.
pub(crate) fn result_row(
    command: &Command,
    selected: bool,
    tokens: &ResolvedTheme,
    icon: Option<(&str, u64)>,
    pill_offset: f64,
) -> View {
    let icon_content = match icon {
        Some((asset_id, revision)) => AssetImageWithFit(
            asset_id, revision, 30, 30, ImageFit::Contain,
        ),
        None => View::Center(vec![View::Text(command.icon.to_string()).font_size(17)]),
    };
    let icon = quiet_surface(
        vec![icon_content],
        &hex(tokens.accent), &hex(tokens.accent), tokens.pill_radius,
    ).frame(Some(30), Some(30));

    let labels = View::Stack {
        axis: StackAxis::Vertical,
        spacing: 3,
        children: vec![
            View::Text(command.title.clone()).font_size(14),
            View::Caption(command.subtitle.clone()),
        ],
    };

    // Plain Caption instead of Badge: the full "File" / "Action" / "App"
    // label is always visible, no ellipsis.
    let category = View::Caption(command.category.clone());
    let content = View::HStack(vec![icon, labels, View::Spacer, category]);

    let button: View = ButtonView::new(format!("Open {}", command.title))
        .ghost()
        .small()
        .action_id("launcher.open")
        .action_value(command.id.clone())
        .content(content)
        .into();

    let (background, border) = if selected {
        (hex(tokens.selection), hex(tokens.accent))
    } else {
        (hex(tokens.panel), hex(tokens.border))
    };
    let row = quiet_surface(
        vec![button.frame(None, Some(ROW_HEIGHT - 2))],
        &background,
        &border,
        tokens.pill_radius,
    )
    .frame(None, Some(ROW_HEIGHT));

    // Presentation-only highlight glide: no layout change, so all 44px row
    // geometry, search-field colors and the Quick Look pane stay intact.
    let offset = pill_offset.clamp(-(ROW_HEIGHT as f64), ROW_HEIGHT as f64).round() as i32;
    if selected && offset != 0 {
        row.offset(0, offset)
    } else {
        row
    }
}

/// Right-hand Quick Look pane, built from `launcher_preview`'s bounded model.
pub(crate) fn preview_pane(preview: &PreviewContent, tokens: &ResolvedTheme) -> View {
    let mut children: Vec<View> = vec![View::Caption("QUICK LOOK".to_owned())];
    let glyph = preview.icon_hint.map(|g| format!("{g}  ")).unwrap_or_default();
    children.push(View::Text(format!("{glyph}{}", preview.title)).font_size(16));
    children.push(View::Caption(preview.subtitle.clone()));

    for line in wrap_text(&preview.body, 44).into_iter().take(6) {
        children.push(View::Caption(line));
    }
    for line in preview.lines.iter().take(5) {
        for part in wrap_text(line, 44).into_iter().take(2) {
            children.push(View::Caption(part));
        }
    }
    if !preview.tags.is_empty() {
        children.push(View::Caption(format!("tags: {}", preview.tags.join(" · "))));
    }

    quiet_surface(
        vec![View::Padding {
            insets: EdgeInsets {
                top: 12,
                right: 12,
                bottom: 12,
                left: 12,
            },
            child: Box::new(View::Stack {
                axis: StackAxis::Vertical,
                spacing: 8,
                children,
            }),
        }],
        &hex(tokens.panel),
        &hex(tokens.border),
        tokens.pill_radius,
    )
    .frame(Some(PREVIEW_COLUMN_WIDTH), Some(556))
}

/// Greedy character wrap so long preview prose stays inside the pane instead
/// of overflowing into the results column.
pub(crate) fn wrap_text(text: &str, width: usize) -> Vec<String> {
    let mut out = Vec::new();
    for raw in text.lines() {
        let chars: Vec<char> = raw.chars().collect();
        if chars.is_empty() { out.push(String::new()); }
        for chunk in chars.chunks(width) { out.push(chunk.iter().collect()); }
    }
    out
}

/// A non-hovering container with an explicit background, border, and radius.
/// `padding: Some(0)` keeps row heights predictable (the theme's card padding
/// would otherwise dominate these compact rows).
pub(crate) fn quiet_surface(children: Vec<View>, background: &str, border: &str, radius: f32) -> View {
    View::CardStyled {
        children,
        padding: Some(0),
        spacing: Some(0),
        hover_color: None, hover_border_color: None, hover_duration_ms: None, hover_easing: None,
        hover_elevation: Some(0.0), hover_strength: Some(0.0), hover_scale: None,
        background_color: Some(background.to_owned()),
        border_color: Some(border.to_owned()),
        radius: Some(radius),
        border: Some(true),
        corner_smoothing: None,
        shadows: None,
    }
}
