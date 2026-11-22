//! A self-contained Raycast-style launcher built only from Ame UI's public
//! Rust application and view APIs.
//!
//! Run with: `cargo run --example launcher`
//!
//! The example owns its own tiny command table, filters it in-app, and drives
//! selection from `AmeEvent` key/action events. `App::state_json` exposes the
//! query, selected index, and result count for headless/E2E assertions.

use ame_ui::{
    app::{App, Viewport, WindowConfig},
    event::{ActionValue, AmeEvent},
    theme::{Theme, UiDensity},
    view::{BadgeView, ButtonView, TextFieldView, View},
};
use vello::peniko::Color;

/// Keep the result list compact enough for a 520px-tall window.
const MAX_RESULTS: usize = 10;

#[derive(Clone, Copy)]
struct Command {
    id: &'static str,
    title: &'static str,
    subtitle: &'static str,
    category: &'static str,
}

/// A deliberately local command table: no other example or runtime module is
/// involved, so this example can be built and reasoned about in isolation.
const COMMANDS: &[Command] = &[
    Command {
        id: "open.terminal",
        title: "Terminal",
        subtitle: "Open a new shell in ~/Projects",
        category: "App",
    },
    Command {
        id: "open.browser",
        title: "Browser",
        subtitle: "Search the web",
        category: "App",
    },
    Command {
        id: "open.editor",
        title: "Code Editor",
        subtitle: "Open the AmeUI workspace",
        category: "App",
    },
    Command {
        id: "open.mail",
        title: "Mail",
        subtitle: "Check your inbox",
        category: "App",
    },
    Command {
        id: "file.readme",
        title: "README.md",
        subtitle: "Documents / AmeUI / README.md",
        category: "File",
    },
    Command {
        id: "file.requests",
        title: "リクエスト.md",
        subtitle: "Documents / AmeUI / リクエスト.md",
        category: "File",
    },
    Command {
        id: "file.cargo",
        title: "Cargo.toml",
        subtitle: "Documents / AmeUI / Cargo.toml",
        category: "File",
    },
    Command {
        id: "action.calculate",
        title: "Calculator",
        subtitle: "Type an expression, then press ↵",
        category: "Action",
    },
    Command {
        id: "action.screenshot",
        title: "Take Screenshot",
        subtitle: "Capture the focused window",
        category: "Action",
    },
    Command {
        id: "action.clipboard",
        title: "Clear Clipboard",
        subtitle: "Discard the current clipboard contents",
        category: "Action",
    },
    Command {
        id: "action.lock",
        title: "Lock Screen",
        subtitle: "Return to the login window",
        category: "Action",
    },
    Command {
        id: "action.settings",
        title: "System Settings",
        subtitle: "Open appearance and keyboard settings",
        category: "Action",
    },
];

struct LauncherApp {
    query: String,
    selected: usize,
    hidden: bool,
    last_action: String,
}

impl LauncherApp {
    fn new() -> Self {
        Self {
            query: String::new(),
            selected: 0,
            hidden: false,
            last_action: String::new(),
        }
    }

    /// In-app search: substring match over title, subtitle, and category,
    /// case-insensitive. The original table order is preserved.
    fn results(&self) -> Vec<&'static Command> {
        let needle = self.query.trim().to_lowercase();
        COMMANDS
            .iter()
            .filter(|command| {
                needle.is_empty()
                    || command.title.to_lowercase().contains(&needle)
                    || command.subtitle.to_lowercase().contains(&needle)
                    || command.category.to_lowercase().contains(&needle)
            })
            .take(MAX_RESULTS)
            .collect()
    }

    fn clamp_selection(&mut self) {
        let count = self.results().len();
        if count == 0 {
            self.selected = 0;
        } else if self.selected >= count {
            self.selected = count - 1;
        }
    }

    fn move_selection(&mut self, delta: isize) {
        let count = self.results().len();
        if count == 0 {
            self.selected = 0;
            return;
        }
        let current = self.selected.min(count - 1) as isize;
        self.selected = (current + delta).rem_euclid(count as isize) as usize;
    }

    fn open_command(&mut self, id: &str) {
        if let Some(index) = self.results().iter().position(|command| command.id == id) {
            self.selected = index;
            self.last_action = id.to_owned();
        }
    }

    fn open_selected(&mut self) {
        let selected = self.selected;
        if let Some(command) = self.results().get(selected) {
            self.last_action = command.id.to_owned();
        }
    }

    fn note_query_changed(&mut self) {
        self.selected = 0;
    }
}

impl App for LauncherApp {
    fn window_config(&self) -> WindowConfig {
        let viewport = Viewport {
            width: 820,
            height: 520,
        };
        WindowConfig {
            title: "Launcher".to_owned(),
            width: viewport.width as f64,
            height: viewport.height as f64,
            min_width: 640.0,
            min_height: 420.0,
            ..WindowConfig::default()
        }
    }

    fn window_title(&self) -> Option<String> {
        Some("Launcher".to_owned())
    }

    fn full_bleed_layout(&self) -> bool {
        true
    }

    fn content_max_width(&self) -> Option<f32> {
        None
    }

