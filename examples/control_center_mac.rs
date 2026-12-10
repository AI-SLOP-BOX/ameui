#![allow(clippy::items_after_test_module)]

//! A pixel-faithful recreation of the Japanese macOS Control Center.
//!
//! `theme.rs` owns the measured palette/geometry and inline SVG glyphs;
//! `ui.rs` is a pure view builder. This file is only the host boundary:
//! window configuration, real key/action dispatch, and serialized state for
//! the E2E driver. Under `AME_DEBUG_KEYS` every real dispatch is mirrored to
//! stderr as `AME_DEBUG_KEYS:` / `AME_CC_STATE:` — no synthetic test hooks.

#[path = "control_center_mac/os.rs"]
mod os;
#[path = "control_center_mac/theme.rs"]
mod theme;
#[path = "control_center_mac/ui.rs"]
mod ui;

use std::sync::OnceLock;

use ame_ui::{
    SystemTrayConfig, TrayMenuItem,
    app::{App, State, StateContext, WindowConfig, WindowPlacement, run_with},
    event::AmeEvent,
    view::View,
};

/// Inert unless `AME_DEBUG_KEYS` is present.
fn debug_enabled() -> bool {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    *ENABLED.get_or_init(|| std::env::var_os("AME_DEBUG_KEYS").is_some())
}

fn debug_key(detail: &str) {
    if debug_enabled() {
        eprintln!("AME_DEBUG_KEYS: control_center_mac {detail}");
    }
}

fn debug_state(state: &ui::CcState) {
    if debug_enabled() {
        eprintln!(
            "AME_CC_STATE: wifi={} bluetooth={} focus={} playing={} brightness={:.2} volume={:.2} focus_index={} focused={} ssid={} last_os={}",
            state.wifi,
            state.bluetooth,
            state.focus,
            state.playing,
            state.brightness,
            state.volume,
            state.focus_index,
            state.focused(),
            state.ssid.as_deref().unwrap_or("none"),
            state.last_os.as_deref().unwrap_or("-"),
        );
    }
}

/// Logical control an action/key targets. AirDrop is intentionally absent: it
/// is a static status chip with no button and no OS API. The remaining round
/// status buttons keep focus but report an explicit "no OS control" outcome.
#[derive(Clone, Copy)]
enum Cc {
    Wifi,
    Bluetooth,
    Focus,
    Media,
    MediaPrev,
    MediaNext,
    Dark,
    Brightness,
    Volume,
    Other,
}

impl Cc {
    /// Accepts both action ids (`cc.toggle.wifi`) and control names (`wifi`).
    fn from_id(id: &str) -> Self {
        match id {
            "wifi" | "cc.toggle.wifi" => Self::Wifi,
            "bluetooth" | "cc.toggle.bluetooth" => Self::Bluetooth,
            "focus" | "cc.toggle.focus" => Self::Focus,
            "media" | "music" | "cc.media.play" | "cc.music.play" => Self::Media,
            "media_prev" | "cc.media.prev" => Self::MediaPrev,
            "media_next" | "cc.media.next" => Self::MediaNext,
            "dark" | "cc.dark" => Self::Dark,
            "brightness" | "cc.brightness" => Self::Brightness,
            "volume" | "cc.volume" => Self::Volume,
            _ => Self::Other,
        }
    }

    fn name_or(self, fallback: &str) -> &str {
        match self {
            Self::Wifi => "wifi",
            Self::Bluetooth => "bluetooth",
            Self::Focus => "focus",
            Self::Media => "media",
            Self::MediaPrev => "media_prev",
            Self::MediaNext => "media_next",
            Self::Dark => "dark",
            Self::Brightness => "brightness",
            Self::Volume => "volume",
            Self::Other => fallback,
        }
    }
}

