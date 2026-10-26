//! Ame Codex Command Center - Exact OpenAI Codex Desktop Interface Reproduction.
//! Features Noto Sans font family, accurate sidebar/chat canvas contrast,
//! full vertical space utilization, and precision inline SVG vector icons.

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
    active_view: ViewMode,
    active_project: String,
    active_thread: String,
    work_prompt: String,
    task_status_title: String,
    task_status_desc: String,
    response_text: String,
    diff_old: String,
    diff_new: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewMode {
    Chat,
    Diff,
    Browser,
}

impl AmeCodexApp {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let ui = compile(
            "codex_command_center.ame",
            include_str!("codex_command_center.ame"),
        )?;
        let mut app = Self {
            ui,
            active_view: ViewMode::Chat,
            active_project: "yureru".to_owned(),
            active_thread: "レビューして問題を修正".to_owned(),
            work_prompt: String::new(),
            task_status_title: "5s作業中".to_owned(),
            task_status_desc: "Checking desktop compact layout".to_owned(),
            response_text: "の「次のコンテンツ」ボタンに集約しています。このボタンからは必ずキュータブを開くようにしました。\n\nプレゼンテーション全体の静的解析と差分チェックは通っています。".to_owned(),
            diff_old: "- pub fn render_queue() {\n-     open_tab(\"queue\");\n- }".to_owned(),
            diff_new: "+ pub fn render_queue_v2() {\n+     open_queue_tab_strictly();\n+ }".to_owned(),
        };
        app.sync_bindings()?;
        Ok(app)
    }

    fn sync_bindings(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.ui.set_binding("is_chat_view", Value::Bool(self.active_view == ViewMode::Chat))?;
        self.ui.set_binding("is_diff_view", Value::Bool(self.active_view == ViewMode::Diff))?;
        self.ui.set_binding("is_browser_view", Value::Bool(self.active_view == ViewMode::Browser))?;

        self.ui.set_binding("active_project", Value::String(self.active_project.clone()))?;
        self.ui.set_binding("active_thread", Value::String(self.active_thread.clone()))?;
        self.ui.set_binding("work_prompt", Value::String(self.work_prompt.clone()))?;
        self.ui.set_binding("task_status_title", Value::String(self.task_status_title.clone()))?;
        self.ui.set_binding("task_status_desc", Value::String(self.task_status_desc.clone()))?;
        self.ui.set_binding("response_text", Value::String(self.response_text.clone()))?;
        self.ui.set_binding("diff_old", Value::String(self.diff_old.clone()))?;
        self.ui.set_binding("diff_new", Value::String(self.diff_new.clone()))?;
        Ok(())
    }

    pub fn handle_action(&mut self, action: HostAction) -> Result<(), Box<dyn std::error::Error>> {
        match action.name.as_str() {
            "tab_chat" => self.active_view = ViewMode::Chat,
            "tab_diff" => self.active_view = ViewMode::Diff,
            "tab_browser" => self.active_view = ViewMode::Browser,

            "select_thread_yureru" => {
                self.active_project = "yureru".to_owned();
                self.active_thread = "レビューして問題を修正".to_owned();
            }
            "select_thread_scroll" => {
                self.active_project = "無題".to_owned();
                self.active_thread = "Scroll Reverserを設定".to_owned();
            }
            "select_thread_safari" => {
                self.active_project = "無題".to_owned();
                self.active_thread = "Safariのターミナル制限を解除".to_owned();
            }
            "select_thread_kagari_review" => {
                self.active_project = "Kagari".to_owned();
                self.active_thread = "レビューを依頼する".to_owned();
            }
            "select_thread_kagari_app" => {
                self.active_project = "Kagari".to_owned();
                self.active_thread = "computeruseを使ってアプリを作成".to_owned();
            }
            "select_thread_hirari" => {
                self.active_project = "Hirari".to_owned();
                self.active_thread = "Remove unreachable C++ tests".to_owned();
            }

            "click_continue" => {
                self.response_text.push_str("\n\n追加のテストスイートを実行し、全コンポーネントが正常にパスしました。");
            }
            "submit_work" => {
                if !self.work_prompt.is_empty() {
                    self.task_status_title = "1s作業中".to_owned();
                    self.task_status_desc = format!("Processing: {}", self.work_prompt);
                    self.response_text.push_str(&format!("\n\nユーザー指示: {}\n処理を開始しました。", self.work_prompt));
                    self.work_prompt.clear();
                }
            }
            "apply_now" => {
                self.active_view = ViewMode::Chat;
                self.task_status_title = "完了".to_owned();
                self.task_status_desc = "変更をローカルファイルに反映しました".to_owned();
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

    /// Primary font family requested: Noto Sans (fallback CJK JP)
    fn font_family(&self) -> Option<&str> {
        Some("Noto Sans")
    }

    fn theme(&self) -> Theme {
        Theme {
            panel_radius: 8.0,
            panel_padding_x: 10.0,
            panel_padding_y: 6.0,
            control_radius: 8.0,
            input_radius: 8.0,
            // Main canvas background (#18181B - warm deep dark charcoal)
            background: Color::from_rgb8(24, 24, 27),
            // Sidebar background (#212124 - clearly distinct higher surface)
            surface: Color::from_rgb8(33, 33, 36),
            surface_border: Color::from_rgb8(45, 45, 48),
            // High visibility primary text
            text: Color::from_rgb8(242, 242, 245),
            // Subdued clean secondary text (#8E8E93)
            secondary_text: Color::from_rgb8(142, 142, 147),
            placeholder_text: Color::from_rgb8(120, 120, 126),
            // Blue pill accent (#2563EB)
            accent: Color::from_rgb8(37, 99, 235),
            accent_hover: Color::from_rgb8(59, 130, 246),
            accent_pressed: Color::from_rgb8(29, 78, 216),
            accent_text: Color::from_rgb8(255, 255, 255),
            // Active thread & secondary button pill (#2F3034)
            secondary_button: Color::from_rgb8(47, 48, 52),
            secondary_button_hover: Color::from_rgb8(56, 58, 63),
            secondary_button_pressed: Color::from_rgb8(42, 43, 47),
            secondary_button_text: Color::from_rgb8(235, 235, 240),
            destructive_button: Color::from_rgb8(70, 30, 30),
            destructive_button_hover: Color::from_rgb8(85, 35, 35),
            destructive_button_pressed: Color::from_rgb8(100, 40, 40),
            destructive_text: Color::from_rgb8(255, 160, 160),
            disabled_button: Color::from_rgb8(30, 30, 30),
            disabled_text: Color::from_rgb8(100, 100, 100),
            input_background: Color::from_rgb8(34, 34, 37),
            input_border: Color::from_rgb8(48, 48, 52),
            selection: Color::from_rgba8(37, 99, 235, 80),
            focus_ring: Color::from_rgb8(59, 130, 246),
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
    fn thread_switching_updates_active_project_and_thread() {
        let mut app = AmeCodexApp::new().unwrap();
        assert_eq!(app.active_project, "yureru");

        invoke(&mut app, "select_thread_kagari_app", None);
        assert_eq!(app.active_project, "Kagari");
        assert_eq!(app.active_thread, "computeruseを使ってアプリを作成");

        invoke(&mut app, "tab_diff", None);
        assert_eq!(app.active_view, ViewMode::Diff);
        assert_eq!(app.ui.state("is_diff_view"), Some(&Value::Bool(true)));
    }
}
