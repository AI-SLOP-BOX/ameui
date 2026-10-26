//! Ame Codex Command Center - Exact OpenAI Codex Desktop Interface Reproduction.
//! Replaces all emoji and crude buttons with precision inline SVG vector icons,
//! accurate pill containers, smooth dark-charcoal hierarchy, and floating work dock.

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

    fn theme(&self) -> Theme {
        Theme {
            panel_radius: 10.0,
            panel_padding_x: 12.0,
            panel_padding_y: 8.0,
            control_radius: 16.0,
            input_radius: 12.0,
            // Accurate ChatGPT Dark Palette (Warm dark charcoal, subtle borders)
            background: Color::from_rgb8(23, 23, 23),
            surface: Color::from_rgb8(33, 33, 33),
            surface_border: Color::from_rgb8(44, 44, 44),
            text: Color::from_rgb8(236, 236, 236),
            secondary_text: Color::from_rgb8(166, 166, 166),
            placeholder_text: Color::from_rgb8(130, 130, 130),
            // Blue pill accent matching the screenshot "続け" button (#2563EB)
            accent: Color::from_rgb8(37, 99, 235),
            accent_hover: Color::from_rgb8(59, 130, 246),
            accent_pressed: Color::from_rgb8(29, 78, 216),
            accent_text: Color::from_rgb8(255, 255, 255),
            // Discreet secondary pill button
            secondary_button: Color::from_rgb8(36, 36, 36),
            secondary_button_hover: Color::from_rgb8(46, 46, 46),
            secondary_button_pressed: Color::from_rgb8(56, 56, 56),
            secondary_button_text: Color::from_rgb8(218, 218, 218),
            destructive_button: Color::from_rgb8(70, 30, 30),
            destructive_button_hover: Color::from_rgb8(85, 35, 35),
            destructive_button_pressed: Color::from_rgb8(100, 40, 40),
            destructive_text: Color::from_rgb8(255, 160, 160),
            disabled_button: Color::from_rgb8(30, 30, 30),
            disabled_text: Color::from_rgb8(100, 100, 100),
            input_background: Color::from_rgb8(38, 38, 38),
            input_border: Color::from_rgb8(48, 48, 48),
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
