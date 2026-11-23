//! Pixel tokens for the macOS Control Center recreation.
//!
//! Every number here comes from a pixel analysis of the 620x1082 reference
//! screenshot (see the task brief): #161616 canvas, #303030 pill interiors,
//! #434343 media tile, pure-white chips, #2F6EED blue glyphs, #5E5CE6 moon,
//! #EAEAEA hairlines and a white slider fill. No orange appears anywhere.
//!
//! Some tokens are consumed by the offscreen measurement pins rather than by
//! the runtime view, so the whole token module is intentionally `dead_code`
//! clean from the example crate's point of view.
#![allow(dead_code)]

use ame_ui::Theme;
use vello::peniko::Color;

// ---------------------------------------------------------------------------
// Canvas / panel geometry (reference screenshot is 620x1082).
// ---------------------------------------------------------------------------
pub const CANVAS_W: u32 = 620;
pub const CANVAS_H: u32 = 1082;
// Horizontal geometry derived from the reference PNG by pixel measurement:
// panel fills the full 620px canvas, left pills start at x=15 and end at 288
// (273px wide), the right column starts at 319 and is ~286px wide. Earlier
// values (panel 600 inset by 10, pad 20, pill 285) left the right column only
// 243px — visibly narrower than the reference, which the user flagged as
// "widths don't line up". These constants make every row share the same edges.
pub const PANEL_X: u32 = 0;
pub const PANEL_Y: u32 = 11;
pub const PANEL_W: u32 = 620;
// Reference panel fills the canvas vertically (y~0..1082). The old 1000px
// panel centred with a 41px offset pushed every row ~31px below the reference.
pub const PANEL_H: u32 = CANVAS_H;
pub const PANEL_PAD: u32 = 15;
// Reference inner content spans x=15..556 = 541px: 273px left pill + 31px gap
// + 237px right column. INNER_W=590 (an earlier over-widening) pushed the
// right column to x=605, 47px past the reference — the "widths don't line up"
// the user flagged. 541 makes every row's right edge land on 556.
pub const INNER_W: u32 = 541;
// The focus pill in row C is narrower than the left pills in the reference:
// x=319..556 = 237px, i.e. INNER_W - PILL_W - GAP. Using `.grow(1)` there made
// the outer ButtonView fill 237px while its inner tile stayed 273px, leaving a
// dark halo from the mismatched surfaces.
pub const FOCUS_W: u32 = INNER_W - PILL_W - GAP;
pub const PILL_X: u32 = PANEL_X + PANEL_PAD; // 15
pub const ROW_H: u32 = 130;
// Reference: Wi-Fi and Bluetooth pills stack in the LEFT column (centres
// 152px apart), while the media tile occupies the RIGHT column spanning both
// pill rows (y~22..297 = 275px). So the first block's height is two pill rows
// plus one gap; the two pills live inside a left-hand VStack, not two global
// rows. GAP=22 gives the reference 152px centre pitch.
pub const GAP: u32 = 22;
pub const MEDIA_H: u32 = ROW_H * 2 + GAP;
pub const PILL_W: u32 = 273;
pub const CHIP_SIZE: u32 = 66;
pub const GLYPH_SIZE: u32 = 30;
pub const ROUND_SIZE: u32 = 110;

pub const ROW_A_Y: u32 = PANEL_Y + PANEL_PAD; // 131
pub const ROW_B_Y: u32 = ROW_A_Y + MEDIA_H + GAP; // 361
pub const ROW_C_Y: u32 = ROW_B_Y + ROW_H + GAP; // 481
pub const ROW_D_Y: u32 = ROW_C_Y + ROW_H + GAP; // 601
pub const ROW_E_Y: u32 = ROW_D_Y + ROW_H + GAP; // 721
pub const ROW_F_Y: u32 = ROW_E_Y + ROW_H + GAP; // 841

/// Chip is vertically centred inside a pill row.
pub const fn chip_y(row_y: u32) -> u32 {
    row_y + (ROW_H - CHIP_SIZE) / 2
}

