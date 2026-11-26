//! Render a real `.ame` screen to a PNG through `UiTestHarness`.
//!
//! This exercises the same composed UI + `App::draw_canvas` offscreen path as
//! `render_frame_png`, without opening a window — the headless evidence path
//! used by REQ-546.
//!
//! Usage: headless_frame <file.ame> <output.png> [width] [height]

use ame_ui::{
    app::Viewport,
    testing::UiTestHarness,
};
use std::{error::Error, path::Path};

fn main() -> Result<(), Box<dyn Error>> {
    let args: Vec<String> = std::env::args().collect();
    if args.len() < 3 {
        eprintln!("Usage: headless_frame <file.ame> <output.png> [width] [height]");
        std::process::exit(1);
    }
    let width = args
        .get(3)
        .map(|value| value.parse::<u32>())
        .transpose()?
        .unwrap_or(1100);
    let height = args
        .get(4)
        .map(|value| value.parse::<u32>())
        .transpose()?
        .unwrap_or(720);
    let runtime = ame_ui::lang::compile_file(&args[1])?;
    let mut harness = UiTestHarness::new(
        runtime,
        Viewport {
            width,
            height,
        },
    )
    .map_err(|error| error.to_string())?;
    harness
        .render_frame_png(Path::new(&args[2]))
        .map_err(|error| error.to_string())?;
    println!("Saved headless frame: {}", args[2]);
    Ok(())
}
