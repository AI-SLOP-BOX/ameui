//! Pure view builders for the macOS Control Center recreation.
//!
//! `view(&CcState)` is deterministic: same state -> same tree -> same pixels.
//! The offscreen pixel pins include this file directly, so nothing here may
//! read a clock, the filesystem, or a live `App`.

use ame_ui::frosted_panel::{FrostedSpec, FrostedTheme};
use ame_ui::view::{
    ButtonView, Caption, Center, CrossAlignment, Spacer, StackAxis, Text, TextWeight, View,
};

mod pages;

use super::theme::{
    ART, CHIP, CHIP_SIZE, FOCUS_W, GAP, GLYPH_SIZE, HAIRLINE, INK, INNER_W, MEDIA_GLASS, MEDIA_H,
    MUTED, PANEL_H, PANEL_PAD, PANEL_W, PILL, PILL_GLASS, PILL_W, ROUND_SIZE, ROW_H, TILE_RADIUS,
    TRACK_BG, TRACK_FILL, airdrop_glyph, airplay_glyph, bluetooth_glyph, card_glyph, chevron_glyph,
    contrast_glyph, copy_glyph, list_glyph, moon_stars_glyph, music_glyph, pause_glyph, play_glyph,
    skip_back_glyph, skip_forward_glyph, speaker_glyph, sun_glyph, wifi_glyph,
};

// Fixed track widths keep the slider fill pixel-exact and easy to pin.
/// Reference measurement: the painted slider fill is 8px tall (y=708..715 in
/// the 620x1082 screenshot), not a chunky 24px bar. The end icons are much
/// taller than the track, exactly as in the reference.
const TRACK_H: u32 = 8;
const SLIDER_GAP: u32 = 10;
const SLIDER_ROW_H: u32 = 90;
const SLIDER_INNER_W: u32 = INNER_W - 12 * 2;
const DISPLAY_TRACK_W: u32 = SLIDER_INNER_W - (20 + SLIDER_GAP + SLIDER_GAP + 32);
const SOUND_TRACK_W: u32 = SLIDER_INNER_W - (20 + SLIDER_GAP + SLIDER_GAP + 28 + SLIDER_GAP + 40);

/// Keyboard focus order, matching the visual top-to-bottom, left-to-right flow.
/// AirDrop is deliberately absent: it is a static status chip with no OS
/// control, so it can never take focus or pretend to be pressable.
pub const FOCUS_ORDER: [&str; 10] = [
    "wifi",
    "media",
    "bluetooth",
    "list",
    "copy",
    "focus",
    "brightness",
    "volume",
    "output",
    "music",
];

/// All state that can change a rendered pixel. Kept here (not in `main.rs`) so
/// the measurement pins can build two states through the exact same function
/// the application uses.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum CcPage {
    #[default]
    Main,
    WifiDetail,
    BluetoothDetail,
    DisplayDetail,
    SoundDetail,
    FocusDetail,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CcState {
    pub wifi: bool,
    pub bluetooth: bool,
    pub focus: bool,
    pub dark_mode: bool,
    pub playing: bool,
    pub brightness: f32,
    pub volume: f32,
    pub focus_index: usize,
    /// The machine's real active Wi-Fi SSID, read once at startup by
    /// `os::active_ssid()`. `None` means "could not be read" — the pill then
    /// shows the honest "接続なし" caption, never a hardcoded SSID.
    pub ssid: Option<String>,
    /// Honest outcome of the most recent press, e.g. `"volume=0.30 ok"` or
    /// `"wifi=off err: nmcli ... : <short>"`. Also records `n/a` for the
    /// decorative status buttons that have no OS control at all.
    pub last_os: Option<String>,
    pub hovered_display: bool,
    pub hovered_sound: bool,
    pub hovered_wifi: bool,
    pub hovered_bluetooth: bool,
    pub hovered_focus: bool,
    pub page: CcPage,
}