// ---------------------------------------------------------------------------
// Palette. Measured, not guessed.
// ---------------------------------------------------------------------------
/// Canvas / panel backdrop behind every tile.
pub const BG: &str = "#161616";
/// Medium-dark grey pill interior (NOT near-black).
pub const PILL: &str = "#303030";
/// Large media tile interior.
pub const MEDIA: &str = "#434343";
/// Pure white icon chip.
pub const CHIP: &str = "#ffffff";
/// Dominant blue glyph pigment measured inside the chips.
pub const BLUE: &str = "#2F6EED";
/// Secondary lavender highlight that also appears in the reference glyphs.
pub const BLUE_LIGHT: &str = "#707CF7";
/// Focus / Do Not Disturb crescent.
pub const PURPLE: &str = "#5E5CE6";
/// Bright ~1px outline around every tile.
pub const HAIRLINE: &str = "#eaeaea";
/// Softer outline used on the outer frosted panel.
pub const PANEL_LINE: &str = "#ffffff2e";
/// White-ish filled slider track.
pub const TRACK_FILL: &str = "#f5f5f5";
/// Unfilled slider track.
pub const TRACK_BG: &str = "#5b5b5b";
/// Primary label / slider end icon.
pub const INK: &str = "#f7f7f7";
/// Two-line subtitle under a pill title.
pub const SUBTLE: &str = "#a8a8a8";
/// Transport controls in the media tile are deliberately muted.
pub const MUTED: &str = "#c9c9c9";
/// Album-art placeholder (a shade lighter than the media tile).
pub const ART: &str = "#585858";
/// Album-art placeholder glyph.
pub const ART_GLYPH: &str = "#8b8b8b";

/// 8-digit alpha glass fill for the outer frosted panel. The painted blobs
/// behind it stay perceptible (real source-over alpha, not a recolour).
pub const PANEL_GLASS: &str = "#161616cc";
/// 8-digit alpha fill for tiles: keeps the frosted backdrop readable while the
/// base colour remains the measured #303030 at ~92% opacity.
pub const PILL_GLASS: &str = "#303030eb";
pub const MEDIA_GLASS: &str = "#434343eb";

// ---------------------------------------------------------------------------
// Theme
// ---------------------------------------------------------------------------
/// Dark semantic theme with the measured Control Center tokens. Typography is
/// lifted so the Japanese labels stay legible at the reference scale.
pub fn app_theme() -> Theme {
    let mut theme = Theme::dark();
    theme.background = Color::from_rgb8(22, 22, 22);
    theme.surface = Color::from_rgb8(48, 48, 48);
    theme.surface_border = Color::from_rgb8(234, 234, 234);
    theme.text = Color::from_rgb8(247, 247, 247);
    theme.secondary_text = Color::from_rgb8(168, 168, 168);
    theme.placeholder_text = Color::from_rgb8(140, 140, 140);
    theme.accent = Color::from_rgb8(47, 110, 237);
    theme.accent_hover = Color::from_rgb8(112, 124, 247);
    theme.accent_pressed = Color::from_rgb8(40, 94, 210);
    theme.focus_ring = Color::from_rgb8(255, 255, 255);
    theme.body_font_size = 15.0;
    theme.title_font_size = 15.0;
    theme.caption_font_size = 12.0;
    theme.panel_radius = 28.0;
    theme.control_radius = 20.0;
    theme.panel_padding_x = 10.0;
    theme.panel_padding_y = 20.0;
    theme
}

// ---------------------------------------------------------------------------
// Inline SVG glyphs. 24x24 grid, deliberately heavy strokes and flat pigment
// so the chips read as bold and centred instead of thin/grey. Every helper is
// size-parameterised so slider end icons can stay small while chip glyphs are
// a full 26px inside a 56px white circle.
// ---------------------------------------------------------------------------
fn svg_at(body: &str, color: &str, width: f32, size: u32) -> String {
    format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{size}' height='{size}' viewBox='0 0 24 24'><g fill='none' stroke='{color}' stroke-width='{width}' stroke-linecap='round' stroke-linejoin='round'>{body}</g></svg>"
    )
}

