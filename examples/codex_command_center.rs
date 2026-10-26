//! Ame Codex Command Center - Autonomous multi-agent developer workbench.
//! Powered entirely by AmeUI with dedicated pages for Agents, Code Review (Diff), Preview, and Settings.

use ame_ui::{
    app::{self, App, WindowConfig},
    event::AmeEvent,
    lang::{AmeRuntime, HostAction, Value, compile},
    theme::Theme,
    view::ViewTree,
};
use vello::peniko::Color;

pub struct AmeCodexApp {
    ui: AmeRuntime,
    active_page: Page,
    active_agent_id: String,
    agent_status_text: String,
    agent_substate: String,
    agent_progress: i64,
    user_prompt: String,
    current_diff_old: String,
    current_diff_new: String,
    terminal_log: String,
    show_command_palette: bool,
    show_new_agent_modal: bool,
    new_task_title: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Agents,
    Diff,
    Preview,
    Settings,
}

impl AmeCodexApp {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let ui = compile(
            "codex_command_center.ame",
            include_str!("codex_command_center.ame"),
        )?;
        let mut app = Self {
            ui,
            active_page: Page::Agents,
            active_agent_id: "agent-102".to_owned(),
            agent_status_text: "Refactoring GPU Ping-Pong Textures".to_owned(),
            agent_substate: "Running cargo test --lib...".to_owned(),
            agent_progress: 68,
            user_prompt: String::new(),
            current_diff_old: "- pub fn render_effects(&mut self) -> Result<(), RenderError>
-     let ping = self.texture_pool.acquire();
-     let pong = self.texture_pool.acquire();".to_owned(),
            current_diff_new: "+ pub fn render_effects_v2(&mut self, depth: u32) -> Result<(), RenderError>
+     let (ping, pong) = self.texture_pool.acquire_dual_ping_pong(depth)?;".to_owned(),
            terminal_log: "[18:42:01] Agent spawned with task #102
[18:42:04] Analyzing GPU slot memory limits
[18:42:08] Modified src/core/effect_plugin.rs (Lines 112-145)
[18:42:15] Executing cargo test --lib...
[18:42:18] Test passed (1,241 tests ok)
[18:42:20] Ready for code review.".to_owned(),
            show_command_palette: false,
            show_new_agent_modal: false,
            new_task_title: String::new(),
        };
        app.sync_bindings()?;
        Ok(app)
    }

    fn sync_bindings(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        let is_agents = self.active_page == Page::Agents;
        let is_diff = self.active_page == Page::Diff;
        let is_preview = self.active_page == Page::Preview;
        let is_settings = self.active_page == Page::Settings;

        self.ui.set_binding("is_agents_page", Value::Bool(is_agents))?;
        self.ui.set_binding("is_diff_page", Value::Bool(is_diff))?;
        self.ui.set_binding("is_preview_page", Value::Bool(is_preview))?;
        self.ui.set_binding("is_settings_page", Value::Bool(is_settings))?;

        self.ui.set_binding("active_page", Value::String(match self.active_page {
            Page::Agents => "agents".to_owned(),
            Page::Diff => "diff".to_owned(),
            Page::Preview => "preview".to_owned(),
            Page::Settings => "settings".to_owned(),
        }))?;

        self.ui.set_binding("active_agent_id", Value::String(self.active_agent_id.clone()))?;
        self.ui.set_binding("agent_status_text", Value::String(self.agent_status_text.clone()))?;
        self.ui.set_binding("agent_substate", Value::String(self.agent_substate.clone()))?;
        self.ui.set_binding("agent_progress", Value::Int(self.agent_progress))?;

        self.ui.set_binding("user_prompt", Value::String(self.user_prompt.clone()))?;
        self.ui.set_binding("current_diff_old", Value::String(self.current_diff_old.clone()))?;
        self.ui.set_binding("current_diff_new", Value::String(self.current_diff_new.clone()))?;
        self.ui.set_binding("terminal_log", Value::String(self.terminal_log.clone()))?;

        self.ui.set_binding("show_command_palette", Value::Bool(self.show_command_palette))?;
        self.ui.set_binding("show_new_agent_modal", Value::Bool(self.show_new_agent_modal))?;
        self.ui.set_binding("new_task_title", Value::String(self.new_task_title.clone()))?;
        Ok(())
    }

    pub fn handle_action(&mut self, action: HostAction) -> Result<(), Box<dyn std::error::Error>> {
        match action.name.as_str() {
            "nav_agents" => {
                self.active_page = Page::Agents;
            }
            "nav_diff" => {
                self.active_page = Page::Diff;
            }
            "nav_preview" => {
                self.active_page = Page::Preview;
            }
            "nav_settings" => {
                self.active_page = Page::Settings;
            }
            "toggle_palette" => {
                self.show_command_palette = !self.show_command_palette;
            }
            "open_new_agent_modal" => {
                self.show_new_agent_modal = true;
            }
            "close_new_agent_modal" => {
                self.show_new_agent_modal = false;
            }
            "submit_prompt" => {
                if !self.new_task_title.is_empty() {
                    self.terminal_log.push_str(&format!("
[18:50:00] Spawned Agent: {}", self.new_task_title));
                    self.new_task_title.clear();
                    self.show_new_agent_modal = false;
                } else if !self.user_prompt.is_empty() {
                    self.terminal_log.push_str(&format!("
[18:50:05] User Instruction: {}", self.user_prompt));
                    self.user_prompt.clear();
                }
            }
            "approve_diff" => {
                self.terminal_log.push_str("
[18:50:10] Code changes approved & merged into main branch!");
                self.active_page = Page::Agents;
            }
            "reject_diff" => {
                self.terminal_log.push_str("
[18:50:12] Code changes rejected. Requesting agent revision...");
                self.active_page = Page::Agents;
            }
            _ => {}
        }
        self.sync_bindings()?;
        Ok(())
    }
}

impl App for AmeCodexApp {
    fn content_max_width(&self) -> Option<f32> {
        None
    }

    fn theme(&self) -> Theme {
        Theme {
            panel_radius: 8.0,
            panel_padding_x: 12.0,
            panel_padding_y: 8.0,
            control_radius: 6.0,
            input_radius: 6.0,
            background: Color::from_rgb8(10, 11, 14),
            surface: Color::from_rgb8(18, 20, 24),
            surface_border: Color::from_rgb8(38, 42, 50),
            text: Color::from_rgb8(240, 242, 245),
            secondary_text: Color::from_rgb8(150, 156, 168),
            placeholder_text: Color::from_rgb8(100, 106, 118),
            accent: Color::from_rgb8(0, 240, 255),
            accent_hover: Color::from_rgb8(40, 245, 255),
            accent_pressed: Color::from_rgb8(0, 210, 230),
            accent_text: Color::from_rgb8(10, 11, 14),
            secondary_button: Color::from_rgb8(26, 29, 35),
            secondary_button_hover: Color::from_rgb8(36, 40, 48),
            secondary_button_pressed: Color::from_rgb8(46, 51, 61),
            secondary_button_text: Color::from_rgb8(230, 233, 240),
            destructive_button: Color::from_rgb8(60, 25, 28),
            destructive_button_hover: Color::from_rgb8(80, 32, 36),
            destructive_button_pressed: Color::from_rgb8(100, 38, 43),
            destructive_text: Color::from_rgb8(255, 140, 140),
            disabled_button: Color::from_rgb8(28, 30, 36),
            disabled_text: Color::from_rgb8(80, 85, 96),
            input_background: Color::from_rgb8(14, 15, 18),
            input_border: Color::from_rgb8(45, 50, 60),
            selection: Color::from_rgba8(0, 240, 255, 90),
            focus_ring: Color::from_rgb8(0, 240, 255),
        }
    }

    fn window_config(&self) -> WindowConfig {
        self.ui.window.clone()
    }

    fn shared_view_tree(&mut self) -> Option<ViewTree> {
        Some(self.ui.view_tree().expect("Codex workspace view tree should compile"))
    }

    fn on_event(&mut self, event: &AmeEvent) {
        App::on_event(&mut self.ui, event);
        while let Some(action) = self.ui.take_pending_event() {
            if let Err(err) = self.handle_action(action) {
                eprintln!("Ame Codex action failed: {}", err);
            }
        }
    }
}

#[allow(dead_code)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    app::run(AmeCodexApp::new()?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ame_ui::event::ActionValue;

    fn invoke(app: &mut AmeCodexApp, name: &str, value: Option<ActionValue>) {
        app.handle_action(HostAction {
            name: name.to_owned(),
            value,
            target: None,
        })
        .unwrap();
    }

    #[test]
    fn page_navigation_switches_active_page_and_updates_bindings() {
        let mut app = AmeCodexApp::new().unwrap();
        assert_eq!(app.active_page, Page::Agents);
        assert_eq!(app.ui.state("is_agents_page"), Some(&Value::Bool(true)));

        // Navigate to Diff page
        invoke(&mut app, "nav_diff", None);
        assert_eq!(app.active_page, Page::Diff);
        assert_eq!(app.ui.state("is_diff_page"), Some(&Value::Bool(true)));
        assert_eq!(app.ui.state("is_agents_page"), Some(&Value::Bool(false)));

        // Navigate to In-App Preview page
        invoke(&mut app, "nav_preview", None);
        assert_eq!(app.active_page, Page::Preview);
        assert_eq!(app.ui.state("is_preview_page"), Some(&Value::Bool(true)));

        // Navigate to Settings page
        invoke(&mut app, "nav_settings", None);
        assert_eq!(app.active_page, Page::Settings);
        assert_eq!(app.ui.state("is_settings_page"), Some(&Value::Bool(true)));

        // Return to Agents page
        invoke(&mut app, "nav_agents", None);
        assert_eq!(app.active_page, Page::Agents);
        assert_eq!(app.ui.state("is_agents_page"), Some(&Value::Bool(true)));
    }

    #[test]
    fn command_palette_and_new_agent_modal_toggle_cleanly() {
        let mut app = AmeCodexApp::new().unwrap();
        assert!(!app.show_command_palette);
        assert!(!app.show_new_agent_modal);

        // Toggle Command Palette
        invoke(&mut app, "toggle_palette", None);
        assert!(app.show_command_palette);

        // Open New Agent Modal
        invoke(&mut app, "open_new_agent_modal", None);
        assert!(app.show_new_agent_modal);

        // Close New Agent Modal
        invoke(&mut app, "close_new_agent_modal", None);
        assert!(!app.show_new_agent_modal);
    }
}
