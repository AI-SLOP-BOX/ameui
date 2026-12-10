//! Sub-page detail views for the macOS Control Center recreation.

use ame_ui::view::{CrossAlignment, Spacer, StackAxis, Text, TextWeight, View};

use super::super::theme::{
    BLUE, CHIP, CHIP_SIZE, GLYPH_SIZE, HAIRLINE, INK, INNER_W, PILL, PILL_GLASS, PURPLE,
    TILE_RADIUS, TRACK_BG, TRACK_FILL, bluetooth_glyph, moon_stars_glyph, speaker_glyph, sun_glyph,
    wifi_glyph,
};
use super::{CcPage, CcState, actionable, bold, caption, chip_sized, stack, surface};

fn back_chevron_glyph(color: &str, size: u32) -> String {
    format!(
        "<svg xmlns='http://www.w3.org/2000/svg' width='{size}' height='{size}' viewBox='0 0 24 24'>\
<path d='M15.2 5.0 L8.4 12.0 L15.2 19.0' fill='none' stroke='{color}' stroke-width='2.4' stroke-linecap='round' stroke-linejoin='round'/>\
</svg>"
    )
}

fn page_header(title: &str, right: Option<View>) -> View {
    let back = actionable(
        "cc.page.back",
        "戻る",
        surface(
            vec![stack(
                StackAxis::Horizontal,
                4,
                vec![
                    View::Svg {
                        source: back_chevron_glyph(INK, 18),
                        width: 18,
                        height: 18,
                        fit: ame_ui::view::ImageFit::Contain,
                        primary: None,
                        secondary: None,
                    }
                    .align(CrossAlignment::Center),
                    bold("戻る", 14).align(CrossAlignment::Center),
                ],
            )],
            Some(PILL_GLASS),
            Some(HAIRLINE),
            18.0,
            8,
            0,
        ),
    );
    let mut items = vec![
        back.align(CrossAlignment::Center),
        bold(title, 18).align(CrossAlignment::Center),
        Spacer(),
    ];
    if let Some(extra) = right {
        items.push(extra.align(CrossAlignment::Center));
    }
    stack(StackAxis::Horizontal, 12, items).frame(Some(INNER_W), Some(44))
}

fn toggle_badge(id: &'static str, label: &str, active: bool, accent: &str) -> View {
    let bg = if active { accent } else { PILL };
    actionable(
        id,
        label,
        surface(
            vec![bold(if active { "オン" } else { "オフ" }, 13)],
            Some(bg),
            Some(HAIRLINE),
            16.0,
            8,
            0,
        ),
    )
}

fn detail_card(children: Vec<View>) -> View {
    surface(
        children,
        Some(PILL_GLASS),
        Some(HAIRLINE),
        TILE_RADIUS,
        16,
        12,
    )
    .frame(Some(INNER_W), None)
}

fn detail_row(title: &str, subtitle: &str, action_id: Option<&'static str>, active: bool) -> View {
    let row = stack(
        StackAxis::Horizontal,
        12,
        vec![
            stack(
                StackAxis::Vertical,
                2,
                vec![bold(title, 16), caption(subtitle, 12)],
            )
            .align(CrossAlignment::Center),
            Spacer(),
            surface(
                vec![],
                Some(if active { BLUE } else { TRACK_BG }),
                None,
                7.0,
                0,
                0,
            )
            .frame(Some(14), Some(14))
            .align(CrossAlignment::Center),
        ],
    );
    let card =
        surface(vec![row], Some(PILL), Some(HAIRLINE), 22.0, 14, 0).frame(Some(INNER_W - 32), None);
    match action_id {
        Some(id) => actionable(id, title, card),
        None => card,
    }
}

fn detail_slider(id: &'static str, title: &str, value: f32, icon: String) -> View {
    let track_w = INNER_W - 32 - 24 - 12 - 56;
    let ratio = value.clamp(0.0, 1.0);
    let filled = ((track_w as f32 * ratio).round() as u32)
        .min(track_w)
        .max(10);
    let pct = format!("{}%", (ratio * 100.0).round() as u32);
    let bg = surface(vec![], Some(TRACK_BG), None, 5.0, 0, 0).frame(Some(track_w), Some(10));
    let fg = stack(
        StackAxis::Horizontal,
        0,
        vec![
            surface(vec![], Some(TRACK_FILL), None, 5.0, 0, 0).frame(Some(filled), Some(10)),
            Spacer(),
        ],
    )
    .frame(Some(track_w), Some(10));
    let bar = View::ZStack(vec![bg, fg]).frame(Some(track_w), Some(10));

    let body = stack(
        StackAxis::Vertical,
        10,
        vec![
            stack(
                StackAxis::Horizontal,
                8,
                vec![bold(title, 16), Spacer(), bold(&pct, 15)],
            ),
            stack(
                StackAxis::Horizontal,
                12,
                vec![
                    View::Svg {
                        source: icon,
                        width: 24,
                        height: 24,
                        fit: ame_ui::view::ImageFit::Contain,
                        primary: None,
                        secondary: None,
                    }
                    .align(CrossAlignment::Center),
                    bar.align(CrossAlignment::Center),
                ],
            ),
        ],
    );
    actionable(id, title, detail_card(vec![body]))
}