fn filled_at(body: &str, color: &str, size: u32) -> String {
    format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{size}' height='{size}' viewBox='0 0 24 24'><g stroke='none' fill='{color}'>{body}</g></svg>"
    )
}

pub fn wifi_glyph() -> String {
    svg_at(
        "<path d='M2.2 8.3a14.4 14.4 0 0 1 19.6 0'/>
         <path d='M5.8 12.1a9.2 9.2 0 0 1 12.4 0'/>
         <path d='M9.2 15.8a4.3 4.3 0 0 1 5.6 0'/>
         <circle cx='12' cy='19.4' r='1.35' fill='#2F6EED' stroke='none'/>",
        BLUE,
        2.9,
        GLYPH_SIZE,
    )
}

pub fn bluetooth_glyph() -> String {
    svg_at("<path d='M7.2 7.1 16.8 17 12 21V3l4.8 4L7.2 17'/>", BLUE, 2.7, GLYPH_SIZE)
}

pub fn airdrop_glyph() -> String {
    svg_at(
        "<circle cx='12' cy='12' r='2.1' fill='#2F6EED' stroke='none'/>
         <path d='M7.7 7.7a6.1 6.1 0 0 0 0 8.6M16.3 7.7a6.1 6.1 0 0 1 0 8.6'/>
         <path d='M4.7 4.7a10.3 10.3 0 0 0 0 14.6M19.3 4.7a10.3 10.3 0 0 1 0 14.6'/>",
        BLUE,
        2.6,
        GLYPH_SIZE,
    )
}

pub fn moon_glyph() -> String {
    filled_at(
        "<path d='M20.4 14.9A8.7 8.7 0 0 1 9.1 3.6a8.8 8.8 0 1 0 11.3 11.3z'/>
         <circle cx='18.4' cy='5.8' r='1.15'/>",
        PURPLE,
        GLYPH_SIZE,
    )
}

pub fn sun_glyph(size: u32) -> String {
    // Reference brightness icons: a small filled core, eight short rays and a
    // faint outer halo — denser than the old thin 8-ray outline.
    format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{size}' height='{size}' viewBox='0 0 24 24'>\
<g fill='none' stroke='#f7f7f7' stroke-width='2.1' stroke-linecap='round'>\
<circle cx='12' cy='12' r='3.4' fill='#f7f7f7' stroke='none'/>\
<path d='M12 2.2v3M12 18.8v3M2.2 12h3M18.8 12h3M5.1 5.1l2.1 2.1M16.8 16.8l2.1 2.1M18.9 5.1l-2.1 2.1M7.2 16.8l-2.1 2.1'/>\
</g></svg>"
    )
}

/// macOS appearance toggle: a filled black disc with a white crescent cut out
/// of its left side, painted inside the white chip by the caller.
pub fn contrast_glyph() -> String {
    // macOS appearance toggle: a black disc with a broad white crescent on
    // its LEFT half. The crescent is a full half-disc (not a thin sliver), so
    // it reads clearly at a glance like the reference screenshot.
    format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{GLYPH_SIZE}' height='{GLYPH_SIZE}' viewBox='0 0 24 24'>\
<circle cx='12' cy='12' r='9.4' fill='#0b0b0d' stroke='none'/>\
<path d='M12 2.9a9.1 9.1 0 1 0 0 18.2V2.9z' fill='#ffffff' stroke='none'/>\
</svg>"
    )
}

/// Wallet/card tile: a white rounded card with a grey magnetic stripe, shown
/// inside the muted round button in the focus row.
pub fn card_glyph() -> String {
    format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{GLYPH_SIZE}' height='{GLYPH_SIZE}' viewBox='0 0 24 24'>\
<rect x='3.4' y='6.2' width='17.2' height='11.6' rx='2.6' fill='#f4f4f5' stroke='none'/>\
<rect x='3.4' y='8.6' width='17.2' height='2.6' fill='#7d7d82' stroke='none'/>\
<rect x='6.2' y='13.6' width='5.2' height='1.8' rx='0.9' fill='#a1a1a6' stroke='none'/>\
</svg>"
    )
}