/// Inspect the NEW state and issue the matching real OS call with that value.
/// Returns `None` only for decorative controls with no OS analogue.
fn os_effect(control: Cc, state: &ui::CcState) -> Option<(String, Result<(), String>)> {
    // Unit builds exercise pure state transitions only; never mutate the host
    // OS from a test process. The real binary (cfg(not(test))) is unaffected,
    // and the E2E driver reads its real OS outcomes from AME_CC_STATE.
    #[cfg(test)]
    {
        let _ = (control, state);
        return None;
    }
    #[cfg(not(test))]
    match control {
        Cc::Wifi => Some((format!("wifi={}", state.wifi), os::set_wifi(state.wifi))),
        Cc::Bluetooth => Some((
            format!("bluetooth={}", state.bluetooth),
            os::set_bluetooth(state.bluetooth),
        )),
        Cc::Focus => Some((format!("focus={}", state.focus), os::set_focus(state.focus))),
        Cc::Media => Some((
            format!("playing={}", state.playing),
            os::set_media_playing(state.playing),
        )),
        Cc::MediaPrev => Some(("media=prev".to_owned(), os::set_media_step(false))),
        Cc::MediaNext => Some(("media=next".to_owned(), os::set_media_step(true))),
        Cc::Dark => Some((
            format!("dark_mode={}", state.dark_mode),
            os::set_dark_mode(state.dark_mode),
        )),
        Cc::Brightness => Some((
            format!("brightness={:.2}", state.brightness),
            os::set_brightness(state.brightness),
        )),
        Cc::Volume => Some((
            format!("volume={:.2}", state.volume),
            os::set_volume(state.volume),
        )),
        Cc::Other => None,
    }
}

pub struct ControlCenterMacApp {
    ctl: State<ui::CcState>,
    /// OS-shell mode: anchored panel, tray icon, always-on-top.
    shell: bool,
    quit_requested: bool,
    dragging_slider: Option<&'static str>,
}

impl ControlCenterMacApp {
    /// Mutate state, apply the matching OS control with the NEW value, record
    /// an honest outcome, then log `AME_CC_PRESS` immediately after the real
    /// OS call. `control == None` means pure keyboard navigation, which must
    /// not overwrite the last control's result with a bogus "n/a".
    fn apply(
        &mut self,
        press_id: &str,
        control: Option<Cc>,
        change: impl FnOnce(&mut ui::CcState),
    ) {
        let mut state = self.ctl.get();
        change(&mut state);
        if let Some(control) = control {
            state.last_os = Some(match os_effect(control, &state) {
                Some((label, result)) => os::format_outcome(&label, result),
                None => {
                    format!("{press_id} n/a: no OS call (status-only control or unit-test build)")
                }
            });
        }
        let outcome = state.last_os.clone().unwrap_or_else(|| "-".to_owned());
        self.ctl.set(state);
        if debug_enabled() {
            eprintln!("AME_CC_PRESS: {press_id} -> {outcome}");
        }
    }

    fn dispatch_action(&mut self, id: &str) {
        if let Some(target_page) = match id {
            "cc.page.wifi" => Some(ui::CcPage::WifiDetail),
            "cc.page.bluetooth" => Some(ui::CcPage::BluetoothDetail),
            "cc.page.display" => Some(ui::CcPage::DisplayDetail),
            "cc.page.sound" => Some(ui::CcPage::SoundDetail),
            "cc.page.focus" => Some(ui::CcPage::FocusDetail),
            "cc.page.back" => Some(ui::CcPage::Main),
            _ => None,
        } {
            self.apply(id, None, |state| {
                state.page = target_page;
                state.hovered_display = false;
                state.hovered_sound = false;
                state.hovered_wifi = false;
                state.hovered_bluetooth = false;
                state.hovered_focus = false;
            });
            return;
        }
        let control = Cc::from_id(id);
        let press_id = control.name_or(id);
        match control {
            Cc::Brightness => self.apply(press_id, Some(control), |state| {
                state.nudge("brightness", 0.10);
            }),
            Cc::Volume => self.apply(press_id, Some(control), |state| {
                state.nudge("volume", 0.10);
            }),
            _ => self.apply(press_id, Some(control), |state| {
                state.toggle(control.name_or(id));
            }),
        }
    }

