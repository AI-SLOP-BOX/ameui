//! REQ-049 residual (custom cursor DSL connection): the .ame window declares
//! `cursor: "pencil"` and the host registers the pixels through the App
//! trait's `custom_cursors()` hook. The window pump creates the winit
//! CustomCursor at startup from the same name; no filesystem or platform
//! image dependency exists in the DSL.

use ame_ui::{
    app::{self, App, CustomCursorSpec, WindowConfig},
    event::AmeEvent,
    lang::{AmeRuntime, compile},
    view::ViewTree,
};

struct CustomCursorApp {
    ui: AmeRuntime,
}

impl CustomCursorApp {
    fn new() -> Result<Self, Box<dyn std::error::Error>> {
        Ok(Self {
            ui: compile("custom_cursor.ame", include_str!("custom_cursor.ame"))
                .map_err(|error| Box::new(error) as Box<dyn std::error::Error>)?,
        })
    }
}

/// Procedural pencil glyph: a 16x16 RGBA image with a dark tip, orange body,
/// and transparent background. No filesystem or platform image dependency.
fn pencil_rgba() -> Vec<u8> {
    let mut rgba = vec![0u8; 16 * 16 * 4];
    for y in 0..16u16 {
        for x in 0..16u16 {
            let idx = usize::from(y * 16 + x) * 4;
            let on_diag = x >= 4 && y <= 14 && x >= 14 - y;
            let tip = x >= 10 && y <= 4 && x < (14 - y);
            let eraser = x < 6 && y <= 3 && x >= 2 && y <= 3;
            let (r, g, b, a) = if tip {
                (30, 30, 30, 255)
            } else if eraser {
                (220, 60, 60, 255)
            } else if on_diag {
                (240, 160, 40, 255)
            } else {
                (0, 0, 0, 0)
            };
            rgba[idx..idx + 4].copy_from_slice(&[r, g, b, a]);
        }
    }
    rgba
}

impl App for CustomCursorApp {
    fn window_config(&self) -> WindowConfig {
        self.ui.window.clone()
    }

    fn custom_cursors(&self) -> Vec<CustomCursorSpec> {
        vec![CustomCursorSpec {
            name: "pencil".to_owned(),
            rgba: pencil_rgba(),
            width: 16,
            height: 16,
            hotspot_x: 0,
            hotspot_y: 15,
        }]
    }

    fn shared_view_tree(&mut self) -> Option<ViewTree> {
        self.ui.view_tree().ok()
    }

    fn on_event(&mut self, event: &AmeEvent) {
        App::on_event(&mut self.ui, event);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_cursor_name_flows_through_the_window_config() {
        let app = CustomCursorApp::new().expect("app builds");
        assert_eq!(
            app.window_config().default_cursor.as_deref(),
            Some("pencil")
        );
        let specs = app.custom_cursors();
        assert_eq!(specs.len(), 1);
        specs[0].validate().expect("pencil spec validates");
    }
}

#[allow(dead_code)]
fn main() -> Result<(), Box<dyn std::error::Error>> {
    app::run(CustomCursorApp::new()?)?;
    Ok(())
}