pub fn detail_view(state: &CcState, page: CcPage) -> View {
    let body = match page {
        CcPage::WifiDetail => {
            let ssid = state.ssid.as_deref().unwrap_or("接続なし");
            vec![
                page_header(
                    "Wi-Fi",
                    Some(toggle_badge("cc.toggle.wifi", "Wi-Fi", state.wifi, BLUE)),
                ),
                detail_card(vec![stack(
                    StackAxis::Horizontal,
                    12,
                    vec![
                        chip_sized(wifi_glyph(), GLYPH_SIZE).align(CrossAlignment::Center),
                        stack(
                            StackAxis::Vertical,
                            2,
                            vec![
                                Text(if state.wifi { ssid } else { "Wi-Fi オフ" }.to_owned())
                                    .font_size(17)
                                    .weight(TextWeight::Bold),
                                caption(
                                    if state.wifi {
                                        "現在のネットワーク"
                                    } else {
                                        "タップして有効化"
                                    },
                                    12,
                                ),
                            ],
                        )
                        .align(CrossAlignment::Center),
                    ],
                )]),
                detail_card(vec![
                    bold("コントロール", 14),
                    detail_row(
                        "Wi-Fi を切り替え",
                        "システム設定 (nmcli / networksetup)",
                        Some("cc.toggle.wifi"),
                        state.wifi,
                    ),
                ]),
            ]
        }
        CcPage::BluetoothDetail => vec![
            page_header(
                "Bluetooth",
                Some(toggle_badge(
                    "cc.toggle.bluetooth",
                    "Bluetooth",
                    state.bluetooth,
                    BLUE,
                )),
            ),
            detail_card(vec![stack(
                StackAxis::Horizontal,
                12,
                vec![
                    chip_sized(bluetooth_glyph(), GLYPH_SIZE).align(CrossAlignment::Center),
                    stack(
                        StackAxis::Vertical,
                        2,
                        vec![
                            bold(
                                if state.bluetooth {
                                    "検出可能・オン"
                                } else {
                                    "オフ"
                                },
                                17,
                            ),
                            caption("rfkill / blueutil 連動", 12),
                        ],
                    )
                    .align(CrossAlignment::Center),
                ],
            )]),
            detail_card(vec![
                bold("接続・切り替え", 14),
                detail_row(
                    "Bluetooth 電源",
                    if state.bluetooth {
                        "現在有効"
                    } else {
                        "現在無効"
                    },
                    Some("cc.toggle.bluetooth"),
                    state.bluetooth,
                ),
            ]),
        ],
        CcPage::DisplayDetail => vec![
            page_header("ディスプレイ", None),
            detail_slider("cc.brightness", "明るさ", state.brightness, sun_glyph(24)),
            detail_card(vec![
                bold("設定", 14),
                detail_row(
                    "ダークモード",
                    "システム外観テーマ",
                    Some("cc.dark"),
                    state.dark_mode,
                ),
            ]),
        ],
        CcPage::SoundDetail => vec![
            page_header("サウンド", None),
            detail_slider("cc.volume", "出力音量", state.volume, speaker_glyph(24)),
            detail_card(vec![
                bold("出力先", 14),
                detail_row(
                    "内蔵スピーカー",
                    "デフォルトオーディオ出力",
                    Some("cc.output"),
                    true,
                ),
            ]),
        ],
        CcPage::FocusDetail => vec![
            page_header(
                "集中モード",
                Some(toggle_badge(
                    "cc.toggle.focus",
                    "集中モード",
                    state.focus,
                    PURPLE,
                )),
            ),
            detail_card(vec![stack(
                StackAxis::Horizontal,
                12,
                vec![
                    chip_sized(moon_stars_glyph(), 40).align(CrossAlignment::Center),
                    stack(
                        StackAxis::Vertical,
                        2,
                        vec![
                            bold(
                                if state.focus {
                                    "おやすみモード オン"
                                } else {
                                    "集中モード オフ"
                                },
                                17,
                            ),
                            caption("通知抑制 (DND)", 12),
                        ],
                    )
                    .align(CrossAlignment::Center),
                ],
            )]),
            detail_card(vec![
                bold("モード切り替え", 14),
                detail_row(
                    "おやすみモード",
                    "通知を一時停止",
                    Some("cc.toggle.focus"),
                    state.focus,
                ),
            ]),
        ],
        CcPage::Main => Vec::new(),
    };
    let _ = CHIP_SIZE;
    let _ = CHIP;
    stack(StackAxis::Vertical, 14, body)
}
