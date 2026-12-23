use super::*;

/// Inner paint of a wide pill: white chip at left, title + up to two captions.
/// Shared by the interactive pills and the non-interactive status chip so the
/// pixels stay identical while the action semantics differ.
pub(super) fn pill_content(
    title: &str,
    subtitle: [&str; 2],
    source: String,
    width: u32,
    glyph_size: u32,
    detail_action: Option<&'static str>,
) -> View {
    // Reference typography is larger than IconTextRow's fixed 15/11px: the
    // focus title wraps to two lines ("おやすみ" / "モード") with an "オン"
    // caption below, matching the screenshot. A `title` containing '\n' is
    // rendered as separate lines; the fixed-width text column keeps glyphs
    // inside the pill instead of overflowing.
    let mut lines: Vec<View> = title
        .split('\n')
        .map(|part| Text(part.to_owned()).font_size(17).weight(TextWeight::Bold))
        .collect();
    if !subtitle[0].is_empty() {
        lines.push(Caption(subtitle[0].to_owned()).font_size(12));
    }
    if !subtitle[1].is_empty() {
        lines.push(Caption(subtitle[1].to_owned()).font_size(12));
    }
    let chev_w = if detail_action.is_some() { 18 } else { 0 };
    let text_w = width.saturating_sub(CHIP_SIZE + 14 * 2 + 10 + chev_w);
    let mut row = vec![
        chip_sized(source, glyph_size).align(CrossAlignment::Center),
        stack(StackAxis::Vertical, 2, lines)
            .frame(Some(text_w), None)
            .align(CrossAlignment::Center),
    ];
    if let Some(action) = detail_action {
        row.push(
            actionable(
                action,
                "詳細",
                View::Svg {
                    source: chevron_glyph(MUTED, 16),
                    width: 16,
                    height: 16,
                    fit: ame_ui::view::ImageFit::Contain,
                    primary: None,
                    secondary: None,
                },
            )
            .align(CrossAlignment::Center),
        );
    }
    stack(StackAxis::Horizontal, 10, row)
}

/// Standard wide, TAPPABLE pill. Every caller here issues a real OS call with
/// the new value (or an explicit honest "no OS control" note for status-only
/// buttons) and is mirrored to `last_os` by the host.
pub(super) fn connectivity_pill(
    id: &'static str,
    title: &str,
    subtitle: [&str; 2],
    source: String,
    width: u32,
    glyph_size: u32,
    state: &CcState,
) -> View {
    let focused = state.focused() == id;
    let detail_action = match id {
        "wifi" if state.hovered_wifi => Some("cc.page.wifi"),
        "bluetooth" if state.hovered_bluetooth => Some("cc.page.bluetooth"),
        "focus" if state.hovered_focus => Some("cc.page.focus"),
        _ => None,
    };
    actionable(
        id_to_action(id),
        title,
        tile(
            vec![pill_content(
                title,
                subtitle,
                source,
                width,
                glyph_size,
                detail_action,
            )],
            width,
            ROW_H,
            PILL_GLASS,
            focused,
            14,
        ),
    )
    .frame(Some(width), Some(ROW_H))
}

/// A pill that is deliberately NOT a button: same paint as a connectivity
/// pill, but no `ButtonView`, no action id and no focus ring. Used for AirDrop
/// because there is no stable OS API for it — a fake toggle would lie to the
/// user, so pressing it is impossible by construction.
pub(super) fn status_pill(title: &str, subtitle: [&str; 2], source: String, width: u32) -> View {
    tile(
        vec![pill_content(
            title, subtitle, source, width, GLYPH_SIZE, None,
        )],
        width,
        ROW_H,
        PILL_GLASS,
        false,
        14,
    )
    .frame(Some(width), Some(ROW_H))
}

