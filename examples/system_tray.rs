//! System-tray icon, menu, restore, and close-to-tray example.

use ame_ui::{
    SystemTrayConfig, TrayMenuItem,
    app::App,
    view::{Text, View},
};

struct TrayDemo {
    message: String,
    quit_requested: bool,
}

impl App for TrayDemo {
    fn system_tray(&self) -> Option<SystemTrayConfig> {
        let mut rgba = Vec::with_capacity(24 * 24 * 4);
        for y in 0..24 {
            for x in 0..24 {
                let dx = x - 12;
                let dy = y - 12;
                let inside = dx * dx + dy * dy <= 10 * 10;
                rgba.extend_from_slice(if inside {
                    &[255, 112, 48, 255]
                } else {
                    &[0, 0, 0, 0]
                });
            }
        }
        Some(SystemTrayConfig::new(
            "Ame UI tray example",
            rgba,
            24,
            24,
            vec![
                TrayMenuItem::new("status", "Show status"),
                TrayMenuItem::new("quit", "Quit"),
            ],
        ))
    }

    fn close_to_tray(&self) -> bool {
        true
    }

    fn on_tray_icon_activated(&mut self) {
        self.message = "Restored from the system tray.".to_owned();
    }

    fn on_tray_menu_action(&mut self, id: &str) {
        match id {
            "status" => self.message = "The tray menu reached the host app.".to_owned(),
            "quit" => self.quit_requested = true,
            _ => {}
        }
    }

    fn exit_requested(&self) -> bool {
        self.quit_requested
    }

    fn view(&mut self) -> View {
        Text(&self.message)
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    ame_ui::app::run(TrayDemo {
        message: "Close the window to hide it in the system tray.".to_owned(),
        quit_requested: false,
    })?;
    Ok(())
}
