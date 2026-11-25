//! Pure view construction for Ame Command.
//!
//! `view(&PaletteState, &Theme)` is a deterministic, side-effect-free function.
//! The offscreen measurement pin calls it directly, so nothing here may read
//! the clock, the filesystem, an `App`, or a state handle.

use ame_ui::{
    theme::Theme,
    view::{
        ButtonView, Caption, Center, CrossAlignment, EdgeInsets, HStack, Icon, IconWithColor,
        Positioned, ScrollView, Spacer, Text, TextFieldView, TextWeight, VStack, View,
    },
};
use vello::peniko::Color;

use std::path::{Path, PathBuf};

use super::calc::CalcResult;
use super::model::{command_status, Command, FileHit, PaletteState, ScoredHit, Section, COMMANDS};

const WINDOW_W: u32 = 720;
const WINDOW_H: u32 = 560;
/// Real backdrop-blur radius (logical px). The native two-pass path keeps the
/// text atlas alive across the capture pass (see req_backdrop_native pins), so
/// wrapping the panel no longer blanks its children.
const GLASS_RADIUS: u32 = 18;

fn bytes(color: Color) -> [u8; 4] {
    color.to_rgba8().to_u8_array()
}

fn hex(color: Color) -> String {
    let [r, g, b, _] = bytes(color);
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// `#RRGGBBAA` so the card's fill/border composite the painted backdrop via
/// real source-over alpha (the renderer accepts 8-digit colours).
fn hex_a(color: Color, alpha: f32) -> String {
    let [r, g, b, _] = bytes(color);
    let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
    format!("#{r:02x}{g:02x}{b:02x}{a:02x}")
}

/// Pre-composite `fg` over `bg` because CardStyled only takes opaque hex.
fn blend(fg: Color, bg: Color, alpha: f32) -> String {
    let front = bytes(fg);
    let back = bytes(bg);
    let a = alpha.clamp(0.0, 1.0);
    let mix = |i: usize| (front[i] as f32 * a + back[i] as f32 * (1.0 - a)).round() as u8;
    format!("#{:02x}{:02x}{:02x}", mix(0), mix(1), mix(2))
}

fn hairline(theme: &Theme) -> String {
    blend(theme.text, theme.surface, 0.07)
}

/// Exact CardStyled literal (rather than `surface_styled`) so inner padding and
/// spacing are explicit and do not inherit the theme's panel insets.
fn surface(
    children: Vec<View>,
    background: Option<String>,
    border: Option<String>,
    radius: f32,
    padding: u32,
    spacing: u32,
) -> View {
    let has_border = border.is_some();
    View::CardStyled {
        children,
        padding: Some(padding),
        spacing: Some(spacing),
        hover_color: None,
        hover_border_color: None,
        hover_duration_ms: None,
        hover_easing: None,
        hover_elevation: None,
        hover_strength: None,
        hover_scale: None,
        background_color: background,
        border_color: border,
        radius: Some(radius),
        border: Some(has_border),
        corner_smoothing: None,
        shadows: None,
    }
}

/// Raycast guidance: bolder, accent-tinted outline glyphs on rounded chips.
fn icon_chip(name: &str, size: u32, theme: &Theme, emphasis: bool) -> View {
    let tint = if emphasis {
        hex(theme.accent)
    } else {
        blend(theme.text, theme.surface, 0.82)
    };
    let glyph = IconWithColor(name, size, &tint)
        .or_else(|_| Icon(name, size))
        .unwrap_or_else(|_| Text("·").font_size(size / 2))
        // Pin the SVG to its own size so the stack cannot stretch it (which
        // made the glyph sit low-left inside the chip).
        .frame(Some(size), Some(size));
    let fill = blend(
        theme.accent,
        theme.surface,
        if emphasis { 0.20 } else { 0.12 },
    );
    let ring = blend(theme.accent, theme.surface, if emphasis { 0.42 } else { 0.26 });
    // Raycast keeps command icons essentially borderless. Reserve a small
    // square box for alignment but only paint a chip for the selected row;
    // unselected icons are bare glyphs, so no oversized enclosure remains.
    let box_size = size + 6;
    let inner = Center(vec![glyph]);
    if emphasis {
        surface(vec![inner], Some(fill), Some(ring), 6.0, 0, 0)
    } else {
        surface(vec![inner], None, None, 0.0, 0, 0)
    }
    .frame(Some(box_size), Some(box_size))
}

fn keycap(key: &str, label: &str, theme: &Theme) -> View {
    let mut children = vec![surface(
        vec![Caption(key.to_owned()).font_size(11)],
        Some(blend(theme.text, theme.surface, 0.06)),
        Some(blend(theme.text, theme.surface, 0.14)),
        4.0,
        3,
        0,
    )];
    if !label.is_empty() {
        children.push(Caption(label.to_owned()).font_size(11));
    }
    HStack(children)
}

/// 2026 Raycast "tags for scale": the category is a small chip, not a filter.
fn tag_chip(category: &str, theme: &Theme) -> View {
    surface(
        vec![Caption(category.to_ascii_uppercase()).font_size(9)],
        Some(blend(theme.accent, theme.surface, 0.16)),
        Some(blend(theme.accent, theme.surface, 0.32)),
        4.0,
        3,
        0,
    )
}

fn hairline_view(theme: &Theme) -> View {
    surface(vec![], Some(hairline(theme)), None, 0.0, 0, 0).frame(None, Some(1))
}

fn vertical_divider(theme: &Theme) -> View {
    surface(vec![], Some(hairline(theme)), None, 0.0, 0, 0).frame(Some(1), None)
}

fn section_header(label: &str, _theme: &Theme) -> View {
    // The arrow marker distinguishes a real section header from a row's
    // category tag chip (2026 Raycast tags use the bare uppercase label).
    Caption(format!("▸ {}", label.to_ascii_uppercase()))
        .font_size(11)
        .weight(TextWeight::Semibold)
        .padding_insets(EdgeInsets { left: 10, right: 0, top: 8, bottom: 4 })
}

/// Raycast guidance item 2: 40px leading icon chip, bold centred glyph.
fn row_view(rank: usize, command: &Command, selected: bool, theme: &Theme) -> View {
    let mut content = vec![
        icon_chip(command.icon, 24, theme, selected),
        VStack(vec![
            Text(command.title).font_size(15).weight(TextWeight::Semibold),
            HStack(vec![
                Caption(command.subtitle).font_size(11),
                tag_chip(command.category, theme),
            ]),
        ])
        .grow(1),
        keycap(command.shortcut, "", theme),
    ];
    if selected {
        // 3px accent bar on the leading edge of the selected row.
        let bar = surface(
            vec![Caption(" ".to_owned())],
            Some(hex(theme.accent)),
            None,
            0.0,
            0,
            0,
        )
        .frame(Some(3), Some(40));
        content.insert(0, bar);
    }
    let button = ButtonView::new(command.title)
        .ghost()
        .action_id(format!("palette.row.{rank}"))
        .content(HStack(content).align(CrossAlignment::Center));
    surface(
        vec![button.into()],
        if selected {
            Some(blend(theme.accent, theme.surface, 0.18))
        } else {
            None
        },
        None,
        8.0,
        if selected { 5 } else { 6 },
        6,
    )
    .frame(None, Some(52))
}

/// A real file/folder row. Same Raycast geometry as a command row, but the
/// subtitle is the on-disk path and the keycap promises a real open. `recent`
/// adds a small accent clock glyph to the title so the RECENT group is legible
/// without changing row height or alignment.
fn file_row_view(
    rank: usize,
    file: &FileHit,
    selected: bool,
    theme: &Theme,
    recent: bool,
) -> View {
    let mut title = vec![Text(file.name.clone()).font_size(15).weight(TextWeight::Semibold)];
    if recent {
        title.push(icon_chip("clock", 14, theme, true));
    }
    let mut content = vec![
        icon_chip(file.icon, 22, theme, selected),
        VStack(vec![
            HStack(title),
            Caption(file.path.to_string_lossy().into_owned()).font_size(11),
        ])
        .grow(1),
        keycap("↵", if file.is_dir { "enter" } else { "open" }, theme),
    ];
    if selected {
        let bar = surface(
            vec![Caption(" ".to_owned())],
            Some(hex(theme.accent)),
            None,
            0.0,
            0,
            0,
        )
        .frame(Some(3), Some(40));
        content.insert(0, bar);
    }
    let button = ButtonView::new(file.name.clone())
        .ghost()
        .action_id(format!("palette.row.{rank}"))
        .content(HStack(content));
    surface(
        vec![button.into()],
        if selected {
            Some(blend(theme.accent, theme.surface, 0.18))
        } else {
            None
        },
        None,
        8.0,
        if selected { 5 } else { 6 },
        6,
    )
    .frame(None, Some(52))
}

/// Sigma-style chip for an inline answer — a text glyph, no emoji or new icon.
fn calc_chip(selected: bool, theme: &Theme) -> View {
    let glyph = Text("Σ").font_size(22).weight(TextWeight::Semibold).accent();
    let fill = blend(theme.accent, theme.surface, if selected { 0.26 } else { 0.18 });
    let ring = blend(theme.accent, theme.surface, if selected { 0.58 } else { 0.40 });
    surface(vec![glyph], Some(fill), Some(ring), 9.0, 0, 0).frame(Some(48), Some(48))
}

/// Inline answer row: expression as caption, the value large and accented.
fn calc_row_view(rank: usize, calc: &CalcResult, selected: bool, theme: &Theme) -> View {
    let mut content = vec![
        calc_chip(selected, theme),
        VStack(vec![
            Text(calc.value.clone()).font_size(20).weight(TextWeight::Semibold).accent(),
            HStack(vec![Caption(calc.expression.clone()).font_size(11), tag_chip("CALC", theme)]),
        ])
        .grow(1),
        keycap("↵", "copy", theme),
    ];
    if selected {
        let bar = surface(
            vec![Caption(" ".to_owned())],
            Some(hex(theme.accent)),
            None,
            0.0,
            0,
            0,
        )
        .frame(Some(3), Some(40));
        content.insert(0, bar);
    }
    let button = ButtonView::new(calc.value.clone())
        .ghost()
        .action_id(format!("palette.row.{rank}"))
        .content(HStack(content));
    surface(
        vec![button.into()],
        if selected { Some(blend(theme.accent, theme.surface, 0.18)) } else { None },
        None,
        8.0,
        if selected { 5 } else { 6 },
        6,
    )
    .frame(None, Some(52))
}

/// Mixed Root Search rows. `Section::Files` gets a real `FILES` header; inside
/// the command group the original category headers are preserved verbatim.
fn result_rows(
    hits: &[ScoredHit],
    files: &[FileHit],
    bookmarks: &[PathBuf],
    calc: Option<&CalcResult>,
    selection: usize,
    compact: bool,
    theme: &Theme,
) -> Vec<View> {
    let mut views = Vec::new();
    for (rank, hit) in hits.iter().enumerate() {
        let group = hit.group_label(COMMANDS);
        let new_group = rank == 0 || hits[rank - 1].group_label(COMMANDS) != group;
        if new_group && !compact {
            views.push(section_header(group, theme));
        }
        match hit.section {
            Section::Calc => {
                if let Some(calc) = calc {
                    views.push(calc_row_view(rank, calc, rank == selection, theme));
                }
            }
            Section::Recent => {
                if let Some(file) = hit.file.and_then(|index| files.get(index)) {
                    views.push(file_row_view(rank, file, rank == selection, theme, true));
                }
            }
            Section::Bookmarks => {
                // A bookmark is a real saved folder: render it with the same
                // honest on-disk path row as a directory, under BOOKMARKS.
                if let Some(path) = hit.bookmark.and_then(|index| bookmarks.get(index)) {
                    let name = path.file_name().and_then(|n| n.to_str())
                        .unwrap_or("bookmark").to_owned();
                    let saved = FileHit {
                        path: path.clone(), name, is_dir: true, icon: "bookmark_add",
                    };
                    views.push(file_row_view(rank, &saved, rank == selection, theme, false));
                }
            }
            Section::Commands => {
                if let Some(index) = hit.command {
                    views.push(row_view(rank, &COMMANDS[index], rank == selection, theme));
                }
            }
            Section::Files => {
                if let Some(file) = hit.file.and_then(|index| files.get(index)) {
                    views.push(file_row_view(rank, file, rank == selection, theme, false));
                }
            }
        }
        let last_in_group =
            rank + 1 == hits.len() || hits[rank + 1].group_label(COMMANDS) != group;
        if !last_in_group {
            views.push(hairline_view(theme));
        }
    }
    views
}

/// Raycast guidance item 1: the search bar is the visual centre of the window.
fn search_bar(state: &PaletteState, theme: &Theme) -> View {
    let mut children = vec![
        // Spotlight-style: the magnifier lives INSIDE the same rounded field
        // as the text (via TextFieldView::leading_icon), not in a separate
        // chip to the left — so the icon and placeholder share one baseline.
        View::TextField(
            TextFieldView::new(
                state.query.clone(),
                "ファイルを検索するか、URL を入力",
            )
            .leading_icon("search")
            .change_action_id("palette.search.changed")
            // A focused TextField consumes Enter and emits this submit action
            // instead of a Key event, so Enter must be wired here as well as
            // in the Key arm (which only fires when no field has focus).
            .submit_action_id("palette.submit"),
        )
        .frame(None, Some(56))
        .grow(1),
    ];
    if !state.query.is_empty() {
        children.push(
            ButtonView::new("Clear")
                .small()
                .ghost()
                .action_id("palette.clear")
                .into(),
        );
    }
    // A real mode badge: `app.recent` / `app.quick_actions` change what the
    // list shows, so the filtered view must be visible in the search bar.
    // Bookmarks are browsable: the chip is a real button that toggles the view,
    // and the badge flips to a "back to all" control once inside it.
    let badge = state.view_mode.label();
    if !badge.is_empty() {
        children.push(tag_chip(badge, theme));
    }
    children.push(
        ButtonView::new(if badge == "bookmarks" { "back to all" } else { "bookmarks" })
            .small()
            .ghost()
            .action_id("palette.bookmarks")
            .into(),
    );
    children.push(keycap("⌘K", "", theme));
    children.push(
        Caption(state.result_count_label())
            .font_size(12)
            .frame(Some(76), None),
    );
    surface(
        vec![HStack(children)],
        Some(hex(theme.surface)),
        Some(hairline(theme)),
        12.0,
        14,
        10,
    )
    .frame(None, Some(88))
}

fn meta_row(label: &str, value: &str, _theme: &Theme) -> View {
    HStack(vec![
        Caption(label.to_owned()).font_size(11),
        Spacer(),
        Caption(value.to_owned()).font_size(11),
    ])
    .frame(None, Some(20))
}

fn preview_view(command: Option<&Command>, theme: &Theme) -> View {
    let mut children = vec![
        Caption("PREVIEW")
            .font_size(11)
            .weight(TextWeight::Semibold),
    ];
    match command {
        Some(command) => {
            children.push(icon_chip(command.icon, 64, theme, true).frame(Some(76), Some(76)));
            children.push(Text(command.title).font_size(18).weight(TextWeight::Semibold));
            children.push(Caption(command.subtitle).font_size(12));
            children.push(hairline_view(theme));
            children.push(meta_row("Category", command.category, theme));
            children.push(meta_row("Shortcut", command.shortcut, theme));
            // Honest per-command status from the pure model mapping: a command
            // that really runs never claims to be a dry run, and a deliberately
            // unautomatable one says so before Enter is pressed.
            children.push(meta_row("Status", command_status(command.id), theme));
            children.push(Spacer());
            children.push(Caption("Press ↵ to run").font_size(11));
            children.push(
                ButtonView::new("Run")
                    .primary()
                    .action_id("palette.run")
                    .into(),
            );
        }
        None => {
            children.push(icon_chip("search", 64, theme, false).frame(Some(76), Some(76)));
            children.push(Caption("Nothing selected").font_size(12));
            children.push(Spacer());
        }
    }
    surface(
        vec![VStack(children)],
        Some(blend(theme.surface, theme.background, 0.5)),
        Some(hairline(theme)),
        14.0,
        14,
        10,
    )
    .frame(Some(240), None)
}

/// Preview for a real file row: the on-disk path and an honest "open" promise.
/// A remembered file also gets a "Forget" button so recency stays under the
/// user's control instead of silently accumulating.
fn file_preview_view(file: &FileHit, can_forget: bool, theme: &Theme) -> View {
    let kind = if file.is_dir { "Directory" } else { "File" };
    let mut actions: Vec<View> =
        vec![ButtonView::new("Open").primary().action_id("palette.run").into()];
    if can_forget {
        actions.insert(
            0,
            ButtonView::new("Forget")
                .small()
                .ghost()
                .action_id("palette.forget_recent")
                .into(),
        );
    }
    let children = vec![
        Caption("PREVIEW").font_size(11).weight(TextWeight::Semibold),
        icon_chip(file.icon, 64, theme, true).frame(Some(76), Some(76)),
        Text(file.name.clone()).font_size(18).weight(TextWeight::Semibold),
        Caption(file.path.to_string_lossy().into_owned()).font_size(12),
        hairline_view(theme),
        meta_row("Kind", kind, theme),
        meta_row("Shortcut", "↵", theme),
        meta_row("Status", "Real file · Enter to act", theme),
        Spacer(),
        Caption("Press ↵ to open / enter").font_size(11),
        HStack(actions),
    ];
    surface(
        vec![VStack(children)],
        Some(blend(theme.surface, theme.background, 0.5)),
        Some(hairline(theme)),
        14.0,
        14,
        10,
    )
    .frame(Some(240), None)
}

/// Preview for a persisted bookmark. Enter navigates to the saved folder — a
/// real effect, not a pretend "open document" that this app has no model for.
fn bookmark_preview_view(path: &Path, theme: &Theme) -> View {
    let children = vec![
        Caption("PREVIEW").font_size(11).weight(TextWeight::Semibold),
        icon_chip("bookmark_add", 64, theme, true).frame(Some(76), Some(76)),
        Text("Bookmark").font_size(18).weight(TextWeight::Semibold),
        Caption(path.to_string_lossy().into_owned()).font_size(12),
        hairline_view(theme),
        meta_row("Kind", "Saved folder", theme),
        meta_row("Shortcut", "↵", theme),
        meta_row("Status", "Saved · Enter to navigate", theme),
        Spacer(),
        Caption("Press ↵ to enter this folder").font_size(11),
        ButtonView::new("Open folder").primary().action_id("palette.run").into(),
    ];
    surface(
        vec![VStack(children)],
        Some(blend(theme.surface, theme.background, 0.5)),
        Some(hairline(theme)),
        14.0,
        14,
        10,
    )
    .frame(Some(240), None)
}

/// Preview for an inline answer: expression -> value and an honest copy hint.
fn calc_preview_view(calc: &CalcResult, theme: &Theme) -> View {
    let children = vec![
        Caption("PREVIEW").font_size(11).weight(TextWeight::Semibold),
        calc_chip(true, theme).frame(Some(76), Some(76)),
        Caption("RESULT").font_size(11),
        // 18px keeps the optical negative tracking mild (-0.1px at this size);
        // at 22px (-0.4px) the monospace '6' and '8' of a value like "168"
        // collide into a "B"-shaped glyph and the result becomes unreadable.
        Text(calc.value.clone()).font_size(18).weight(TextWeight::Semibold).accent(),
        hairline_view(theme),
        meta_row("Expression", &calc.expression, theme),
        meta_row("Kind", "Inline calc · static rates", theme),
        Spacer(),
        Caption("Press Enter to copy result").font_size(11),
        ButtonView::new("Copy result").primary().action_id("palette.run").into(),
    ];
    surface(
        vec![VStack(children)],
        Some(blend(theme.surface, theme.background, 0.5)),
        Some(hairline(theme)),
        14.0,
        14,
        10,
    )
    .frame(Some(240), None)
}

/// A keycap that is also a real button, wired to a palette action id.
fn action_keycap(key: &str, label: &str, action: &str, theme: &Theme) -> View {
    ButtonView::new(key.to_owned())
        .ghost()
        .action_id(action)
        .content(keycap(key, label, theme))
        .into()
}

/// Raycast guidance item 3: a real bottom action bar, not a generic hint strip.
/// Left = navigation title + toast. Right = contextual actions with shortcuts.
fn action_bar(state: &PaletteState, theme: &Theme, files: &[FileHit]) -> View {
    let title = match state.selected_hit() {
        Some(hit) if matches!(hit.section, Section::Files | Section::Recent) => hit
            .file
            .and_then(|index| files.get(index))
            .map(|file| file.name.as_str())
            .unwrap_or("Ame Command"),
        Some(hit) if hit.section == Section::Calc => "Copy result",
        Some(hit) if hit.section == Section::Bookmarks => "Bookmarks",
        Some(hit) => hit
            .command
            .and_then(|index| COMMANDS.get(index))
            .map(|command| command.title)
            .unwrap_or("Ame Command"),
        None => "Ame Command",
    };
    let toast = state.toast.as_deref().unwrap_or("Ready · ↑↓ navigate");
    // Single line: the 44px bar has only ~20px of content height after padding,
    // so a two-line VStack clipped the toast and made Enter produce no repaint.
    let left = HStack(vec![
        Text(title).font_size(12).weight(TextWeight::Semibold),
        Caption(format!("  ·  {toast}")).font_size(11),
    ]);
    // Raycast's action bar keeps keycap labels terse. Six verbose labels
    // overflowed the 720px bar and got clipped to "naviga…"/"comp…", so use
    // short verbs that fit without truncation.
    let compact_label = if state.compact { "on" } else { "compact" };
    let hide_label = if state.hidden { "reopen" } else { "hide" };
    let right = HStack(vec![
        keycap("↑↓", "nav", theme),
        keycap("↵", "run", theme),
        action_keycap("⌥⌘C", "copy", "palette.copy_path", theme),
        keycap("⌃⇧C", compact_label, theme),
        keycap("⌘K", hide_label, theme),
        keycap("esc", "clear", theme),
    ]);
    surface(
        vec![HStack(vec![left, Spacer(), right])],
        Some(blend(theme.surface, theme.background, 0.5)),
        Some(hairline(theme)),
        10.0,
        12,
        8,
    )
    .frame(None, Some(44))
}

/// A real, perceptible backdrop: a dark base plus two broad accent/ink blobs.
/// The backdrop is painted behind a translucent panel, so the blobs remain
/// visible through it (real alpha glass, not a recoloured flat surface).
fn backdrop_layer(theme: &Theme) -> View {
    // Radius matches the CSD corner (16px) so the backdrop does not paint a
    // square background into the rounded window corners — that made the CSD
    // corner pixel identical to the panel and defeated the rounded-corner E2E.
    let base = surface(
        vec![],
        Some(hex(theme.background)),
        None,
        16.0,
        0,
        0,
    )
    .frame(Some(WINDOW_W), Some(WINDOW_H));
    let accent_glow = surface(
        vec![],
        Some(blend(theme.accent, theme.background, 0.24)),
        None,
        150.0,
        0,
        0,
    )
    .frame(Some(400), Some(340));
    let ink_glow = surface(
        vec![],
        Some(blend(theme.text, theme.background, 0.06)),
        None,
        170.0,
        0,
        0,
    )
    .frame(Some(440), Some(380));
    View::ZStack(vec![
        base,
        Positioned(Some(8), Some(8), None, None, accent_glow),
        Positioned(None, None, Some(8), Some(8), ink_glow),
    ])
    .frame(Some(WINDOW_W), Some(WINDOW_H))
}

fn closed_view(theme: &Theme) -> View {
    let row = HStack(vec![
        icon_chip("terminal", 32, theme, true),
        Text("Ame Command").font_size(18).weight(TextWeight::Semibold),
        keycap("⌘K", "reopen", theme),
    ]);
    surface(
        vec![Center(vec![row])],
        Some(hex(theme.background)),
        Some(hairline(theme)),
        16.0,
        12,
        8,
    )
    .frame(Some(WINDOW_W), Some(WINDOW_H))
}

/// Build the whole palette. Pure: identical state + theme + files always yield
/// the same tree, which is what makes offscreen pixel pins meaningful. The
/// index is passed in (never read here) so this remains a pure view builder.
pub fn view(state: &PaletteState, theme: &Theme, files: &[FileHit]) -> View {
    if state.hidden {
        return closed_view(theme);
    }
    let hits = state.hits();
    let rows = result_rows(
        &hits, files, &state.bookmarks, state.calc.as_ref(), state.selection, state.compact, theme,
    );
    let list = if rows.is_empty() {
        Center(vec![Caption("No commands match your search.").font_size(12)])
            .frame(None, Some(386))
    } else {
        ScrollView(386, rows)
    };
    let list_panel = surface(
        vec![list],
        Some(blend(theme.background, theme.surface, 0.18)),
        None,
        12.0,
        6,
        2,
    );
    let body = if state.compact {
        // Compact Mode: preview pane and section headers are both removed.
        list_panel.grow(1)
    } else {
        let preview = match state.selected_hit() {
            Some(hit) if hit.file.is_some() => hit
                .file
                .and_then(|index| files.get(index))
                .map(|file| {
                    let can_forget = state.recent.iter().any(|entry| entry.path == file.path);
                    file_preview_view(file, can_forget, theme)
                }),
            Some(hit) if hit.section == Section::Calc => {
                state.calc.as_ref().map(|calc| calc_preview_view(calc, theme))
            }
            Some(hit) if hit.section == Section::Bookmarks => hit
                .bookmark
                .and_then(|index| state.bookmarks.get(index))
                .map(|path| bookmark_preview_view(path, theme)),
            Some(hit) => hit
                .command
                .and_then(|index| COMMANDS.get(index))
                .map(|command| preview_view(Some(command), theme)),
            None => None,
        }
        .unwrap_or_else(|| preview_view(None, theme));
        HStack(vec![
            list_panel.grow(1),
            vertical_divider(theme),
            preview,
        ])
        .grow(1)
    };
    let content = VStack(vec![
        search_bar(state, theme),
        hairline_view(theme),
        body,
        hairline_view(theme),
        action_bar(state, theme, files),
    ])
    .frame(Some(WINDOW_W), Some(WINDOW_H));
    // Genuine frosted glass: an 8-digit #RRGGBBAA card fill composites the
    // painted backdrop *behind* the panel via real source-over alpha, while
    // the child text stays fully opaque (a View::Opacity wrapper would fade
    // the text too). The hairline border uses a translucent alpha as well, so
    // neither the fill nor the border forms an opaque plate over the backdrop.
    let glass_fill = hex_a(theme.surface, 0.86);
    let glass_border = hex_a(Color::from_rgba8(255, 255, 255, 255), 0.10);
    let panel_background = surface(
        vec![],
        Some(glass_fill),
        Some(glass_border),
        16.0,
        0,
        0,
    );
    let frosted_panel = View::ZStack(vec![panel_background, content])
        .frame(Some(WINDOW_W), Some(WINDOW_H));
    // Genuine frosted glass: the two-pass `backdrop_blur` captures and blurs
    // the `backdrop_layer` behind this panel, so the accent/ink blobs are
    // actually diffused through the panel — not merely recoloured. The 8-digit
    // alpha card fill lets that blurred backdrop remain perceptible while the
    // child text stays crisp (the engine now keeps the glyph atlas alive
    // across the capture pass — see req_backdrop_native pins).
    View::ZStack(vec![
        backdrop_layer(theme),
        View::backdrop_blur(GLASS_RADIUS, frosted_panel),
    ])
    .frame(Some(WINDOW_W), Some(WINDOW_H))
}