    fn dispatch_key(&mut self, key: &str) {
        let focused = self.ctl.get().focused();
        match key {
            "Named(ArrowUp)" | "Named(Tab)" => {
                self.apply("nav:up", None, |state| state.move_focus(-1));
            }
            "Named(ArrowDown)" => {
                self.apply("nav:down", None, |state| state.move_focus(1));
            }
            "Named(ArrowLeft)" | "Named(ArrowRight)" => {
                let delta = if key == "Named(ArrowLeft)" {
                    -0.05
                } else {
                    0.05
                };
                if focused == "brightness" || focused == "volume" {
                    self.apply(focused, Some(Cc::from_id(focused)), |state| {
                        state.nudge(focused, delta);
                    });
                } else {
                    let step = if delta < 0.0 { -1 } else { 1 };
                    let nav = if delta < 0.0 { "nav:left" } else { "nav:right" };
                    self.apply(nav, None, |state| state.move_focus(step));
                }
            }
            "Named(Escape)" => {
                if self.ctl.get().page != ui::CcPage::Main {
                    self.apply("cc.page.back", None, |state| state.page = ui::CcPage::Main);
                } else {
                    return;
                }
            }
            "Named(Enter)" | "Named(Space)" => {
                self.apply(focused, Some(Cc::from_id(focused)), |state| {
                    state.toggle(focused);
                });
            }
            _ => return,
        }
        debug_key(&format!("handled key={key:?}"));
    }
}

impl ControlCenterMacApp {
    fn hit_in(x: f64, y: f64, rx: u32, ry: u32, rw: u32, rh: u32) -> bool {
        x >= rx as f64 && x <= (rx + rw) as f64 && y >= ry as f64 && y <= (ry + rh) as f64
    }

    fn slider_fraction(x: f64, is_display: bool) -> f32 {
        let track_x = (theme::PILL_X + 12 + 20 + 10) as f64;
        let track_w = if is_display {
            (theme::INNER_W - 24 - (20 + 10 + 10 + 32)) as f64
        } else {
            (theme::INNER_W - 24 - (20 + 10 + 10 + 28 + 10 + 40)) as f64
        };
        ((x - track_x) / track_w.max(1.0)).clamp(0.0, 1.0) as f32
    }

    fn handle_pointer_move(&mut self, x: f64, y: f64) {
        if let Some(slider) = self.dragging_slider {
            let is_display = slider == "brightness";
            let frac = Self::slider_fraction(x, is_display);
            self.apply(slider, Some(Cc::from_id(slider)), |state| {
                if is_display {
                    state.brightness = frac;
                } else {
                    state.volume = frac;
                }
            });
            return;
        }
        let mut state = self.ctl.get();
        if state.page != ui::CcPage::Main {
            return;
        }
        let wifi = Self::hit_in(
            x,
            y,
            theme::PILL_X,
            theme::ROW_A_Y,
            theme::PILL_W,
            theme::ROW_H,
        );
        let bluetooth = Self::hit_in(
            x,
            y,
            theme::PILL_X,
            theme::ROW_A_Y + theme::ROW_H + theme::GAP,
            theme::PILL_W,
            theme::ROW_H,
        );
        let focus = Self::hit_in(
            x,
            y,
            theme::PILL_X + theme::PILL_W + theme::GAP,
            theme::ROW_C_Y,
            theme::FOCUS_W,
            theme::ROW_H,
        );
        let display = Self::hit_in(
            x,
            y,
            theme::PILL_X,
            theme::ROW_D_Y,
            theme::INNER_W,
            theme::SLIDER_ROW_H,
        );
        let sound = Self::hit_in(
            x,
            y,
            theme::PILL_X,
            theme::ROW_E_Y,
            theme::INNER_W,
            theme::SLIDER_ROW_H,
        );
        if state.hovered_wifi != wifi
            || state.hovered_bluetooth != bluetooth
            || state.hovered_focus != focus
            || state.hovered_display != display
            || state.hovered_sound != sound
        {
            state.hovered_wifi = wifi;
            state.hovered_bluetooth = bluetooth;
            state.hovered_focus = focus;
            state.hovered_display = display;
            state.hovered_sound = sound;
            self.ctl.set(state);
        }
    }