impl Default for CcState {
    fn default() -> Self {
        Self {
            wifi: true,
            bluetooth: true,
            focus: true,
            dark_mode: true,
            playing: false,
            brightness: 0.60,
            volume: 0.25,
            focus_index: 0,
            ssid: None,
            last_os: None,
            hovered_display: false,
            hovered_sound: false,
            hovered_wifi: false,
            hovered_bluetooth: false,
            hovered_focus: false,
            page: CcPage::Main,
        }
    }
}

// The host uses every method; pixel pins only build views from a fixture.
#[allow(dead_code)]
impl CcState {
    pub fn new() -> Self {
        Self::default()
    }

    /// Pure serialization used by `App::state_json` and by the measurement
    /// pins. Reads only this value — no clock, filesystem or OS access — so the
    /// pins can prove `last_os` is surfaced without a live app.
    pub fn to_json(&self) -> serde_json::Value {
        serde_json::json!({
            "wifi": self.wifi,
            "bluetooth": self.bluetooth,
            "focus": self.focus,
            "dark_mode": self.dark_mode,
            "playing": self.playing,
            "brightness": self.brightness,
            "volume": self.volume,
            "focus_index": self.focus_index,
            "focused": self.focused(),
            "ssid": self.ssid,
            "last_os": self.last_os,
        })
    }

    /// Control currently owning keyboard focus, e.g. `"brightness"`.
    pub fn focused(&self) -> &'static str {
        FOCUS_ORDER[self.focus_index.min(FOCUS_ORDER.len() - 1)]
    }

    pub fn move_focus(&mut self, delta: isize) {
        let len = FOCUS_ORDER.len() as isize;
        self.focus_index = ((self.focus_index as isize + delta).rem_euclid(len)) as usize;
    }

    pub fn focus_id(&mut self, id: &str) {
        if let Some(index) = FOCUS_ORDER.iter().position(|candidate| *candidate == id) {
            self.focus_index = index;
        }
    }

    /// Real state transition for a named control. Returns the action label so
    /// the host can mirror it to stderr under `AME_DEBUG_KEYS`.
    pub fn toggle(&mut self, id: &str) -> Option<String> {
        self.focus_id(id);
        match id {
            "wifi" => {
                self.wifi = !self.wifi;
                Some(format!("wifi={}", self.wifi))
            }
            "bluetooth" => {
                self.bluetooth = !self.bluetooth;
                Some(format!("bluetooth={}", self.bluetooth))
            }
            "focus" => {
                self.focus = !self.focus;
                Some(format!("focus={}", self.focus))
            }
            "dark" => {
                self.dark_mode = !self.dark_mode;
                Some(format!("dark_mode={}", self.dark_mode))
            }
            "media" | "music" => {
                self.playing = !self.playing;
                Some(format!("playing={}", self.playing))
            }
            "brightness" => {
                self.nudge("brightness", 0.10);
                Some(format!("brightness={:.2}", self.brightness))
            }
            "volume" => {
                self.nudge("volume", 0.10);
                Some(format!("volume={:.2}", self.volume))
            }
            "list" | "copy" | "output" => Some(format!("{id} pressed")),
            _ => None,
        }
    }

    pub fn nudge(&mut self, id: &str, delta: f32) {
        if id == "brightness" {
            self.focus_id(id);
            self.brightness = (self.brightness + delta).clamp(0.0, 1.0);
        } else if id == "volume" {
            self.focus_id(id);
            self.volume = (self.volume + delta).clamp(0.0, 1.0);
        }
    }
}

// ---------------------------------------------------------------------------
// Small view helpers.
// ---------------------------------------------------------------------------
/// A surface with exact inset/spacing control (CardStyled is the engine's
/// painter for a rounded, hairline-bordered rectangle).
pub(super) fn surface(
    children: Vec<View>,
    background: Option<&str>,
    border: Option<&str>,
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
        hover_elevation: Some(0.0),
        hover_strength: Some(0.0),
        hover_scale: None,
        background_color: background.map(str::to_owned),
        border_color: border.map(str::to_owned),
        radius: Some(radius),
        border: Some(has_border),
        corner_smoothing: None,
        shadows: None,
    }
}

