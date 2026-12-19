//! A compact raster-editor UI exercise built in `.ame`.
//! All document operations are intentionally visual prototypes; the example
//! exists to exercise dense desktop composition, navigation, resizing and IME.

use ame_ui::{
    app::{self, App, WindowConfig},
    event::{ActionValue, AmeEvent},
    lang::{AmeRuntime, HostAction, Value, compile},
    theme::Theme,
    view::ViewTree,
};
use vello::peniko::Color;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Screen {
    Editor,
    Export,
    Settings,
}

pub struct RasterStudio {
    ui: AmeRuntime,
    screen: Screen,
    compact: bool,
    compact_short: bool,
    compact_medium: bool,
    show_status: bool,
    selected_tool: &'static str,
    show_properties: bool,
    layer_name: String,
    search: String,
    zoom: String,
    hex_color: String,
}

impl RasterStudio {
    pub fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let mut app = Self {
            ui: compile("raster_studio.ame", include_str!("raster_studio.ame"))?,
            screen: Screen::Editor,
            compact: false,
            compact_short: false,
            compact_medium: true,
            show_status: true,
            selected_tool: "Move",
            show_properties: true,
            layer_name: "Aurora — hero artwork".to_owned(),
            search: String::new(),
            zoom: "22.0%".to_owned(),
            hex_color: "#E88A78".to_owned(),
        };
        app.sync_bindings()?;
        Ok(app)
    }

    fn sync_bindings(&mut self) -> Result<(), Box<dyn std::error::Error>> {
        self.ui.set_binding("compact", Value::Bool(self.compact))?;
        self.ui
            .set_binding("compact_short", Value::Bool(self.compact_short))?;
        self.ui
            .set_binding("compact_medium", Value::Bool(self.compact_medium))?;
        self.ui
            .set_binding("show_status", Value::Bool(self.show_status))?;
        self.ui
            .set_binding("editor_page", Value::Bool(self.screen == Screen::Editor))?;
        self.ui
            .set_binding("export_page", Value::Bool(self.screen == Screen::Export))?;
        self.ui.set_binding(
            "settings_page",
            Value::Bool(self.screen == Screen::Settings),
        )?;
        self.ui.set_binding(
            "selected_tool",
            Value::String(self.selected_tool.to_owned()),
        )?;
        for (name, tool) in [
            ("tool_move_active", "Move"),
            ("tool_select_active", "Select"),
            ("tool_brush_active", "Brush"),
            ("tool_type_active", "Type"),
            ("tool_shape_active", "Shape"),
            ("tool_hand_active", "Hand"),
        ] {
            self.ui
                .set_binding(name, Value::Bool(self.selected_tool == tool))?;
        }
        self.ui
            .set_binding("show_properties", Value::Bool(self.show_properties))?;
        self.ui
            .set_binding("layer_name", Value::String(self.layer_name.clone()))?;
        self.ui
            .set_binding("search", Value::String(self.search.clone()))?;
        self.ui
            .set_binding("zoom", Value::String(self.zoom.clone()))?;
        self.ui
            .set_binding("hex_color", Value::String(self.hex_color.clone()))?;
        Ok(())
    }

    fn handle_action(&mut self, action: HostAction) -> Result<(), Box<dyn std::error::Error>> {
        match (action.name.as_str(), action.value) {
            ("go_editor", _) => self.screen = Screen::Editor,
            ("go_export", _) => self.screen = Screen::Export,
            ("go_settings", _) => self.screen = Screen::Settings,
            ("tool_move", _) => self.selected_tool = "Move",
            ("tool_select", _) => self.selected_tool = "Select",
            ("tool_brush", _) => self.selected_tool = "Brush",
            ("tool_type", _) => self.selected_tool = "Type",
            ("tool_shape", _) => self.selected_tool = "Shape",
            ("tool_hand", _) => self.selected_tool = "Hand",
            ("choose_tool", _) => self.selected_tool = "Move",
            ("layer_changed", Some(ActionValue::Text(value))) => self.layer_name = value,
            ("search_changed", Some(ActionValue::Text(value))) => self.search = value,
            ("zoom_changed", Some(ActionValue::Text(value))) => self.zoom = value,
            ("color_changed", Some(ActionValue::Text(value))) => self.hex_color = value,
            ("toggle_properties", _) => self.show_properties = !self.show_properties,
            ("create_document", _) => {
                self.screen = Screen::Editor;
                self.layer_name = "Untitled artwork".to_owned();
            }
            ("export_document", _) => self.screen = Screen::Export,
            _ => {}
        }
        self.sync_bindings()
    }
}