pub(super) fn id_to_action(id: &str) -> &'static str {
    match id {
        "wifi" => "cc.toggle.wifi",
        "bluetooth" => "cc.toggle.bluetooth",
        "focus" => "cc.toggle.focus",
        "dark" => "cc.dark",
        "media" => "cc.media.play",
        "music" => "cc.music.play",
        "list" => "cc.list",
        "copy" => "cc.copy",
        "output" => "cc.output",
        "brightness" => "cc.brightness",
        "volume" => "cc.volume",
        _ => "cc.none",
    }
}

/// Round icon-only button (list / copy / AirPlay / music).
/// `glyph` is the SVG draw size: the appearance toggle needs a large disc so
/// its white crescent reads, while list/copy stay at the compact 30px.
pub(super) fn round_button(
    id: &'static str,
    label: &str,
    source: String,
    size: u32,
    glyph: u32,
    fill: &str,
    state: &CcState,
) -> View {
    let focused = state.focused() == id;
    let content = Center(vec![View::Svg {
        source,
        width: glyph,
        height: glyph,
        fit: ame_ui::view::ImageFit::Contain,
        primary: None,
        secondary: None,
    }]);
    actionable(
        id_to_action(id),
        label,
        Center(vec![
            surface(
                vec![content],
                Some(fill),
                Some(if focused { "#ffffff" } else { HAIRLINE }),
                (size / 2) as f32,
                0,
                0,
            )
            .frame(Some(size), Some(size)),
        ]),
    )
    .frame(Some(size), Some(size))
}

/// The bottom round button: a white 56px circular chip with a bold blue note.
pub(super) fn music_round_button(state: &CcState) -> View {
    let id = "music";
    let focused = state.focused() == id;
    actionable(
        "cc.music.play",
        "Music",
        surface(
            vec![Center(vec![View::Svg {
                source: music_glyph("#ffffff", 60),
                width: 60,
                height: 60,
                fit: ame_ui::view::ImageFit::Contain,
                primary: None,
                secondary: None,
            }])],
            Some(ART),
            Some(if focused { "#ffffff" } else { HAIRLINE }),
            (ROUND_SIZE / 2) as f32,
            0,
            0,
        )
        .frame(Some(ROUND_SIZE), Some(ROUND_SIZE)),
    )
    .frame(Some(ROUND_SIZE), Some(ROUND_SIZE))
}

/// The large rounded media square: artwork, status label and transport row.
pub(super) fn media_tile(state: &CcState) -> View {
    let focused = state.focused() == "media";
    // Reference reproduction: the album-art slot is a plain grey rounded
    // square with NO glyph inside. The earlier music note was invented and
    // does not appear in the user's macOS screenshot.
    let art = surface(vec![], Some(ART), None, 14.0, 0, 0).frame(Some(84), Some(84));

    let transport = stack(
        StackAxis::Horizontal,
        18,
        vec![
            transport_button("cc.media.prev", "Previous", skip_back_glyph(MUTED, 22), 24),
            transport_button(
                "cc.media.play",
                "Play or pause",
                if state.playing {
                    pause_glyph("#ffffff", 34)
                } else {
                    play_glyph("#ffffff", 34)
                },
                36,
            ),
            transport_button("cc.media.next", "Next", skip_forward_glyph(MUTED, 22), 24),
        ],
    );

    let content = stack(
        StackAxis::Vertical,
        10,
        vec![
            art,
            bold("再生停止中", 15),
            transport.align(CrossAlignment::Center),
        ],
    );

    surface(
        vec![content],
        Some(MEDIA_GLASS),
        Some(if focused { "#ffffff" } else { HAIRLINE }),
        TILE_RADIUS,
        14,
        14,
    )
    .frame(None, Some(MEDIA_H))
    .grow(1)
}

pub(super) fn transport_button(
    id: &'static str,
    label: &str,
    source: String,
    icon_size: u32,
) -> View {
    actionable(
        id,
        label,
        Center(vec![View::Svg {
            source,
            width: icon_size,
            height: icon_size,
            fit: ame_ui::view::ImageFit::Contain,
            primary: None,
            secondary: None,
        }]),
    )
    .frame(Some(40), Some(40))
    .align(CrossAlignment::Center)
}