    fn handle_pointer_down(&mut self, x: f64, y: f64) {
        let state = self.ctl.get();
        if state.page != ui::CcPage::Main {
            return;
        }
        let slider_band_d = Self::hit_in(
            x,
            y,
            theme::PILL_X + 42,
            theme::ROW_D_Y + 34,
            theme::INNER_W - 86,
            48,
        );
        let slider_band_e = Self::hit_in(
            x,
            y,
            theme::PILL_X + 42,
            theme::ROW_E_Y + 34,
            theme::INNER_W - 134,
            48,
        );
        if slider_band_d {
            self.dragging_slider = Some("brightness");
            let frac = Self::slider_fraction(x, true);
            self.apply("brightness", Some(Cc::Brightness), |s| s.brightness = frac);
        } else if slider_band_e {
            self.dragging_slider = Some("volume");
            let frac = Self::slider_fraction(x, false);
            self.apply("volume", Some(Cc::Volume), |s| s.volume = frac);
        }
    }

    fn handle_pointer_up(&mut self, _x: f64, _y: f64) {
        self.dragging_slider = None;
    }

    fn clear_hover(&mut self) {
        self.dragging_slider = None;
        let mut state = self.ctl.get();
        if state.hovered_wifi
            || state.hovered_bluetooth
            || state.hovered_focus
            || state.hovered_display
            || state.hovered_sound
        {
            state.hovered_wifi = false;
            state.hovered_bluetooth = false;
            state.hovered_focus = false;
            state.hovered_display = false;
            state.hovered_sound = false;
            self.ctl.set(state);
        }
    }
}

fn create_app(context: &StateContext) -> ControlCenterMacApp {
    // Read-only, time-bounded OS queries at startup. Nothing is forced and no
    // GUI is launched. Seeding the sliders is essential: a hardcoded 0.25 /
    // 0.60 would make the first press write a STALE value over the machine's
    // real 30% / 0.65, so the slider lies and the OS does not actually move.
    #[cfg(not(test))]
    let state = {
        let mut state = ui::CcState::new();
        state.ssid = os::active_ssid();
        if let Some(wifi) = os::read_wifi() {
            state.wifi = wifi;
        }
        if let Some(bt) = os::read_bluetooth() {
            state.bluetooth = bt;
        }
        if let Some(focus) = os::read_focus() {
            state.focus = focus;
        }
        if let Some(dark) = os::read_dark_mode() {
            state.dark_mode = dark;
        }
        let volume_source = match os::read_volume() {
            Some(volume) => {
                state.volume = volume;
                "os"
            }
            None => "default",
        };
        let brightness_source = match os::read_brightness() {
            Some(brightness) => {
                state.brightness = brightness;
                "os"
            }
            None => "default",
        };
        if debug_enabled() {
            eprintln!(
                "AME_CC_SEED: volume={:.2} volume_src={} brightness={:.2} brightness_src={} ssid={}",
                state.volume,
                volume_source,
                state.brightness,
                brightness_source,
                state.ssid.as_deref().unwrap_or("none"),
            );
        }
        state
    };
    // Unit builds stay deterministic: no OS tool is consulted.
    #[cfg(test)]
    let state = ui::CcState::new();
    let shell = std::env::var_os("AMEUI_CC_SHELL").is_some();
    if shell {
        eprintln!("AME_CC_SHELL: enabled");
    }
    ControlCenterMacApp {
        ctl: context.state(state),
        shell,
        quit_requested: false,
        dragging_slider: None,
    }
}

impl App for ControlCenterMacApp {
    fn window_config(&self) -> WindowConfig {
        WindowConfig {
            title: "Control Center".to_owned(),
            width: theme::CANVAS_W as f64,
            height: theme::CANVAS_H as f64,
            min_width: theme::CANVAS_W as f64,
            min_height: theme::CANVAS_H as f64,
            titlebar_hidden: true,
            csd: true,
            csd_corner_radius: 18.0,
            csd_shadow: true,
            transparent: true,
            placement: if self.shell {
                shell_placement(
                    std::env::var("AMEUI_CC_SHELL_X").ok(),
                    std::env::var("AMEUI_CC_SHELL_Y").ok(),
                )
            } else {
                WindowPlacement::Center
            },
            always_on_top: self.shell,
            ..WindowConfig::default()
        }
    }