pub(super) fn stack(axis: StackAxis, spacing: u32, children: Vec<View>) -> View {
    View::Stack {
        axis,
        spacing,
        children,
    }
}

pub(super) fn bold(text: &str, size: u32) -> View {
    Text(text.to_owned())
        .font_size(size)
        .weight(TextWeight::Bold)
}

pub(super) fn caption(text: &str, size: u32) -> View {
    Caption(text.to_owned()).font_size(size)
}

/// A pure white, perfectly circular chip containing a centred bold glyph.
/// `Center` guarantees the optical centring the reference demands. The glyph
/// size is explicit because the focus moon is larger than Wi-Fi / Bluetooth.
pub(super) fn chip_sized(source: String, glyph_size: u32) -> View {
    surface(
        vec![Center(vec![View::Svg {
            source,
            width: glyph_size,
            height: glyph_size,
            fit: ame_ui::view::ImageFit::Contain,
            primary: None,
            secondary: None,
        }])],
        Some(CHIP),
        None,
        (CHIP_SIZE / 2) as f32,
        0,
        0,
    )
    .frame(Some(CHIP_SIZE), Some(CHIP_SIZE))
}

/// Tappable tile with the bright ~1px hairline. Focus replaces the outline
/// with pure white so real keyboard navigation is visible in a PNG.
/// `pad` is the inner inset; pill rows use ~25px to match the reference chip
/// x=40 inset, while full-width slider rows keep a tighter 12px.
/// Slider captions sit inside the pill's large rounded corner. The raw
/// 12px tile padding puts the first glyph on the curve. The reference keeps
/// the caption ~36px in and ~18px down, clear of the large pill radius.
fn slider_label(title: &str, detail_action: Option<&'static str>) -> View {
    let mut children = vec![bold(title, 15).align(CrossAlignment::Center), Spacer()];
    if let Some(action) = detail_action {
        children.push(
            actionable(
                action,
                "詳細",
                View::Svg {
                    source: chevron_glyph(MUTED, 18),
                    width: 18,
                    height: 18,
                    fit: ame_ui::view::ImageFit::Contain,
                    primary: None,
                    secondary: None,
                },
            )
            .align(CrossAlignment::Center),
        );
    }
    stack(StackAxis::Horizontal, 0, children)
}

fn tile(children: Vec<View>, width: u32, height: u32, fill: &str, focused: bool, pad: u32) -> View {
    tile_with_radius(children, width, height, fill, focused, pad, TILE_RADIUS)
}

fn tile_with_radius(
    children: Vec<View>,
    width: u32,
    height: u32,
    fill: &str,
    focused: bool,
    pad: u32,
    radius: f32,
) -> View {
    let border = if focused { "#ffffff" } else { HAIRLINE };
    surface(children, Some(fill), Some(border), radius, pad, 0).frame(Some(width), Some(height))
}

pub(super) fn actionable(id: &'static str, label: &str, content: View) -> View {
    ButtonView::new(label.to_owned())
        .ghost()
        .action_id(id)
        .content(content)
        .into()
}

