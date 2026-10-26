//! Native menu-bar wiring on macOS and Windows.
//! On Linux, the current winit backend cannot attach GTK menus to its window.

use ame_ui::{
    NativeMenu, NativeMenuItem,
    app::App,
    view::{Text, View},
};

struct MenuDemo {
    message: String,
}

impl App for MenuDemo {
    fn native_menus(&self) -> Vec<NativeMenu> {
        vec![NativeMenu::new(
            "File",
            vec![
                NativeMenuItem::new("file.new", "New Project"),
                NativeMenuItem::new("file.close", "Close Project"),
            ],
        )]
    }

    fn on_native_menu_action(&mut self, id: &str) {
        self.message = match id {
            "file.new" => "New Project selected".to_owned(),
            "file.close" => "Close Project selected".to_owned(),
            _ => return,
        };
    }

    fn view(&mut self) -> View {
        Text(&self.message)
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    ame_ui::app::run(MenuDemo {
        message: "Choose a command from the native File menu.".to_owned(),
    })?;
    Ok(())
}