    fn full_bleed_layout(&self) -> bool {
        true
    }

    fn theme(&self) -> ame_ui::Theme {
        theme::app_theme()
    }

    fn state_json(&self, name: &str) -> Option<serde_json::Value> {
        if name != "control_center_mac" {
            return None;
        }
        Some(self.ctl.get().to_json())
    }

    fn on_event(&mut self, event: &AmeEvent) {
        match event {
            AmeEvent::Key {
                key, pressed: true, ..
            } => self.dispatch_key(key),
            AmeEvent::ActionInvoked { action_id, .. } => {
                self.dispatch_action(action_id);
                debug_key(&format!("action={action_id}"));
            }
            AmeEvent::PointerMoved { x, y } => self.handle_pointer_move(*x, *y),
            AmeEvent::PointerDown {
                button: ame_ui::event::PointerButton::Primary,
                x,
                y,
            } => {
                self.handle_pointer_down(*x, *y);
            }
            AmeEvent::PointerUp {
                button: ame_ui::event::PointerButton::Primary,
                x,
                y,
            } => {
                self.handle_pointer_up(*x, *y);
            }
            AmeEvent::PointerLeft => self.clear_hover(),
            _ => {}
        }
        debug_state(&self.ctl.get());
    }

    fn system_tray(&self) -> Option<SystemTrayConfig> {
        if !self.shell {
            return None;
        }
        // Shared accent #5e6ad2, never orange: a 20x20 rounded swatch.
        let mut rgba = Vec::with_capacity(20 * 20 * 4);
        for y in 0..20 {
            for x in 0..20 {
                let dx = x - 10;
                let dy = y - 10;
                let inside = dx * dx + dy * dy <= 8 * 8;
                rgba.extend_from_slice(if inside {
                    &[94, 106, 210, 255]
                } else {
                    &[0, 0, 0, 0]
                });
            }
        }
        Some(SystemTrayConfig::new(
            "AmeUI Control Center",
            rgba,
            20,
            20,
            vec![
                TrayMenuItem::new("open", "Open Control Center"),
                TrayMenuItem::new("quit", "Quit"),
            ],
        ))
    }

    fn close_to_tray(&self) -> bool {
        self.shell
    }

    fn on_tray_icon_activated(&mut self) {
        if self.shell {
            eprintln!("AME_CC_SHELL: tray activated");
        }
    }

    fn on_tray_menu_action(&mut self, id: &str) {
        if id == "quit" {
            self.quit_requested = true;
        }
    }

    fn exit_requested(&self) -> bool {
        self.quit_requested
    }

    fn view(&mut self) -> View {
        ui::view(&self.ctl.get())
    }
}

/// Pure placement policy for OS-shell mode: top-right of the current monitor.
fn shell_placement(x: Option<String>, y: Option<String>) -> WindowPlacement {
    let x = x.and_then(|v| v.parse::<i32>().ok()).unwrap_or(772);
    let y = y.and_then(|v| v.parse::<i32>().ok()).unwrap_or(8);
    WindowPlacement::AtPhysical { x, y }
}

fn main() -> Result<(), winit::error::EventLoopError> {
    // Diagnostics only. No OS state is forced at startup: the OS is touched
    // exclusively by real user actions, so the user's current setup is kept.
    if debug_enabled() {
        eprintln!("AME_CC_OS_BACKENDS: {}", os::describe());
    }
    run_with(create_app)
}

#[cfg(test)]
mod tests {
    use super::*;
    use ame_ui::view::{ViewKind, ViewNode};

    fn contains_kind(node: &ViewNode, want: fn(&ViewKind) -> bool) -> bool {
        want(&node.kind) || node.children.iter().any(|child| contains_kind(child, want))
    }