impl App for RasterStudio {
    fn theme(&self) -> Theme {
        // A neutral charcoal workspace with neutral restrained blue focus.
        Theme {
            density: ame_ui::theme::UiDensity::Standard,
            body_font_size: 13.0,
            title_font_size: 20.0,
            caption_font_size: 11.0,
            panel_radius: 5.0,
            panel_padding_x: 12.0,
            panel_padding_y: 10.0,
            control_radius: 4.0,
            input_radius: 4.0,
            background: Color::from_rgb8(28, 29, 32),
            surface: Color::from_rgb8(39, 40, 44),
            surface_border: Color::from_rgb8(54, 56, 61),
            text: Color::from_rgb8(232, 233, 237),
            secondary_text: Color::from_rgb8(157, 160, 168),
            placeholder_text: Color::from_rgb8(119, 122, 130),
            accent: Color::from_rgb8(71, 139, 245),
            accent_hover: Color::from_rgb8(91, 154, 255),
            accent_pressed: Color::from_rgb8(48, 114, 216),
            accent_text: Color::from_rgb8(255, 255, 255),
            secondary_button: Color::from_rgb8(49, 51, 56),
            secondary_button_hover: Color::from_rgb8(62, 65, 71),
            secondary_button_pressed: Color::from_rgb8(70, 73, 80),
            secondary_button_text: Color::from_rgb8(220, 222, 228),
            destructive_button: Color::from_rgb8(69, 43, 45),
            destructive_button_hover: Color::from_rgb8(84, 49, 52),
            destructive_button_pressed: Color::from_rgb8(98, 52, 55),
            destructive_text: Color::from_rgb8(255, 166, 166),
            disabled_button: Color::from_rgb8(45, 46, 50),
            disabled_text: Color::from_rgb8(112, 114, 120),
            input_background: Color::from_rgb8(30, 31, 34),
            input_border: Color::from_rgb8(63, 65, 71),
            selection: Color::from_rgba8(71, 139, 245, 92),
            focus_ring: Color::from_rgb8(104, 164, 255),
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
                .expect("checked raster studio screen compiles"),
        )
    }

    fn on_event(&mut self, event: &AmeEvent) {
        if let AmeEvent::Resized { width, height } = event {
            let compact = *width < 900;
            let short = *height < 560;
            let medium = *height < 720;
            let show_status = !compact || *height >= 760;
            if (compact, short, medium, show_status)
                != (
                    self.compact,
                    self.compact_short,
                    self.compact_medium,
                    self.show_status,
                )
            {
                self.compact = compact;
                self.compact_short = short;
                self.compact_medium = medium;
                self.show_status = show_status;
                let _ = self.sync_bindings();
            }
        }
        App::on_event(&mut self.ui, event);
        while let Some(action) = self.ui.take_pending_event() {
            if let Err(error) = self.handle_action(action) {
                eprintln!("studio action failed: {error}");
            }
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    app::run(RasterStudio::new()?)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn invoke(app: &mut RasterStudio, name: &str, value: Option<ActionValue>) {
        app.handle_action(HostAction {
            name: name.to_owned(),
            value,
            target: None,
        })
        .unwrap();
    }

    #[test]
    fn navigation_switches_between_editor_export_and_settings_screens() {
        let mut app = RasterStudio::new().unwrap();
        assert_eq!(app.screen, Screen::Editor);
        invoke(&mut app, "go_export", None);
        assert_eq!(app.ui.state("export_page"), Some(&Value::Bool(true)));
        invoke(&mut app, "go_settings", None);
        assert_eq!(app.ui.state("settings_page"), Some(&Value::Bool(true)));
        invoke(&mut app, "go_editor", None);
        assert_eq!(app.ui.state("editor_page"), Some(&Value::Bool(true)));
    }

    #[test]
    fn text_input_bindings_accept_ime_committed_unicode_and_resize_compacts_layout() {
        let mut app = RasterStudio::new().unwrap();
        invoke(
            &mut app,
            "layer_changed",
            Some(ActionValue::Text("日本語のレイヤー名 — 光".to_owned())),
        );
        assert_eq!(
            app.ui.state("layer_name"),
            Some(&Value::String("日本語のレイヤー名 — 光".to_owned()))
        );

        app.on_event(&AmeEvent::Resized {
            width: 700,
            height: 560,
        });
        assert_eq!(app.ui.state("compact"), Some(&Value::Bool(true)));
        app.on_event(&AmeEvent::Resized {
            width: 980,
            height: 680,
        });
        assert_eq!(app.ui.state("compact"), Some(&Value::Bool(false)));
    }
}
