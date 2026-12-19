//! Agent Command Center - Desktop Workspace Home Interface.
//! Flawlessly matches the authentic home screen:
//! - Activity bar (left)
//! - Clean menu sidebar: Assistant, New Chat, Pinned >, Projects > (blue dot), Recents > (blue dot)
//! - Top center segmented pill toggle: [ Chat | Work ]
//! - Clean centered title: "何に取り組みましょうか？"
//! - True floating Work dock:
//!   - Row 1: "Work モードで作成" input
//!   - Row 2: +, ⓘ フルアクセス, GPT-6.1 Sol 軽 ∨, mic, blue waveform circle
//!   - Row 3: 📁 プロジェクトを選択, 🗂 ファイル, @ プラグイン, 💻 browser screen

use ame_ui::{
    app::{self, App, WindowConfig},
    event::AmeEvent,
    lang::{AmeRuntime, HostAction, Value, compile},
    theme::Theme,
    view::ViewTree,
};
use vello::peniko::Color;

pub struct AgentCommandCenter {
    ui: AmeRuntime,
    is_work_mode: bool,
    model_name: String,
    access_mode: String,
    work_prompt: String,
    pinned_open: bool,
    projects_open: bool,
    recents_open: bool,
}

impl AgentCommandCenter {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let ui = compile(
            "agent_command_center.ame",
            include_str!("agent_command_center.ame"),
        )?;
        let mut app = Self {
            ui,
            is_work_mode: true,
            model_name: "GPT-6.1 Sol 軽".to_owned(),
            access_mode: "フルアクセス".to_owned(),
            work_prompt: String::new(),
            pinned_open: false,
            projects_open: true,
            recents_open: true,
        };
        app.sync_bindings()?;
        Ok(app)
    }

    fn sync_bindings(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.ui
            .set_binding("is_work_mode", Value::Bool(self.is_work_mode))?;
        self.ui
            .set_binding("is_chat_mode", Value::Bool(!self.is_work_mode))?;
        self.ui
            .set_binding("model_name", Value::String(self.model_name.clone()))?;
        self.ui
            .set_binding("access_mode", Value::String(self.access_mode.clone()))?;
        self.ui
            .set_binding("work_prompt", Value::String(self.work_prompt.clone()))?;
        self.ui
            .set_binding("pinned_open", Value::Bool(self.pinned_open))?;
        self.ui
            .set_binding("projects_open", Value::Bool(self.projects_open))?;
        self.ui
            .set_binding("recents_open", Value::Bool(self.recents_open))?;
        Ok(())
    }

    pub fn handle_action(&mut self, action: HostAction) -> Result<(), Box<dyn std::error::Error>> {
        match action.name.as_str() {
            "toggle_mode_chat" => self.is_work_mode = false,
            "toggle_mode_work" => self.is_work_mode = true,
            "new_chat" => {
                self.work_prompt.clear();
            }
            "toggle_pinned" => self.pinned_open = !self.pinned_open,
            "toggle_projects" => self.projects_open = !self.projects_open,
            "toggle_recents" => self.recents_open = !self.recents_open,
            "submit_work" if !self.work_prompt.is_empty() => {
                self.work_prompt.clear();
            }
            _ => {}
        }
        self.sync_bindings()?;
        Ok(())
    }
}

impl App for AgentCommandCenter {
    fn content_max_width(&self) -> Option<f32> {
        None
    }

    fn font_family(&self) -> Option<&str> {
        Some("Noto Sans")
    }

    fn theme(&self) -> Theme {
        Theme {
            density: ame_ui::theme::UiDensity::Standard,
            panel_radius: 16.0,
            panel_padding_x: 16.0,
            panel_padding_y: 12.0,
            control_radius: 20.0,
            input_radius: 12.0,
            body_font_size: 15.0,
            title_font_size: 24.0,
            caption_font_size: 12.5,
            // Neutral Dark Canvas (#18181B - warm deep charcoal)
            background: Color::from_rgb8(24, 24, 27),
            // Authentic Sidebar (#212124 - higher elevated surface)
            surface: Color::from_rgb8(33, 33, 36),
            surface_border: Color::from_rgb8(45, 45, 48),
            // Primary text: clean readable soft white (#ECECF1)
            text: Color::from_rgb8(238, 238, 242),
            // Secondary muted captions (#8E8E93)
            secondary_text: Color::from_rgb8(142, 142, 147),
            placeholder_text: Color::from_rgb8(120, 120, 126),
            accent: Color::from_rgb8(45, 46, 52),
            accent_hover: Color::from_rgb8(55, 57, 64),
            accent_pressed: Color::from_rgb8(38, 39, 44),
            accent_text: Color::from_rgb8(255, 255, 255),
            // Floating Dock & Pill background (#2B2C31)
            secondary_button: Color::from_rgb8(28, 29, 33),
            secondary_button_hover: Color::from_rgb8(38, 40, 46),
            secondary_button_pressed: Color::from_rgb8(24, 25, 28),
            secondary_button_text: Color::from_rgb8(180, 180, 186),
            destructive_button: Color::from_rgb8(70, 30, 30),
            destructive_button_hover: Color::from_rgb8(85, 35, 35),
            destructive_button_pressed: Color::from_rgb8(100, 40, 40),
            destructive_text: Color::from_rgb8(255, 160, 160),
            disabled_button: Color::from_rgb8(30, 30, 30),
            disabled_text: Color::from_rgb8(100, 100, 100),
            // Seamless Work mode input field container
            input_background: Color::from_rgb8(38, 39, 44),
            input_border: Color::from_rgb8(50, 52, 58),
            selection: Color::from_rgba8(37, 99, 235, 80),
            focus_ring: Color::from_rgb8(59, 130, 246),
            ime_underline: Color::from_rgb8(180, 186, 198),
        }
    }

    fn window_config(&self) -> WindowConfig {
        self.ui.window.clone()
    }

    fn shared_view_tree(&mut self) -> Option<ViewTree> {
        Some(
            self.ui
                .view_tree()
                .expect("Agent command center view tree should compile"),
        )
    }

    fn on_event(&mut self, event: &AmeEvent) {
        App::on_event(&mut self.ui, event);
        while let Some(action) = self.ui.take_pending_event() {
            if let Err(err) = self.handle_action(action) {
                eprintln!("Agent command center action failed: {}", err);
            }
        }
    }
}

#[allow(dead_code)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    app::run(AgentCommandCenter::new()?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ame_ui::event::ActionValue;

    fn invoke(app: &mut AgentCommandCenter, name: &str, value: Option<ActionValue>) {
        app.handle_action(HostAction {
            name: name.to_owned(),
            value,
            target: None,
        })
        .unwrap();
    }

    #[test]
    fn mode_toggling_switches_between_chat_and_work() {
        let mut app = AgentCommandCenter::new().unwrap();
        assert!(app.is_work_mode);

        invoke(&mut app, "toggle_mode_chat", None);
        assert!(!app.is_work_mode);
        assert_eq!(app.ui.state("is_chat_mode"), Some(&Value::Bool(true)));

        invoke(&mut app, "toggle_mode_work", None);
        assert!(app.is_work_mode);
        assert_eq!(app.ui.state("is_work_mode"), Some(&Value::Bool(true)));
    }
}