    #[test]
    fn state_json_reports_every_toggle_and_slider() {
        let context = StateContext::default();
        let app = create_app(&context);
        let json = app.state_json("control_center_mac").expect("named state");
        assert_eq!(json["wifi"], true);
        assert_eq!(json["bluetooth"], true);
        assert_eq!(json["focus"], true);
        assert!((json["brightness"].as_f64().unwrap() - 0.60).abs() < 1e-5);
        assert!((json["volume"].as_f64().unwrap() - 0.25).abs() < 1e-5);
        assert!(
            json["ssid"].is_null(),
            "no fabricated SSID in a unit-test build"
        );
        assert!(app.state_json("other").is_none());
    }

    #[test]
    fn actions_and_keys_mutate_the_same_state_that_is_serialized() {
        let context = StateContext::default();
        let mut app = create_app(&context);
        app.dispatch_action("cc.toggle.wifi");
        assert_eq!(app.state_json("control_center_mac").unwrap()["wifi"], false);
        app.dispatch_key("Named(ArrowDown)");
        assert_eq!(
            app.state_json("control_center_mac").unwrap()["focused"],
            "media"
        );
        app.dispatch_key("Named(Space)");
        assert_eq!(
            app.state_json("control_center_mac").unwrap()["playing"],
            true
        );
        app.dispatch_action("cc.brightness");
        assert!(
            app.state_json("control_center_mac").unwrap()["brightness"]
                .as_f64()
                .unwrap()
                > 0.60
        );
        assert!(app.state_json("control_center_mac").unwrap()["last_os"].is_string());
    }

    #[test]
    fn view_tree_builds_and_contains_all_japanese_labels() {
        let context = StateContext::default();
        let mut app = create_app(&context);
        let tree = app.view().build().expect("control center view builds").tree;
        let json = serde_json::to_string(&tree).expect("serializes");
        for label in [
            "Wi-Fi",
            "Bluetooth",
            "KDE Connect",
            "集中モード",
            "ディスプレイ",
            "サウンド",
            "再生停止中",
        ] {
            assert!(json.contains(label), "missing label {label}");
        }
        assert!(json.contains("接続なし"), "no SSID must read honestly");
        assert!(
            !json.contains("ctc-") && !json.contains("a-717946"),
            "reference SSID leaked"
        );
        assert!(
            !json.contains("cc.toggle.airdrop"),
            "AirDrop must not be a button"
        );
        assert!(
            contains_kind(&tree.root, |kind| matches!(
                kind,
                ViewKind::BackdropBlur { .. }
            )),
            "real two-pass frosted glass missing"
        );
        assert!(json.contains("#2F6EED"), "blue chip pigment missing");
    }

    #[test]
    fn hover_and_page_transitions_work_through_app_events() {
        let context = StateContext::default();
        let mut app = create_app(&context);
        // Hover over Sound tile reveals chevron and thumb
        app.on_event(&AmeEvent::PointerMoved {
            x: (theme::PILL_X + 80) as f64,
            y: (theme::ROW_E_Y + 20) as f64,
        });
        assert!(app.ctl.get().hovered_sound);
        assert!(!app.ctl.get().hovered_display);

        // Clicking detail chevron transitions to SoundDetail
        app.dispatch_action("cc.page.sound");
        assert_eq!(app.ctl.get().page, ui::CcPage::SoundDetail);

        // Escape returns to Main
        app.on_event(&AmeEvent::Key {
            key: "Named(Escape)".to_owned(),
            pressed: true,
            modifiers: Default::default(),
            repeat: false,
        });
        assert_eq!(app.ctl.get().page, ui::CcPage::Main);
    }
}

#[cfg(test)]
mod shell_tests {
    use super::*;

    #[test]
    fn shell_placement_is_top_right_not_centered() {
        // With no env override the panel anchors near the right edge of the
        // 1400px reference desktop instead of floating in the middle.
        assert_eq!(
            shell_placement(None, None),
            WindowPlacement::AtPhysical { x: 772, y: 8 }
        );
        assert_eq!(
            shell_placement(Some("900".into()), Some("24".into())),
            WindowPlacement::AtPhysical { x: 900, y: 24 }
        );
    }
}
