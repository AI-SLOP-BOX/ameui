//! Standalone clipboard readback diagnostic used by palette E2E.
//! Read-only verification tool: no app-side hook, no writes, just stdout text.

use ame_ui::Clipboard;

fn main() {
    match Clipboard::new().and_then(|mut clipboard| clipboard.read_text()) {
        Ok(Some(text)) => println!("{text}"),
        Ok(None) => {
            eprintln!("clipboard has no text");
            std::process::exit(2);
        }
        Err(error) => {
            eprintln!("clipboard read failed: {error}");
            std::process::exit(1);
        }
    }
}
