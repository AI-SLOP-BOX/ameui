#![allow(clippy::items_after_test_module)]

//! Ame Command — a Raycast-grade command palette built only with AmeUI.
//!
//! `model.rs` owns ranking and state transitions, `ui.rs` is a pure view
//! builder. This file is the host boundary: window, theme, key dispatch and the
//! one allowed `AME_DEBUG_KEYS` diagnostic (emitted after real dispatch).
//! Running a command is an honest dry run: it records an action id and a toast,
//! never touching the filesystem or spawning a process.

#[path = "palette/model.rs"]
mod model;
#[path = "palette/ui.rs"]
mod ui;

use std::sync::OnceLock;

use ame_ui::{
    app::{run_with, App, State, StateContext, WindowConfig, WindowPlacement},
    event::AmeEvent,
    theme::Theme,
    view::View,
};

/// Inert unless `AME_DEBUG_KEYS` is set. One line per key actually handled,
/// written *after* the state transition so the line proves dispatch happened.
fn debug_key(detail: &str) {
    static ENABLED: OnceLock<bool> = OnceLock::new();
    if !*ENABLED.get_or_init(|| std::env::var_os("AME_DEBUG_KEYS").is_some()) {
        return;
    }
    eprintln!("AME_DEBUG_KEYS: palette handled {detail}");
}

pub struct PaletteApp {
    ctl: State<model::PaletteState>,
    theme: Theme,
}

fn create_app(context: &StateContext) -> PaletteApp {
    let mut theme = Theme::dark();
    // Raycast: the search field is the centre of the UI. TextFieldView paints
    // at `body_font_size`, so lift it to ~20px without touching row captions.
    theme.body_font_size = 20.0;
    theme.panel_radius = 16.0;
    PaletteApp {
        ctl: context.state(model::PaletteState::new()),
        theme,
    }
}

impl PaletteApp {
    fn mutate(&self, change: impl FnOnce(&mut model::PaletteState)) {
        let mut state = self.ctl.get();
        change(&mut state);
        self.ctl.set(state);
    }
}

impl App for PaletteApp {
    fn window_config(&self) -> WindowConfig {
        WindowConfig {
            title: "Ame Command".to_owned(),
            width: 720.0,
            height: 560.0,
            min_width: 560.0,
            min_height: 440.0,
            titlebar_hidden: true,
            csd: true,
            csd_corner_radius: 16.0,
            csd_shadow: true,
            placement: WindowPlacement::Center,
            ..WindowConfig::default()
        }
    }

    fn full_bleed_layout(&self) -> bool {
        true
    }

    fn theme(&self) -> Theme {
        self.theme
    }

    fn on_event(&mut self, event: &AmeEvent) {
        match event {
            AmeEvent::Key {
                key,
                pressed: true,
                modifiers,
                ..
            } => {
                let lower = key.to_ascii_lowercase();
                self.mutate(|state| match key.as_str() {
                    "Named(ArrowDown)" => state.move_by(1),
                    "Named(ArrowUp)" => state.move_by(-1),
                    "Named(Enter)" => state.run_selected(),
                    "Named(Escape)" => state.clear_query(),
                    "Named(Backspace)" => state.backspace(),
                    // Space arrives as a named Key (not TextInput) when the
                    // text field has focus. Without this, multi-word queries
                    // like "git commit" collapse to "gitcommit".
                    "Named(Space)" => state.push_char(' '),
                    chord if lower == "k"
                        && (modifiers.control || modifiers.super_key)
                        && !modifiers.alt =>
                    {
                        let _ = chord;
                        state.toggle_hidden();
                    }
                    chord if lower == "c" && modifiers.control && modifiers.shift => {
                        let _ = chord;
                        state.toggle_compact();
                    }
                    other if other.chars().count() == 1
                        && !modifiers.control
                        && !modifiers.super_key
                        && !modifiers.alt =>
                    {
                        if let Some(ch) = other.chars().next().filter(|ch| !ch.is_control()) {
                            state.push_char(ch);
                        }
                    }
                    _ => {}
                });
                debug_key(&format!(
                    "key={key:?} ctrl={} super={} alt={} shift={}",
                    modifiers.control, modifiers.super_key, modifiers.alt, modifiers.shift
                ));
            }
            AmeEvent::TextInput(text) | AmeEvent::ImeCommit(text) => {
                // X11 delivers some named keys as TextInput control characters
                // when the TextField has focus — Escape arrives as \u{1b}
                // (never as Key "Named(Escape)" pressed=true), and Delete as
                // \u{7f}. Interpret them here so Escape actually clears the
                // query and Delete backspaces; raw control chars would render
                // as a tofu box and corrupt the search (e.g. "git⏎git commit").
                let is_escape = text.chars().any(|ch| ch == '\u{1b}');
                let deletes: usize = text
                    .chars()
                    .filter(|ch| *ch == '\u{7f}' || *ch == '\u{8}')
                    .count();
                self.mutate(|state| {
                    if is_escape {
                        state.clear_query();
                    } else if deletes > 0 {
                        for _ in 0..deletes {
                            state.backspace();
                        }
                    } else {
                        state.push_text(text);
                    }
                });
                debug_key(&format!("text={text:?}"));
            }
            AmeEvent::ActionInvoked { action_id, value, .. }
                if action_id == "palette.search.changed" =>
            {
                // The focused TextField consumes printable keys and reports
                // the whole edited value here. Without this, only the first
                // focus-free character reaches the engine and the rest of a
                // typed query is silently dropped (e.g. "git" -> "g").
                if let Some(ame_ui::event::ActionValue::Text(text)) = value {
                    self.mutate(|state| state.set_query(text.clone()));
                }
            }
            AmeEvent::ActionInvoked { action_id, .. } => {
                if action_id == "palette.submit" || action_id == "palette.run" {
                    self.mutate(|state| state.run_selected());
                } else if action_id == "palette.clear" {
                    self.mutate(|state| state.clear_query());
                } else if action_id == "palette.toggle_hidden" {
                    self.mutate(|state| state.toggle_hidden());
                } else if action_id == "palette.toggle_compact" {
                    self.mutate(|state| state.toggle_compact());
                } else if let Some(rank) = action_id
                    .strip_prefix("palette.row.")
                    .and_then(|tail| tail.parse::<usize>().ok())
                {
                    self.mutate(|state| state.select_index(rank));
                }
            }
            _ => {}
        }
    }

    fn view(&mut self) -> View {
        ui::view(&self.ctl.get(), &self.theme)
    }
}

fn main() -> Result<(), winit::error::EventLoopError> {
    run_with(create_app)
}
