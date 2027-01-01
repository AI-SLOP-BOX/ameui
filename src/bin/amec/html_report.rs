use ame_ui::atomic_file::atomic_write;
use std::path::{Path, PathBuf};

fn escape_html(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0] as u32;
        let b1 = chunk.get(1).copied().unwrap_or(0) as u32;
        let b2 = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (b0 << 16) | (b1 << 8) | b2;
        out.push(TABLE[((triple >> 18) & 0x3f) as usize] as char);
        out.push(TABLE[((triple >> 12) & 0x3f) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 0x3f) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn image_data_uri(path: &Path) -> Option<String> {
    const MAX_REPORT_IMAGE_BYTES: u64 = 16 * 1024 * 1024;
    if std::fs::metadata(path).ok()?.len() > MAX_REPORT_IMAGE_BYTES {
        return None;
    }
    let bytes = crate::io_guard::read_bytes_bounded(path, MAX_REPORT_IMAGE_BYTES as usize).ok()?;
    let mime = match path
        .extension()
        .and_then(|e| e.to_str())
        .map(|s| s.to_ascii_lowercase())
        .as_deref()
    {
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("svg") => "image/svg+xml",
        _ => "image/png",
    };
    Some(format!("data:{mime};base64,{}", encode_base64(&bytes)))
}

fn collect_failed_assertions(value: &serde_json::Value) -> Vec<String> {
    let mut failures = Vec::new();
    for (flag_key, label) in [
        ("visual_center_assertions_passed", "visual_center"),
        ("bounds_assertions_passed", "bounds"),
        ("region_color_assertions_passed", "region_color"),
        ("text_assertions_passed", "text"),
        ("focus_assertions_passed", "focus"),
        ("target_state_assertions_passed", "target_state"),
        ("state_assertions_passed", "state"),
        ("size_range_assertions_passed", "size_range"),
        ("cursor_assertions_passed", "cursor"),
        ("ime_cursor_area_assertions_passed", "ime_cursor_area"),
        ("ime_input_assertions_passed", "ime_input"),
        ("window_title_assertions_passed", "window_title"),
        ("motion_assertions_passed", "motion"),
        ("settled_assertions_passed", "settled"),
        ("overlap_assertions_passed", "overlap"),
        ("gap_assertions_passed", "gap"),
        ("overflow_budget_passed", "overflow_budget"),
        ("overflow_assertions_passed", "overflow_assertions"),
        ("paint_clip_assertions_passed", "paint_clip_assertions"),
        ("text_clip_budget_passed", "text_clip_budget"),
        ("click_dispatch_budget_passed", "click_dispatch_budget"),
        ("headless_frame_budget_passed", "headless_frame_budget"),
        ("passed", "overall"),
    ] {
        if value[flag_key].as_bool() == Some(false) {
            failures.push(label.to_owned());
        }
    }
    for item in value["quality_assertions"].as_array().into_iter().flatten() {
        if item["passed"].as_bool() == Some(false) {
            let kind = item["kind"].as_str().unwrap_or("quality");
            failures.push(format!("quality:{kind}"));
        }
    }
    if value["visual_regression"]["matches"].as_bool() == Some(false) {
        failures.push("visual_regression".to_owned());
    }
    failures
}

fn render_frame_card(idx: usize, frame: &serde_json::Value) -> String {
    let vp = frame["viewport"]
        .as_array()
        .map(|a| {
            format!(
                "{}x{}",
                a.first().and_then(serde_json::Value::as_u64).unwrap_or(0),
                a.get(1).and_then(serde_json::Value::as_u64).unwrap_or(0)
            )
        })
        .or_else(|| {
            frame["report"]["viewport"].as_array().map(|a| {
                format!(
                    "{}x{}",
                    a.first().and_then(serde_json::Value::as_u64).unwrap_or(0),
                    a.get(1).and_then(serde_json::Value::as_u64).unwrap_or(0)
                )
            })
        })
        .unwrap_or_else(|| "-".to_owned());
    let scale = frame["scale_factor"]
        .as_f64()
        .or_else(|| frame["report"]["scale_factor"].as_f64())
        .unwrap_or(1.0);
    let theme = frame["report"]["theme"]
        .as_str()
        .or_else(|| frame["case"]["theme"].as_str())
        .unwrap_or("default");
    let overflows = frame["layout_assertions"]["observed"]
        .as_u64()
        .or_else(|| {
            frame["report"]["overflows"]
                .as_array()
                .map(|a| a.len() as u64)
        })
        .unwrap_or(0);
    let clipped = frame["text_clip_assertions"]["observed"]
        .as_u64()
        .unwrap_or(0);
    let failures = collect_failed_assertions(frame);
    let badge_class = if failures.is_empty() { "pass" } else { "fail" };
    let badge_text = if failures.is_empty() { "PASS" } else { "FAIL" };
    let failure_html = if failures.is_empty() {
        "<span class=\"muted\">None</span>".to_owned()
    } else {
        failures
            .iter()
            .map(|f| format!("<span class=\"chip fail\">{}</span>", escape_html(f)))
            .collect::<Vec<_>>()
            .join(" ")
    };

    format!(
        "<div class=\"card\">\
           <div class=\"card-head\">\
             <strong>Case #{}</strong>\
             <span class=\"badge {badge_class}\">{badge_text}</span>\
           </div>\
           <div class=\"meta\">\
             <span>Viewport: <b>{}</b></span>\
             <span>Scale: <b>{scale:.2}</b></span>\
             <span>Theme: <b>{}</b></span>\
             <span>Overflows: <b>{overflows}</b></span>\
             <span>Clipped text px: <b>{clipped}</b></span>\
           </div>\
           <div class=\"failures\">Failed assertions: {failure_html}</div>\
         </div>",
        idx + 1,
        escape_html(&vp),
        escape_html(theme),
    )
}

pub(crate) fn write_offline_html_report(
    report_path: &Path,
    command_line: &str,
    payload: &serde_json::Value,
    overall_passed: bool,
    image_entries: &[(String, PathBuf)],
) -> Result<(), String> {
    if let Some(parent) = report_path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("{}: {error}", parent.display()))?;
    }

    let mut frames_html = String::new();
    if let Some(reports) = payload["reports"].as_array() {
        for (idx, item) in reports.iter().enumerate() {
            frames_html.push_str(&render_frame_card(idx, item));
        }
    } else {
        frames_html.push_str(&render_frame_card(0, payload));
    }

    let mut images_html = String::new();
    for (label, path) in image_entries {
        if let Some(uri) = image_data_uri(path) {
            images_html.push_str(&format!(
                "<figure class=\"shot\">\
                   <figcaption>{}</figcaption>\
                   <img src=\"{uri}\" alt=\"{}\" onclick=\"openLightbox(this.src, this.alt)\" />\
                 </figure>",
                escape_html(label),
                escape_html(label),
            ));
        }
    }
    if images_html.is_empty() {
        images_html
            .push_str("<p class=\"muted\">No screenshots or visual diff images were attached.</p>");
    }

    let raw_json = serde_json::to_string_pretty(payload).map_err(|e| e.to_string())?;
    let safe_script_json = raw_json.replace("</", "<\\/");
    let status_class = if overall_passed { "pass" } else { "fail" };
    let status_text = if overall_passed { "PASS" } else { "FAIL" };
    let top_failures = collect_failed_assertions(payload);
    let summary_failures = if top_failures.is_empty() {
        "All assertions passed.".to_owned()
    } else {
        format!("Failed: {}", top_failures.join(", "))
    };

    let html = format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8" />