    fn theme(&self) -> Theme {
        let mut theme = Theme::dark().with_density(UiDensity::Compact);
        theme.panel_radius = 14.0;
        theme.control_radius = 9.0;
        theme.input_radius = 10.0;
        theme.background = Color::from_rgb8(13, 15, 22);
        theme.surface = Color::from_rgb8(22, 25, 35);
        theme.surface_border = Color::from_rgb8(42, 48, 66);
        theme.text = Color::from_rgb8(241, 243, 250);
        theme.secondary_text = Color::from_rgb8(154, 162, 184);
        theme.placeholder_text = Color::from_rgb8(124, 132, 154);
        theme.accent = Color::from_rgb8(96, 124, 255);
        theme.accent_hover = Color::from_rgb8(116, 142, 255);
        theme.accent_pressed = Color::from_rgb8(76, 102, 224);
        theme.input_background = Color::from_rgb8(24, 28, 40);
        theme.input_border = Color::from_rgb8(52, 60, 80);
        theme.selection = Color::from_rgba8(92, 124, 255, 90);
        theme.focus_ring = Color::from_rgb8(96, 124, 255);
        theme
    }

    fn on_event(&mut self, event: &AmeEvent) {
        match event {
            // Typed text arrives here (and the focused TextField also emits a
            // change action); keep both paths working for headless harnesses.
            AmeEvent::TextInput(text) | AmeEvent::ImeCommit(text) => {
                if !text.is_empty() {
                    self.query.push_str(text);
                    self.note_query_changed();
                }
            }
            AmeEvent::TextFieldChanged(_, value) => {
                self.query.clone_from(value);
                self.note_query_changed();
            }
            AmeEvent::ActionInvoked {
                action_id, value, ..
            } => match action_id.as_str() {
                "launcher.query.changed" => {
                    if let Some(ActionValue::Text(value)) = value {
                        self.query.clone_from(value);
                        self.note_query_changed();
                    }
                }
                "launcher.open" => {
                    if let Some(ActionValue::Text(id)) = value {
                        self.open_command(id);
                    }
                }
                "launcher.open.selected" => self.open_selected(),
                _ => {}
            },
            AmeEvent::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } if modifiers.is_empty() => {
                // Ame reports named keys as "Named(<Name>)"; see event.rs.
                let named = key
                    .strip_prefix("Named(")
                    .and_then(|rest| rest.strip_suffix(')'))
                    .unwrap_or(key.as_str());
                match named {
                    "ArrowDown" => self.move_selection(1),
                    "ArrowUp" => self.move_selection(-1),
                    "Enter" => self.open_selected(),
                    "Escape" => self.hidden = true,
                    "Backspace" => {
                        self.query.pop();
                        self.note_query_changed();
                    }
                    "Space" => {
                        self.query.push(' ');
                        self.note_query_changed();
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        self.clamp_selection();
    }

    fn exit_requested(&self) -> bool {
        self.hidden
    }

    fn state_json(&self, name: &str) -> Option<serde_json::Value> {
        let result_count = self.results().len();
        let snapshot = serde_json::json!({
            "query": self.query,
            "selected_index": self.selected,
            "result_count": result_count,
            "last_action": self.last_action,
            "hidden": self.hidden,
        });
        match name {
            "launcher" | "launcher.state" | "state" => Some(snapshot),
            "query" | "launcher.query" => Some(serde_json::json!(self.query)),
            "selected_index" | "selected" | "launcher.selected_index" => {
                Some(serde_json::json!(self.selected))
            }
            "result_count" | "count" | "launcher.result_count" => {
                Some(serde_json::json!(result_count))
            }
            "last_action" | "launcher.last_action" => Some(serde_json::json!(self.last_action)),
            "hidden" | "launcher.hidden" => Some(serde_json::json!(self.hidden)),
            _ => None,
        }
    }

    fn view(&mut self) -> View {
        self.clamp_selection();
        let results = self.results();
        let result_count = results.len();

        let search: View = View::TextField(
            TextFieldView::new(self.query.clone(), "Search apps, files, actions…")
                .change_action_id("launcher.query.changed")
                .submit_action_id("launcher.open.selected"),
        );
        let search = search.frame(None, Some(38));

        let header = View::HStack(vec![
            View::Caption("RESULTS".to_owned()),
            View::Spacer,
            View::Caption(format!("{result_count} / {}", COMMANDS.len())),
        ])
        .frame(None, Some(18));

        let rows: Vec<View> = results
            .iter()
            .enumerate()
            .map(|(index, command)| result_row(command, index == self.selected))
            .collect();
        let results_view = if rows.is_empty() {
            View::Center(vec![View::Caption("No matching results".to_owned())])
        } else {
            View::Stack {
                axis: ame_ui::view::StackAxis::Vertical,
                spacing: 3,
                children: rows,
            }
        }
        .frame(None, Some(330));

        let footer = View::HStack(vec![
            View::Caption("↑↓ navigate".to_owned()),
            View::Spacer,
            View::Caption("↵ open".to_owned()),
            View::Spacer,
            View::Caption("esc hide".to_owned()),
        ])
        .frame(None, Some(22));

        let content = View::Stack {
            axis: ame_ui::view::StackAxis::Vertical,
            spacing: 8,
            children: vec![search, header, results_view, footer],
        };
        let panel = quiet_surface(
            vec![View::Padding {
                insets: ame_ui::view::EdgeInsets {
                    top: 12,
                    right: 14,
                    bottom: 12,
                    left: 14,
                },
                child: Box::new(content),
            }],
            "#181B25",
            "#2C3346",
            14.0,
        )
        .frame(Some(776), Some(458));

        View::Center(vec![panel])
    }
}

fn result_row(command: &Command, selected: bool) -> View {
    let title = View::Text(command.title.to_owned()).font_size(14);
    let subtitle = View::Caption(command.subtitle.to_owned());
    let labels = View::Stack {
        axis: ame_ui::view::StackAxis::Vertical,
        spacing: 2,
        children: vec![title, subtitle],
    };
    let content = View::HStack(vec![labels, View::Spacer, View::Badge(BadgeView::new(command.category))]);
    let button: View = ButtonView::new(format!("Open {}", command.title))
        .ghost()
        .small()
        .action_id("launcher.open")
        .action_value(command.id)
        .content(content)
        .into();
    let (background, border) = if selected {
        ("#273459", "#6C8CFF")
    } else {
        ("#1C2130", "#252C3D")
    };
    quiet_surface(vec![button.frame(None, Some(28))], background, border, 9.0)
        .frame(None, Some(30))
}

/// A non-hovering container with an explicit background, border, and radius.
/// `padding: Some(0)` keeps row heights predictable (the theme's card padding
/// would otherwise dominate these compact rows).
fn quiet_surface(children: Vec<View>, background: &str, border: &str, radius: f32) -> View {
    View::CardStyled {
        children,
        padding: Some(0),
        spacing: Some(0),
        hover_color: None,
        hover_border_color: None,
        hover_duration_ms: None,
        hover_easing: None,
        hover_elevation: Some(0.0),
        hover_strength: Some(0.0),
        hover_scale: None,
        background_color: Some(background.to_owned()),
        border_color: Some(border.to_owned()),
        radius: Some(radius),
        border: Some(true),
        corner_smoothing: None,
        shadows: None,
    }
}

fn main() -> Result<(), winit::error::EventLoopError> {
    ame_ui::app::run(LauncherApp::new())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ame_ui::event::KeyModifiers;

    fn key(app: &mut LauncherApp, name: &str) {
        app.on_event(&AmeEvent::Key {
            key: format!("Named({name})"),
            pressed: true,
            repeat: false,
            modifiers: KeyModifiers::default(),
        });
    }

    #[test]
    fn search_filters_and_selection_is_clamped() {
        let mut app = LauncherApp::new();
        assert_eq!(app.results().len(), MAX_RESULTS);
        app.on_event(&AmeEvent::TextFieldChanged(
            ame_ui::view::ViewId(1),
            "file".to_owned(),
        ));
        assert_eq!(app.results().len(), 3);
        assert!(app
            .results()
            .iter()
            .all(|command| command.category == "File"));
        assert_eq!(
            app.state_json("selected_index"),
            Some(serde_json::json!(0))
        );
        key(&mut app, "ArrowUp");
        assert_eq!(app.selected, 2);
        key(&mut app, "ArrowDown");
        assert_eq!(app.selected, 0);
    }

    #[test]
    fn enter_and_actions_open_the_selected_command() {
        let mut app = LauncherApp::new();
        key(&mut app, "Enter");
        assert_eq!(app.last_action, COMMANDS[0].id);
        app.on_event(&AmeEvent::ActionInvoked {
            target: ame_ui::view::ViewId(2),
            action_id: "launcher.open".to_owned(),
            value: Some(ActionValue::Text("action.calculate".to_owned())),
        });
        assert_eq!(app.last_action, "action.calculate");
        assert_eq!(
            app.state_json("query"),
            Some(serde_json::json!(String::new()))
        );
    }

    #[test]
    fn view_tree_builds_and_exposes_expected_labels() {
        let mut app = LauncherApp::new();
        let default = serde_json::to_string(&app.view().build().expect("view builds").tree)
            .expect("tree serializes");
        for label in [
            "Search apps, files, actions…",
            "↑↓ navigate",
            "↵ open",
            "esc hide",
            "launcher.open",
        ] {
            assert!(default.contains(label), "missing visible label: {label}");
        }
        app.query = "file".to_owned();
        let filtered = app.view().build().expect("filtered view builds");
        assert!(!filtered.tree.root.children.is_empty());
    }

    #[test]
    fn escape_requests_exit_and_state_is_observable() {
        let mut app = LauncherApp::new();
        assert!(!app.exit_requested());
        key(&mut app, "Escape");
        assert!(app.exit_requested());
        let state = app.state_json("launcher").unwrap();
        assert_eq!(state["result_count"], serde_json::json!(MAX_RESULTS));
        assert_eq!(state["hidden"], serde_json::json!(true));
    }
}