/// Moon crescent used by the focus pill, with the two small stars from the
/// reference artwork.
pub fn moon_stars_glyph() -> String {
    format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{GLYPH_SIZE}' height='{GLYPH_SIZE}' viewBox='0 0 24 24'>\
<path d='M20.6 15.2A8.9 8.9 0 0 1 8.8 3.4a8.9 8.9 0 1 0 11.8 11.8z' fill='#5E5CE6' stroke='none'/>\
<circle cx='18.6' cy='5.4' r='1.15' fill='#5E5CE6' stroke='none'/>\
<circle cx='15.3' cy='3.6' r='0.7' fill='#5E5CE6' stroke='none'/>\
</svg>"
    )
}

pub fn speaker_glyph(size: u32) -> String {
    filled_at(
        "<path d='M3.6 9.1h3.7L12.7 5v14l-5.4-4.1H3.6z'/>
         <path d='M15.3 8.7a4.5 4.5 0 0 1 0 6.6M18 5.8a8.3 8.3 0 0 1 0 12.4' fill='none' stroke='#f7f7f7' stroke-width='2.1' stroke-linecap='round'/>",
        INK,
        size,
    )
}

pub fn music_glyph(color: &str, size: u32) -> String {
    format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{size}' height='{size}' viewBox='0 0 24 24'><g fill='none' stroke='{color}' stroke-width='2.7' stroke-linecap='round' stroke-linejoin='round'><path d='M9.2 17.6V5.1l10.4-1.9v12.4'/><path d='M6.1 15.1a3 3 0 1 0 3.1 3v-3'/><path d='M16.5 13.6a3 3 0 1 0 3.1 3v-3'/></g></svg>"
    )
}

pub fn play_glyph(color: &str, size: u32) -> String {
    filled_at("<path d='M7.5 4.6 19.4 12 7.5 19.4z'/>", color, size)
}

pub fn pause_glyph(color: &str, size: u32) -> String {
    filled_at(
        "<rect x='6.2' y='4.8' width='4.2' height='14.4' rx='1.1'/><rect x='13.6' y='4.8' width='4.2' height='14.4' rx='1.1'/>",
        color,
        size,
    )
}

pub fn skip_back_glyph(color: &str, size: u32) -> String {
    filled_at("<path d='M18.6 5.1v13.8L8.4 12zM5.1 4.6h2.6v14.8H5.1z'/>", color, size)
}

pub fn skip_forward_glyph(color: &str, size: u32) -> String {
    filled_at("<path d='M5.4 5.1v13.8L15.6 12zM16.3 4.6h2.6v14.8h-2.6z'/>", color, size)
}

pub fn list_glyph(color: &str, size: u32) -> String {
    svg_at(
        "<circle cx='5' cy='6' r='1.5' fill='#eaeaea' stroke='none'/>
         <circle cx='5' cy='12' r='1.5' fill='#eaeaea' stroke='none'/>
         <circle cx='5' cy='18' r='1.5' fill='#eaeaea' stroke='none'/>
         <path d='M9.5 6h10M9.5 12h10M9.5 18h10'/>",
        color,
        2.3,
        size,
    )
}

pub fn copy_glyph(color: &str, size: u32) -> String {
    svg_at(
        "<rect x='9.2' y='9.2' width='10.6' height='10.6' rx='2.2'/>
         <path d='M15.4 6.3V5.2A2.2 2.2 0 0 0 13.2 3H5.2A2.2 2.2 0 0 0 3 5.2v8A2.2 2.2 0 0 0 5.2 15.4h1.1'/>",
        color,
        2.2,
        size,
    )
}

pub fn airplay_glyph(color: &str, size: u32) -> String {
    svg_at(
        "<path d='M5.4 15.4H4.2a2 2 0 0 1-2-2V5.2a2 2 0 0 1 2-2h15.6a2 2 0 0 1 2 2v8.2a2 2 0 0 1-2 2h-1.2'/>
         <path d='m12 13 5 6H7z' fill='#f7f7f7' stroke='none'/>",
        color,
        2.1,
        size,
    )
}
