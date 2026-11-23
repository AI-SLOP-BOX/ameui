#![allow(clippy::items_after_test_module)]

//! A pixel-faithful recreation of the Japanese macOS Control Center.
//!
//! `theme.rs` owns the measured palette/geometry and inline SVG glyphs;
//! `ui.rs` is a pure view builder. This file is only the host boundary:
//! window configuration, real key/action dispatch, and serialized state for
//! the E2E driver. Under `AME_DEBUG_KEYS` every real dispatch is mirrored to
//! stderr as `AME_DEBUG_KEYS:` / `AME_CC_STATE:` — no synthetic test hooks.

#[path = "control_center_mac/theme.rs"]
mod theme;
#[path = "control_center_mac/ui.rs"]
mod ui;

use std::sync::OnceLock;

use ame_ui::{
    app::{App, State, StateContext, WindowConfig, WindowPlacement, run_with},
    event::AmeEvent,
    view::View,
};

/// Inert unless `AME_DEBUG_KEYS` is present, exactly like the palette example.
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
            "AME_CC_STATE: wifi={} bluetooth={} airdrop={} focus={} playing={} brightness={:.2} volume={:.2} focus_index={} focused={}",
            state.wifi,
            state.bluetooth,
            state.airdrop,
            state.focus,
            state.playing,
            state.brightness,
            state.volume,
            state.focus_index,
            state.focused(),
        );
    }
}

pub struct ControlCenterMacApp {
    ctl: State<ui::CcState>,
}

impl ControlCenterMacApp {
    fn mutate(&mut self, change: impl FnOnce(&mut ui::CcState)) {
        let mut state = self.ctl.get();
        change(&mut state);
        self.ctl.set(state);
    }

    fn dispatch_action(&mut self, id: &str) {
        let control = match id {
            "cc.toggle.wifi" => "wifi",
            "cc.toggle.bluetooth" => "bluetooth",
            "cc.toggle.airdrop" => "airdrop",
            "cc.toggle.focus" => "focus",
            "cc.media.play" => "media",
            "cc.music.play" => "music",
            "cc.brightness" => {
                self.mutate(|state| state.nudge("brightness", 0.10));
                return;
            }
            "cc.volume" => {
                self.mutate(|state| state.nudge("volume", 0.10));
                return;
            }
            other => other,
        };
        self.mutate(|state| {
            state.toggle(control);
        });
    }

    fn dispatch_key(&mut self, key: &str) {
        match key {
            "Named(ArrowUp)" | "Named(Tab)" => self.mutate(|state| state.move_focus(-1)),
            "Named(ArrowDown)" => self.mutate(|state| state.move_focus(1)),
            "Named(ArrowLeft)" => self.mutate(|state| {
                let focused = state.focused();
                if focused == "brightness" || focused == "volume" {
                    state.nudge(focused, -0.05);
                } else {
                    state.move_focus(-1);
                }
            }),
            "Named(ArrowRight)" => self.mutate(|state| {
                let focused = state.focused();
                if focused == "brightness" || focused == "volume" {
                    state.nudge(focused, 0.05);
                } else {
                    state.move_focus(1);
                }
            }),
            "Named(Enter)" | "Named(Space)" => {
                let focused = self.ctl.get().focused();
                self.mutate(|state| {
                    state.toggle(focused);
                });
            }
            _ => return,
        }
        debug_key(&format!("handled key={key:?}"));
    }
}

fn create_app(context: &StateContext) -> ControlCenterMacApp {
    ControlCenterMacApp { ctl: context.state(ui::CcState::new()) }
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
            placement: WindowPlacement::Center,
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
        let state = self.ctl.get();
        Some(serde_json::json!({
            "wifi": state.wifi,
            "bluetooth": state.bluetooth,
            "airdrop": state.airdrop,
            "focus": state.focus,
            "playing": state.playing,
            "brightness": state.brightness,
            "volume": state.volume,
            "focus_index": state.focus_index,
            "focused": state.focused(),
        }))
    }

    fn on_event(&mut self, event: &AmeEvent) {
        match event {
            AmeEvent::Key { key, pressed: true, .. } => self.dispatch_key(key),
            AmeEvent::ActionInvoked { action_id, .. } => {
                self.dispatch_action(action_id);
                debug_key(&format!("action={action_id}"));
            }
            _ => {}
        }
        debug_state(&self.ctl.get());
    }

    fn view(&mut self) -> View {
        ui::view(&self.ctl.get())
    }
}

fn main() -> Result<(), winit::error::EventLoopError> {
    run_with(create_app)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn state_json_reports_every_toggle_and_slider() {
        let context = StateContext::default();
        let app = create_app(&context);
        let json = app.state_json("control_center_mac").expect("named state");
        assert_eq!(json["wifi"], true);
        assert_eq!(json["bluetooth"], true);
        assert_eq!(json["airdrop"], true);
        assert_eq!(json["focus"], true);
        assert_eq!(json["brightness"], 0.60);
        assert_eq!(json["volume"], 0.25);
        assert!(app.state_json("other").is_none());
    }

    #[test]
    fn actions_and_keys_mutate_the_same_state_that_is_serialized() {
        let context = StateContext::default();
        let mut app = create_app(&context);
        app.dispatch_action("cc.toggle.wifi");
        assert_eq!(app.state_json("control_center_mac").unwrap()["wifi"], false);
        app.dispatch_action("cc.brightness");
        assert!(app.state_json("control_center_mac").unwrap()["brightness"].as_f64().unwrap() > 0.60);
        app.dispatch_key("Named(ArrowDown)");
        assert_eq!(app.state_json("control_center_mac").unwrap()["focused"], "media");
        app.dispatch_key("Named(Space)");
        assert_eq!(app.state_json("control_center_mac").unwrap()["playing"], true);
    }

    #[test]
    fn view_tree_builds_and_contains_all_japanese_labels() {
        let context = StateContext::default();
        let mut app = create_app(&context);
        let tree = app.view().build().expect("control center view builds").tree;
        let json = serde_json::to_string(&tree).expect("serializes");
        for label in ["Wi-Fi", "Bluetooth", "AirDrop", "おやすみ モード", "ディスプレイ", "サウンド", "再生停止中"] {
            assert!(json.contains(label), "missing label {label}");
        }
        assert!(json.contains("BackdropBlur"), "real two-pass frosted glass missing");
        assert!(json.contains("#2F6EED"), "blue chip pigment missing");
    }
}