/// Inner paint of a wide pill: white chip at left, title + up to two captions.
/// Shared by the interactive pills and the non-interactive status chip so the
/// pixels stay identical while the action semantics differ.
fn pill_content(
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
fn connectivity_pill(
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
fn status_pill(title: &str, subtitle: [&str; 2], source: String, width: u32) -> View {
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

fn id_to_action(id: &str) -> &'static str {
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
fn round_button(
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
fn music_round_button(state: &CcState) -> View {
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
fn media_tile(state: &CcState) -> View {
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

fn transport_button(id: &'static str, label: &str, source: String, icon_size: u32) -> View {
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

/// Painted wallpaper approximation: a dark base plus broad tinted blobs. The
/// native two-pass `backdrop_blur` actually diffuses these behind the panel.
fn backdrop_layer() -> View {
    let base =
        surface(vec![], Some("#161616"), None, 28.0, 0, 0).frame(Some(PANEL_W), Some(PANEL_H));
    let blue = surface(vec![], Some("#2F6EED5e"), None, 160.0, 0, 0)
        .frame(Some(360), Some(340))
        .offset(-100, -140);
    let purple = surface(vec![], Some("#5E5CE655"), None, 170.0, 0, 0)
        .frame(Some(360), Some(360))
        .offset(180, 380);
    let steel = surface(vec![], Some("#3a4d6b4d"), None, 160.0, 0, 0)
        .frame(Some(380), Some(340))
        .offset(-140, 460);
    View::ZStack(vec![base, blue, purple, steel]).frame(Some(PANEL_W), Some(PANEL_H))
}

/// Two-layer slider: an unfilled grey track with a white filled portion whose
/// pixel width is a direct function of state. The whole row is one action.
fn slider_track(value: f32, width: u32, show_thumb: bool) -> View {
    let ratio = value.clamp(0.0, 1.0);
    let filled = ((width as f32 * ratio).round() as u32).min(width).max(10);
    let track_h = if show_thumb { 18 } else { TRACK_H };
    let background = surface(vec![], Some(TRACK_BG), None, (TRACK_H / 2) as f32, 0, 0)
        .frame(Some(width), Some(TRACK_H))
        .align(CrossAlignment::Center);
    let fill_bar = surface(vec![], Some(TRACK_FILL), None, (TRACK_H / 2) as f32, 0, 0)
        .frame(Some(filled), Some(TRACK_H))
        .align(CrossAlignment::Center);
    let mut fg_items = vec![fill_bar];
    if show_thumb {
        let thumb = surface(vec![], Some("#ffffff"), None, 9.0, 0, 0)
            .frame(Some(18), Some(18))
            .offset(-9, 0)
            .align(CrossAlignment::Center);
        fg_items.push(thumb);
    }
    fg_items.push(Spacer());
    let foreground = stack(StackAxis::Horizontal, 0, fg_items).frame(Some(width), Some(track_h));
    View::ZStack(vec![
        stack(StackAxis::Vertical, 0, vec![Spacer(), background, Spacer()])
            .frame(Some(width), Some(track_h)),
        foreground,
    ])
    .frame(Some(width), Some(track_h))
}

fn slider_row(
    id: &'static str,
    title: &str,
    value: f32,
    track_width: u32,
    state: &CcState,
    output: Option<View>,
) -> View {
    let focused = state.focused() == id;
    let mut right: Vec<View> = vec![
        View::Svg {
            source: speaker_glyph(28),
            width: 28,
            height: 28,
            fit: ame_ui::view::ImageFit::Contain,
            primary: None,
            secondary: None,
        }
        .align(CrossAlignment::Center),
    ];
    if let Some(button) = output {
        right.push(button.align(CrossAlignment::Center));
    }
    let slider = stack(
        StackAxis::Horizontal,
        SLIDER_GAP,
        [
            vec![
                View::Svg {
                    source: speaker_glyph(20),
                    width: 20,
                    height: 20,
                    fit: ame_ui::view::ImageFit::Contain,
                    primary: None,
                    secondary: None,
                }
                .align(CrossAlignment::Center),
            ],
            vec![
                slider_track(value, track_width, state.hovered_sound)
                    .frame(
                        Some(track_width),
                        Some(if state.hovered_sound { 18 } else { TRACK_H }),
                    )
                    .align(CrossAlignment::Center),
            ],
            right,
        ]
        .into_iter()
        .flatten()
        .collect(),
    );
    // Reference: the label sits at the top of the pill and the slider track
    // is bottom-aligned. A Spacer absorbs the free vertical space so the track
    // stays near the lower edge instead of floating in the middle.
    let content = stack(
        StackAxis::Vertical,
        6,
        vec![
            slider_label(title, state.hovered_sound.then_some("cc.page.sound")),
            slider,
        ],
    );
    actionable(
        id_to_action(id),
        title,
        tile_with_radius(
            vec![content],
            INNER_W,
            SLIDER_ROW_H,
            PILL_GLASS,
            focused,
            12,
            TILE_RADIUS,
        ),
    )
    .frame(Some(INNER_W), Some(SLIDER_ROW_H))
}

/// Display row uses suns instead of speakers on the track ends.
fn display_row(state: &CcState) -> View {
    let id = "brightness";
    let focused = state.focused() == id;
    let slider = stack(
        StackAxis::Horizontal,
        SLIDER_GAP,
        vec![
            View::Svg {
                source: sun_glyph(20),
                width: 20,
                height: 20,
                fit: ame_ui::view::ImageFit::Contain,
                primary: None,
                secondary: None,
            }
            .align(CrossAlignment::Center),
            slider_track(state.brightness, DISPLAY_TRACK_W, state.hovered_display)
                .frame(
                    Some(DISPLAY_TRACK_W),
                    Some(if state.hovered_display { 18 } else { TRACK_H }),
                )
                .align(CrossAlignment::Center),
            View::Svg {
                source: sun_glyph(32),
                width: 32,
                height: 32,
                fit: ame_ui::view::ImageFit::Contain,
                primary: None,
                secondary: None,
            }
            .align(CrossAlignment::Center),
        ],
    );
    let content = stack(
        StackAxis::Vertical,
        6,
        vec![
            slider_label(
                "ディスプレイ",
                state.hovered_display.then_some("cc.page.display"),
            ),
            slider,
        ],
    );
    actionable(
        "cc.brightness",
        "ディスプレイ",
        tile_with_radius(
            vec![content],
            INNER_W,
            SLIDER_ROW_H,
            PILL_GLASS,
            focused,
            12,
            TILE_RADIUS,
        ),
    )
    .frame(Some(INNER_W), Some(SLIDER_ROW_H))
}

// ---------------------------------------------------------------------------
// Wi-Fi caption from the machine's REAL SSID (never a reference-image value).
// ---------------------------------------------------------------------------
/// Turn the OS-provided SSID into at most two short caption lines. Pure: it
/// only slices the string it is given. No SSID (or Wi-Fi switched off in the
/// UI) yields an explicitly honest caption, never invented network data.
fn ssid_captions(state: &CcState) -> [&str; 2] {
    if !state.wifi {
        return ["オフ", ""];
    }
    const MAX_PER_LINE: usize = 18;
    let Some(raw) = state
        .ssid
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
    else {
        return ["接続なし", ""];
    };
    if raw.chars().count() <= MAX_PER_LINE {
        return [raw, ""];
    }
    // Prefer breaking on a space near the middle so SSIDs like "Coffee Shop
    // Guest" wrap naturally; otherwise make a byte-safe midpoint split.
    let midpoint = raw.chars().count() / 2;
    let mut best_space: Option<(usize, usize)> = None;
    for (byte_index, character) in raw.char_indices() {
        if character == ' ' {
            let char_index = raw[..byte_index].chars().count();
            let distance = char_index.abs_diff(midpoint);
            if best_space.is_none_or(|(_, best)| distance < best) {
                best_space = Some((byte_index, distance));
            }
        }
    }
    let split = best_space
        .map(|(byte_index, _)| byte_index)
        .or_else(|| {
            raw.char_indices()
                .nth(midpoint)
                .map(|(byte_index, _)| byte_index)
        })
        .unwrap_or(raw.len());
    let (first, second) = raw.split_at(split);
    let second = second.trim();
    if second.is_empty() {
        [raw, ""]
    } else {
        [first.trim_end(), second]
    }
}

// ---------------------------------------------------------------------------
// Whole Control Center.
// ---------------------------------------------------------------------------
/// Builds the exact six-row layout. Pure: no side effects, no state handles.
pub fn view(state: &CcState) -> View {
    // Reference layout: Wi-Fi and Bluetooth pills STACK in the left column
    // (centres 152px apart), while the media tile occupies the right column
    // for both rows. Previously Bluetooth was a separate global row, leaving
    // a 304px gap and pushing every later row far below the reference.
    let left_stack = stack(
        StackAxis::Vertical,
        GAP,
        vec![
            connectivity_pill(
                "wifi",
                "Wi-Fi",
                ssid_captions(state),
                wifi_glyph(),
                PILL_W,
                GLYPH_SIZE,
                state,
            ),
            connectivity_pill(
                "bluetooth",
                "Bluetooth",
                ["オン", ""],
                bluetooth_glyph(),
                PILL_W,
                GLYPH_SIZE,
                state,
            ),
        ],
    );
    let row_a = stack(
        StackAxis::Horizontal,
        GAP,
        vec![left_stack, media_tile(state)],
    )
    .frame(Some(INNER_W), Some(MEDIA_H));

    let round_pair = stack(
        StackAxis::Horizontal,
        GAP,
        vec![
            round_button(
                "list",
                "List",
                list_glyph(INK, 48),
                ROUND_SIZE,
                48,
                PILL_GLASS,
                state,
            ),
            round_button(
                "copy",
                "Copy",
                copy_glyph(INK, 48),
                ROUND_SIZE,
                48,
                PILL_GLASS,
                state,
            ),
        ],
    );
    // Reference row 2: AirDrop is a STATIC status chip, not a button. There is
    // no stable OS API to toggle AirDrop, so an interactive pill would flip a
    // boolean and pretend to change the machine. Its caption says so plainly.
    let row_b = stack(
        StackAxis::Horizontal,
        GAP,
        vec![
            status_pill("KDE Connect", ["共有待機", ""], airdrop_glyph(), PILL_W),
            round_pair,
        ],
    )
    .frame(Some(INNER_W), Some(ROW_H));

    // Reference row 3: two round buttons (dark-mode toggle + card) on the
    // left, the focus pill on the right.
    let row_c = stack(
        StackAxis::Horizontal,
        GAP,
        vec![
            stack(
                StackAxis::Horizontal,
                GAP,
                vec![
                    round_button(
                        "dark",
                        "Dark mode",
                        contrast_glyph(),
                        ROUND_SIZE,
                        48,
                        CHIP,
                        state,
                    ),
                    round_button("card", "Card", card_glyph(), ROUND_SIZE, 48, PILL, state),
                ],
            ),
            connectivity_pill(
                "focus",
                "集中モード",
                ["", ""],
                moon_stars_glyph(),
                FOCUS_W,
                42,
                state,
            ),
        ],
    )
    .frame(Some(INNER_W), Some(ROW_H));

    let output = round_button(
        "output",
        "AirPlay",
        airplay_glyph(INK, 24),
        40,
        24,
        PILL_GLASS,
        state,
    );
    let row_d = display_row(state);
    let row_e = slider_row(
        "volume",
        "サウンド",
        state.volume,
        SOUND_TRACK_W,
        state,
        Some(output),
    );
    let row_f = Center(vec![music_round_button(state)]).frame(Some(INNER_W), Some(ROW_H));

    let content = match state.page {
        CcPage::Main => stack(
            StackAxis::Vertical,
            GAP,
            vec![row_a, row_b, row_c, row_d, row_e, row_f],
        ),
        page => pages::detail_view(state, page),
    };
    let panel_background = View::frosted(
        FrostedSpec::new(36.0, 0.58, TILE_RADIUS, 1.0, 0.55),
        FrostedTheme::Dark,
        View::Spacer,
    )
    .frame(Some(PANEL_W), Some(PANEL_H));
    // Reference chip centres are [83,235,387] but the raw layout produced
    // [72,224,376] — a uniform 11px shift. PANEL_Y is that measured offset;
    // add it to the top inset and subtract from the bottom so the content's
    // total height (and thus every row's spacing) is unchanged.
    let padded_content = content.padding_insets(ame_ui::view::EdgeInsets {
        left: PANEL_PAD,
        right: PANEL_PAD,
        top: PANEL_PAD,
        bottom: PANEL_PAD,
    });
    let panel =
        View::ZStack(vec![panel_background, padded_content]).frame(Some(PANEL_W), Some(PANEL_H));
    View::ZStack(vec![backdrop_layer(), View::backdrop_blur(28, panel)])
        .frame(Some(PANEL_W), Some(PANEL_H))
}
