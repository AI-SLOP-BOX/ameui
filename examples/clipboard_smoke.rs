//! Opt-in real OS clipboard smoke check (`AMEUI_PLATFORM_SMOKE=1`).
//!
//! Run on a logged-in desktop session with:
//! `AMEUI_PLATFORM_SMOKE=1 cargo run --example clipboard_smoke`.

use ame_ui::clipboard::Clipboard;
use std::time::{SystemTime, UNIX_EPOCH};

fn is_missing_helper(message: &str) -> bool {
    message.contains("neither wl-copy nor xclip")
        || message.contains("unavailable on this platform")
}

fn main() {
    if let Err(error) = run() {
        eprintln!("clipboard smoke failed: {error}");
        std::process::exit(1);
    }
}

fn run() -> Result<(), String> {
    if std::env::var_os("AMEUI_PLATFORM_SMOKE").is_none() {
        println!("clipboard smoke skipped (set AMEUI_PLATFORM_SMOKE=1)");
        return Ok(());
    }
    let nonce = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or(0);
    let mut clipboard = Clipboard::new()?;
    let mut verified = vec!["text"];
    let mut skipped: Vec<&str> = Vec::new();

    let text = format!("AmeUI clipboard smoke {nonce}");
    clipboard.write_text(&text)?;
    if clipboard.read_text()?.as_deref() != Some(text.as_str()) {
        return Err("plain-text clipboard round trip mismatch".to_string());
    }

    let html = format!("<p><b>AmeUI</b> HTML smoke {nonce}</p>");
    clipboard.write_html(&html)?;
    let read_html = clipboard
        .read_html()?
        .ok_or_else(|| "HTML clipboard flavor was not readable".to_string())?;
    if !read_html.contains(&format!("HTML smoke {nonce}")) {
        return Err(format!("HTML clipboard round trip mismatch: {read_html:?}"));
    }
    let fallback = clipboard
        .read_text()?
        .ok_or_else(|| "HTML clipboard plain-text fallback was missing".to_string())?;
    if !fallback.contains(&format!("HTML smoke {nonce}")) {
        return Err(format!("HTML plain-text fallback mismatch: {fallback:?}"));
    }
    verified.push("html");

    let rtf = format!("{{\\rtf1\\ansi \\b AmeUI\\b0{{}} RTF smoke {nonce}\\par}}");
    match clipboard.write_rtf(&rtf) {
        Ok(()) => {
            let read_rtf = clipboard
                .read_rtf()?
                .ok_or_else(|| "RTF clipboard flavor was not readable".to_string())?;
            if read_rtf != rtf {
                return Err(format!("RTF clipboard round trip mismatch: {read_rtf:?}"));
            }
            if !cfg!(target_os = "linux") {
                let fallback = clipboard
                    .read_text()?
                    .ok_or_else(|| "RTF clipboard plain-text fallback was missing".to_string())?;
                if !fallback.contains(&format!("RTF smoke {nonce}")) {
                    return Err(format!("RTF plain-text fallback mismatch: {fallback:?}"));
                }
            }
            verified.push("rtf");
        }
        Err(error) if is_missing_helper(&error) => skipped.push("rtf"),
        Err(error) => return Err(error),
    }

    #[cfg(target_os = "linux")]
    {
        let primary_text = format!("AmeUI primary selection smoke {nonce}");
        match ame_ui::platform::write_native_primary_selection(&primary_text) {
            Ok(()) => {
                let read = ame_ui::platform::read_native_primary_selection()?;
                if read.as_deref() != Some(primary_text.as_str()) {
                    return Err(format!("PRIMARY selection round trip mismatch: {read:?}"));
                }
                verified.push("primary");
            }
            Err(error) if is_missing_helper(&error) => skipped.push("primary"),
            Err(error) => return Err(error),
        }
    }

    println!(
        "{}",
        serde_json::json!({
            "clipboard_smoke": "ok",
            "verified": verified,
            "skipped": skipped,
            "os": std::env::consts::OS,
        })
    );
    Ok(())
}
