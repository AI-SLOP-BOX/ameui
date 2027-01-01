//! Best-effort `file:line` source span attachment for `amec measure` `report.nodes`.
//!
//! Only attaches a span when a node's visible label or accessible name maps
//! uniquely to a source line (optionally disambiguated by widget kind), so AI
//! agents never jump to fabricated or ambiguous lines.

use std::collections::HashMap;
use std::path::Path;

const MAX_SOURCE_SPAN_BYTES: usize = 16 * 1024 * 1024;

fn extract_quoted_literals(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            i += 1;
            let mut buf = String::new();
            while i < bytes.len() {
                let ch = bytes[i];
                if ch == b'\\' && i + 1 < bytes.len() {
                    let next = bytes[i + 1];
                    match next {
                        b'"' => buf.push('"'),
                        b'\\' => buf.push('\\'),
                        b'n' => buf.push('\n'),
                        b't' => buf.push('\t'),
                        b'r' => buf.push('\r'),
                        other => {
                            buf.push('\\');
                            buf.push(other as char);
                        }
                    }
                    i += 2;
                    continue;
                }
                if ch == b'"' {
                    out.push(buf);
                    i += 1;
                    break;
                }
                if let Some(c) = line[i..].chars().next() {
                    buf.push(c);
                    i += c.len_utf8();
                } else {
                    break;
                }
            }
        } else if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            // Stop at line comments so commented-out widgets never match.
            break;
        } else {
            i += 1;
        }
    }
    out
}

fn kind_matches_line(kind: &str, line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    let needles: &[&str] = match kind {
        "button" => &["button("],
        "text" => &["text(", "heading(", "label(", "caption(", "title("],
        "text_field" => &["textfield("],
        "text_area" => &["textarea("],
        "checkbox" => &["checkbox("],
        "switch" => &["switch(", "toggle("],
        "select" => &["select(", "dropdown("],
        "tab" | "tab_item" => &["tab(", "tabitem("],
        "slider" => &["slider("],
        _ => return false,
    };
    needles.iter().any(|n| lower.contains(n))
}

#[derive(Debug, Default)]
struct SourceIndex {
    by_literal: HashMap<String, Vec<(usize, String)>>,
}

impl SourceIndex {
    fn from_source(source: &str) -> Self {
        let mut by_literal: HashMap<String, Vec<(usize, String)>> = HashMap::new();
        for (idx, line) in source.lines().enumerate() {
            let line_no = idx + 1;
            for lit in extract_quoted_literals(line) {
                if lit.trim().is_empty() {
                    continue;
                }
                by_literal
                    .entry(lit)
                    .or_default()
                    .push((line_no, line.to_owned()));
            }
        }
        Self { by_literal }
    }

    fn resolve_line(&self, label: &str, kind: &str) -> Option<usize> {
        let candidates = self.by_literal.get(label)?;
        if candidates.len() == 1 {
            return Some(candidates[0].0);
        }
        let kind_matched: Vec<usize> = candidates
            .iter()
            .filter(|(_, line)| kind_matches_line(kind, line))
            .map(|(line_no, _)| *line_no)
            .collect();
        (kind_matched.len() == 1).then(|| kind_matched[0])
    }
}

pub(crate) fn annotate_reports_with_source(
    source_path: &str,
    source: &str,
    reports: &mut [serde_json::Value],
) {
    let index = SourceIndex::from_source(source);
    if index.by_literal.is_empty() {
        return;
    }
    for entry in reports {
        let Some(nodes) = entry
            .get_mut("report")
            .and_then(|r| r.get_mut("nodes"))
            .and_then(serde_json::Value::as_array_mut)
        else {
            continue;
        };
        for node in nodes {
            if node.get("source_span").is_some() {
                continue;
            }
            let kind = node
                .get("kind")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("");
            let label = node
                .get("label")
                .and_then(serde_json::Value::as_str)
                .filter(|s| !s.is_empty());
            let a11y_name = node
                .get("accessibility_name")
                .and_then(serde_json::Value::as_str)
                .filter(|s| !s.is_empty());
            let resolved = label
                .and_then(|l| index.resolve_line(l, kind))
                .or_else(|| a11y_name.and_then(|n| index.resolve_line(n, kind)));
            if let Some(line_no) = resolved
                && let Some(obj) = node.as_object_mut()
            {
                obj.insert(
                    "source_span".to_owned(),
                    serde_json::Value::String(format!("{source_path}:{line_no}")),
                );
            }
        }
    }
}

pub(crate) fn annotate_reports(source_path: &str, reports: &mut [serde_json::Value]) {
    let Ok(bytes) = ame_ui::atomic_file::read_file_bounded(Path::new(source_path), MAX_SOURCE_SPAN_BYTES)
    else {
        return;
    };
    let Ok(source) = String::from_utf8(bytes) else {
        return;
    };
    annotate_reports_with_source(source_path, &source, reports);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn indexes_unique_widget_literal_and_matches_by_label_and_kind() {
        let source = r#"app Demo {
  Column {
    // Text("Save")
    Text("Save")
    Button("Save", action: submit)
    TextField(placeholder: "Email")
  }
}
"#;
        let index = SourceIndex::from_source(source);
        assert_eq!(index.resolve_line("Save", "button"), Some(5));
        assert_eq!(index.resolve_line("Save", "text"), Some(4));
        assert_eq!(index.resolve_line("Email", "text_field"), Some(6));
        assert_eq!(index.resolve_line("Missing", "button"), None);
    }

    #[test]
    fn annotate_reports_attaches_source_span_and_skips_ambiguous_labels() {
        let source = r#"app Demo {
  Button("Dup", action: a)
  Button("Dup", action: b)
  Button("Unique", action: c)
}
"#;
        let mut reports = vec![serde_json::json!({
            "report": {
                "nodes": [
                    { "kind": "button", "label": "Unique" },
                    { "kind": "button", "label": "Dup" }
                ]
            }
        })];
        annotate_reports_with_source("demo.ame", source, &mut reports);
        assert_eq!(
            reports[0]["report"]["nodes"][0]["source_span"],
            serde_json::json!("demo.ame:4")
        );
        assert!(
            reports[0]["report"]["nodes"][1]
                .get("source_span")
                .is_none()
        );
    }
    #[test]
    fn annotate_reports_skips_oversized_source_file() {
        let path = std::env::temp_dir().join(format!(
            "amec-source-spans-oversized-{}.ame",
            std::process::id()
        ));
        let file = std::fs::File::create(&path).unwrap();
        file.set_len(MAX_SOURCE_SPAN_BYTES as u64 + 1).unwrap();
        let mut reports = vec![serde_json::json!({ "nodes": [{ "kind": "button", "label": "Save" }] })];
        annotate_reports(&path.display().to_string(), &mut reports);
        let _ = std::fs::remove_file(&path);
        assert!(reports[0]["nodes"][0].get("source_span").is_none());
    }

}
