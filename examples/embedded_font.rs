//! Embed and use an application-owned font through Ame's public Rust API.

use ame_ui::{
    FontRegistry,
    app::{App, WindowConfig},
    theme::Theme,
    view::{Easing, StackAxis, View},
};

struct FontDemo {
    fonts: FontRegistry,
    family: String,
}

impl App for FontDemo {
    fn window_config(&self) -> WindowConfig {
        WindowConfig {
            title: "Ame Embedded Font".into(),
            width: 620.0,
            height: 300.0,
            ..WindowConfig::default()
        }
    }

    fn theme(&self) -> Theme {
        Theme::dark()
    }

    fn font_family(&self) -> Option<&str> {
        Some(&self.family)
    }

    fn font_data(&self) -> Vec<&[u8]> {
        self.fonts.font_data()
    }

    fn view(&mut self) -> View {
        View::Stack {
            axis: StackAxis::Vertical,
            spacing: 12,
            children: vec![
                View::Title("Embedded font registration".into()),
                View::Text(format!("This text uses {}.", self.family)),
                View::Text("0123456789  ABCDEFGHIJKLMNOPQRSTUVWXYZ".into()),
                View::Text("A navigation page transition helper is also available.".into())
                    .navigation_page(true, 560, 240, Easing::EaseOutCubic),
            ],
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut fonts = FontRegistry::default();
    let families = fonts.load_font(include_bytes!(
        "../tests/fixtures/fonts/FiraMono-Medium.ttf"
    ))?;
    let family = families
        .into_iter()
        .find(|family| family == "Fira Mono")
        .ok_or("fixture font did not expose the expected family")?;
    let app = FontDemo { fonts, family };
    ame_ui::app::run(app)?;
    Ok(())
}