<meta name="viewport" content="width=device-width, initial-scale=1" />
<title>amec Offline Audit Report</title>
<style>
  :root {{ color-scheme: dark; --bg: #0f1117; --card: #171a23; --border: #282d3d; --text: #e6e9f2; --muted: #98a2b3; --pass: #22c55e; --fail: #ef4444; --accent: #38bdf8; }}
  * {{ box-sizing: border-box; }}
  body {{ margin: 0; padding: 24px; font-family: ui-sans-serif, system-ui, -apple-system, sans-serif; background: var(--bg); color: var(--text); line-height: 1.5; }}
  h1, h2 {{ margin: 0 0 12px; font-weight: 600; }}
  .header {{ display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 12px; border-bottom: 1px solid var(--border); padding-bottom: 16px; margin-bottom: 20px; }}
  .badge {{ display: inline-block; padding: 3px 10px; border-radius: 999px; font-size: 12px; font-weight: 700; letter-spacing: 0.04em; }}
  .badge.pass, .chip.pass {{ background: rgba(34, 197, 94, 0.16); color: var(--pass); border: 1px solid rgba(34, 197, 94, 0.4); }}
  .badge.fail, .chip.fail {{ background: rgba(239, 68, 68, 0.16); color: var(--fail); border: 1px solid rgba(239, 68, 68, 0.4); }}
  .chip {{ display: inline-block; padding: 2px 8px; border-radius: 6px; font-size: 12px; }}
  .cmd {{ background: var(--card); border: 1px solid var(--border); border-radius: 8px; padding: 10px 14px; font-family: ui-monospace, SFMono-Regular, monospace; font-size: 13px; overflow-x: auto; margin-bottom: 20px; }}
  .grid {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(280px, 1fr)); gap: 14px; margin-bottom: 24px; }}
  .card {{ background: var(--card); border: 1px solid var(--border); border-radius: 10px; padding: 14px; }}
  .card-head {{ display: flex; justify-content: space-between; align-items: center; margin-bottom: 10px; }}
  .meta {{ display: flex; flex-wrap: wrap; gap: 10px 16px; font-size: 13px; color: var(--muted); margin-bottom: 10px; }}
  .meta b {{ color: var(--text); }}
  .failures {{ font-size: 13px; }}
  .muted {{ color: var(--muted); }}
  .shots {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(260px, 1fr)); gap: 16px; margin-bottom: 24px; }}
  .shot {{ margin: 0; background: var(--card); border: 1px solid var(--border); border-radius: 10px; padding: 10px; }}
  .shot figcaption {{ font-size: 13px; color: var(--muted); margin-bottom: 8px; }}
  .shot img {{ width: 100%; height: auto; border-radius: 6px; cursor: zoom-in; display: block; background: #090a0f; }}
  .toolbar {{ display: flex; gap: 10px; margin-bottom: 10px; }}
  button {{ background: var(--card); color: var(--text); border: 1px solid var(--border); border-radius: 8px; padding: 6px 12px; font-size: 13px; cursor: pointer; }}
  button:hover {{ border-color: var(--accent); }}
  pre {{ background: var(--card); border: 1px solid var(--border); border-radius: 10px; padding: 14px; overflow: auto; max-height: 460px; font-size: 12px; }}
  .lightbox {{ position: fixed; inset: 0; background: rgba(0, 0, 0, 0.86); display: none; align-items: center; justify-content: center; padding: 24px; z-index: 1000; cursor: zoom-out; }}
  .lightbox.open {{ display: flex; }}
  .lightbox img {{ max-width: 96vw; max-height: 92vh; border-radius: 8px; box-shadow: 0 20px 60px rgba(0, 0, 0, 0.7); }}
</style>
</head>
<body>
  <div class="header">
    <div>
      <h1>amec Offline Audit Report</h1>
      <div class="muted">{}</div>
    </div>
    <span class="badge {status_class}">{status_text}</span>
  </div>
  <div class="cmd">{}</div>
  <h2>Summary by Viewport / Scale / Theme</h2>
  <div class="grid">{frames_html}</div>
  <h2>Screenshots &amp; Visual Diffs</h2>
  <div class="shots">{images_html}</div>
  <h2>Raw JSON Result</h2>
  <div class="toolbar">
    <button type="button" onclick="copyJson()">Copy JSON</button>
    <button type="button" onclick="downloadJson()">Download report.json</button>
  </div>
  <pre id="json-preview">{}</pre>
  <div id="lightbox" class="lightbox" onclick="closeLightbox()">
    <img id="lightbox-img" src="" alt="" />
  </div>
  <script id="amec-report-json" type="application/json">{safe_script_json}</script>
  <script>
    function openLightbox(src, alt) {{
      var box = document.getElementById('lightbox');
      var img = document.getElementById('lightbox-img');
      img.src = src;
      img.alt = alt || '';
      box.classList.add('open');
    }}
    function closeLightbox() {{
      document.getElementById('lightbox').classList.remove('open');
    }}
    document.addEventListener('keydown', function (e) {{
      if (e.key === 'Escape') closeLightbox();
    }});
    function getReportText() {{
      return document.getElementById('amec-report-json').textContent;
    }}
    function copyJson() {{
      if (navigator.clipboard && navigator.clipboard.writeText) {{
        navigator.clipboard.writeText(getReportText());
      }}
    }}
    function downloadJson() {{
      var blob = new Blob([getReportText()], {{ type: 'application/json' }});
      var a = document.createElement('a');
      a.href = URL.createObjectURL(blob);
      a.download = 'report.json';
      a.click();
      URL.revokeObjectURL(a.href);
    }}
  </script>
</body>
</html>
"#,
        escape_html(&summary_failures),
        escape_html(command_line),
        escape_html(&raw_json),
    );

    atomic_write(report_path, html.as_bytes())
        .map_err(|error| format!("{}: {error}", report_path.display()))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn measure_generates_self_contained_offline_html_report_with_embedded_snapshot() {
        let dir = std::env::temp_dir().join(format!("amec-html-report-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let ame_path = dir.join("html_report.ame");
        let shot_path = dir.join("home.png");
        let html_path = dir.join("report.html");
        let source = r#"
app HtmlReportProbe {
  window { title: "HTML report probe" size: 320, 200 min_size: 240, 160 }
  theme dark;
  bind visible: Bool = true;
  action toggle { visible = !visible; }
  view {
    VStack(spacing: 8) {
      Button("Toggle details", action: toggle)
      If(visible) { Text("Detailed result") }
    }
  }
}
"#;
        std::fs::write(&ame_path, source).unwrap();
        let rt = ame_ui::lang::compile("html_report.ame", source).unwrap();
        let res = crate::measure::run(
            ame_path.display().to_string(),
            source.to_owned(),
            rt,
            1.0,
            vec![
                "--snapshot".into(),
                shot_path.display().to_string(),
                "--report-html".into(),
                html_path.display().to_string(),
                "--output".into(),
                "quiet".into(),
            ],
        );
        assert!(res.is_ok(), "measure with --report-html failed: {res:?}");
        let html = std::fs::read_to_string(&html_path).unwrap();
        assert!(html.contains("<!DOCTYPE html>"));
        assert!(html.contains("data:image/png;base64,"));
        assert!(html.contains("amec-report-json"));
        assert!(html.contains("openLightbox"));
        assert!(html.contains("amec measure"));
        assert!(!html.contains("https://"));
        assert!(!html.contains("http://"));
        let temp_artifacts: Vec<_> = std::fs::read_dir(&dir)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.contains("tmp-"))
            .collect();
        assert!(
            temp_artifacts.is_empty(),
            "leftover temps: {temp_artifacts:?}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
