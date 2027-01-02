//! REQ-494: AI-agent-friendly, self-describing `amec` surface.
//!
//! This binary-only module adds four machine-readable views on top of the
//! existing compiler/runtime without changing the language frontend:
//!
//! * `amec check --format json`       -> structured diagnostics (line/column/
//!   code/hint/valid_options)
//! * `amec schema`                    -> widget/argument/modifier/theme/
//!   accessibility catalog
//! * `amec measure --list-targets`    -> interactive elements with label/role/
//!   bounds/current value/binding
//! * `amec check --dry-run --scenario F.json` -> syntax + target validation
//!
//! All JSON is written to stdout. Errors that have a structured JSON payload
//! are returned as an empty `Err` so `main` keeps the non-zero exit status but
//! does not add a second, unstructured line to stderr.

use ame_ui::lang::ExternalTranslationSources;
use ame_ui::view::{AccessibilityRole, ViewKind, ViewNode, ViewTree};
use serde_json::{Value, json};

#[path = "agent_cli/batch.rs"]
mod batch;
#[path = "agent_cli/catalog.rs"]
mod catalog;
#[path = "agent_cli/diagnostics.rs"]
mod diagnostics;
#[path = "agent_cli/dry_run.rs"]
mod dry_run;
#[path = "agent_cli/targets.rs"]
mod targets;

use catalog::{
    ACCESSIBILITY_KEYS, MODIFIERS, THEME_KEYS, WIDGET_NAMES, WIDGET_SIGNATURES,
};
pub(crate) use dry_run::dry_run_command;
pub(crate) use targets::build_list_targets_payload;
pub(crate) use targets::collect_targets_with_state;
pub(crate) use targets::collect_targets_with_view_ids;

pub(super) fn print_json(value: &Value) {
    println!(
        "{}",
        serde_json::to_string_pretty(value).expect("serialize JSON payload")
    );
}

pub(super) const MAX_AGENT_CLI_BYTES: u64 = 16 * 1024 * 1024;

// ---------------------------------------------------------------------------
// (1) `amec check --format json`
// ---------------------------------------------------------------------------

/// `amec check FILE.ame... [--format json|text] [--dry-run] [--scenario F.json] [--translations F.ame] [--locales DIR] [--strict-locales]`
pub fn check_usage() -> &'static str {
    "usage: amec check FILE.ame... [options]\n\nStatically validates one or more .ame files.\n\n  --format json|text        structured or human diagnostics (default text)\n  --dry-run                 validate without emitting a tree\n  --scenario FILE.json      validate scenario targets with --dry-run\n  --translations FILE.ame   load an external .ame translation catalog\n  --locales DIR             load locale catalogs from DIR\n  --strict-locales          fail on locale parity mismatches\n  --strict                  fail on gui lint warnings\n  --lib                     accept component-only module fragments\n  --help, -h                show this help"
}

pub fn check_command(rest: &[String]) -> Result<(), String> {
    if rest
        .iter()
        .any(|item| matches!(item.as_str(), "--help" | "-h"))
    {
        println!("{}", check_usage());
        return Ok(());
    }
    let format = parse_option(rest, "--format").unwrap_or_else(|| "text".to_owned());
    if format != "json" && format != "text" {
        return Err("--format must be json or text".to_owned());
    }
    let dry_run = rest.iter().any(|item| item == "--dry-run");
    let strict_locales = rest.iter().any(|item| item == "--strict-locales");
    let strict_lint = rest.iter().any(|item| item == "--strict");
    let lib_mode = rest.iter().any(|item| item == "--lib");
    let scenario = parse_option(rest, "--scenario");
    let translation_files = parse_all_options(rest, "--translations");
    let locales_dirs = parse_all_options(rest, "--locales");
    let sources = ExternalTranslationSources {
        ame_files: translation_files
            .iter()
            .map(std::path::PathBuf::from)
            .collect(),
        locales_dirs: locales_dirs.iter().map(std::path::PathBuf::from).collect(),
    };
    let mut value_arg_indices = std::collections::HashSet::new();
    for (idx, item) in rest.iter().enumerate() {
        if matches!(
            item.as_str(),
            "--format" | "--scenario" | "--translations" | "--locales"
        ) {
            if idx + 1 >= rest.len() {
                return Err(format!("{item} requires a value"));
            }
            value_arg_indices.insert(idx + 1);
        }
    }
    let mut paths: Vec<String> = Vec::new();
    for (idx, item) in rest.iter().enumerate() {
        if value_arg_indices.contains(&idx) {
            continue;
        }
        match item.as_str() {
            "--format" | "--scenario" | "--translations" | "--locales" | "--dry-run"
            | "--strict-locales" | "--strict" | "--lib" => {}
            other if other.ends_with(".ame") => {
                paths.push(item.clone());
            }
            other if std::path::Path::new(other).is_dir() => {
                let mut files = Vec::new();
                crate::doctor::collect_ame_files(std::path::Path::new(other), &mut files)?;
                files.sort();
                for file in files {
                    paths.push(file.to_string_lossy().into_owned());
                }
            }
            other => {
                let message = format!("unexpected check argument `{other}`");
                if format == "json" {
                    print_json(&json!({
                        "status": "error",
                        "format": "json",
                        "diagnostics": [{
                            "source": "",
                            "line": 1,
                            "column": 1,
                            "code": "invalid_argument",
                            "message": message,
                        }],
                    }));
                    return Err(String::new());
                }
                return Err(message);
            }
        }
    }
    if scenario.is_some() && !dry_run {
        let message = "--scenario requires --dry-run".to_owned();
        if format == "json" {
            print_json(&json!({
                "status": "error",
                "format": "json",
                "diagnostics": [{
                    "source": "",
                    "line": 1,
                    "column": 1,
                    "code": "invalid_argument",
                    "message": message,
                }],
            }));
            return Err(String::new());
        }
        return Err(message);
    }
    if paths.len() > 1 {
        if dry_run || scenario.is_some() {
            let message = "--dry-run/--scenario accepts only a single .ame file".to_owned();
            if format == "json" {
                print_json(&json!({
                    "status": "error",
                    "format": "json",
                    "diagnostics": [{
                        "source": "",
                        "line": 1,
                        "column": 1,
                        "code": "invalid_argument",
                        "message": message,
                    }],
                }));
                return Err(String::new());
            }
            return Err(message);
        }
        return batch::check_multiple_files(
            &paths,
            &format,
            &sources,
            strict_locales,
            strict_lint,
            lib_mode,
        );
    }
    let path = match paths.into_iter().next() {
        Some(path) => path,
        None => {
            let message = "check requires a .ame file".to_owned();
            if format == "json" {
                print_json(&json!({
                    "status": "error",
                    "format": "json",
                    "diagnostics": [{
                        "source": "",
                        "line": 1,
                        "column": 1,
                        "code": "missing_input",
                        "message": message,
                    }],
                }));
                return Err(String::new());
            }
            return Err(message);
        }
    };

    let checked = match batch::check_single_file_result(
        &path,
        &sources,
        strict_locales,
        strict_lint,
        lib_mode,
    ) {
        Ok(checked) => checked,
        Err(failure) => {
            if format == "json" {
                print_json(&json!({
                    "status": "error",
                    "format": "json",
                    "diagnostics": failure.diagnostics,
                }));
                return Err(String::new());
            }
            return Err(failure.summary);
        }
    };
    if checked.module_fragment {
        if format == "json" {
            print_json(&json!({
                "status": "ok",
                "format": "json",
                "app_name": path,
                "window_title": "module",
                "edition": "module",
                "diagnostics": [],
                "locale_warnings": [],
                "icon_contrast_warnings": [],
            }));
        } else {
            println!("{path}: ok (module)");
        }
        return Ok(());
    }
    let runtime = checked
        .runtime
        .expect("non-module check always returns a compiled runtime");
    if dry_run {
        if scenario.is_none() {
            let message = "--dry-run requires --scenario SCENARIO.json".to_owned();
            if format == "json" {
                print_json(&json!({
                    "status": "error",
                    "format": "json",
                    "diagnostics": [{
                        "source": path,
                        "line": 1,
                        "column": 1,
                        "code": "missing_scenario",
                        "message": message,
                    }],
                }));
                return Err(String::new());
            }
            return Err(message);
        }
        return dry_run_command(&checked.source, &runtime, scenario.as_deref());
    }
    if format == "json" {
        print_json(&json!({
            "status": "ok",
            "format": "json",
            "app_name": checked.app_name,
            "window_title": checked.window_title,
            "edition": checked.edition,
            "diagnostics": [],
            "locale_warnings": checked.locale_warnings,
            "icon_contrast_warnings": checked.icon_warnings,
        }));
        return Ok(());
    }
    for warning in &checked.icon_warnings {
        if let Some(message) = warning["message"].as_str() {
            eprintln!("warning: {message}");
        }
    }
    for warning in &checked.locale_warnings {
        let missing = warning["missing_keys"]
            .as_array()
            .map(|keys| {
                keys.iter()
                    .filter_map(|key| key.as_str())
                    .collect::<Vec<_>>()
                    .join(", ")
            })
            .unwrap_or_default();
        eprintln!(
            "warning: locale `{}` is missing translation key(s): {missing}",
            warning["locale"].as_str().unwrap_or("")
        );
    }
    println!(
        "{path}: ok ({}, Ame edition {})",
        checked.window_title, checked.edition,
    );
    Ok(())
}

pub(super) fn parse_option(args: &[String], flag: &str) -> Option<String> {
    args.iter()
        .position(|item| item == flag)
        .and_then(|index| args.get(index + 1))
        .cloned()
}

pub(super) fn parse_all_options(args: &[String], flag: &str) -> Vec<String> {
    args.windows(2)
        .filter(|pair| pair[0] == flag)
        .map(|pair| pair[1].clone())
        .collect()
}

// ---------------------------------------------------------------------------
// (2) `amec schema`
// ---------------------------------------------------------------------------

/// Builds the `amec schema` document. Kept pure so the published widget list
/// can be pinned by a unit test without capturing stdout.
fn schema_json() -> Value {
    let widgets = WIDGET_SIGNATURES
        .iter()
        .map(|(name, args, children)| {
            json!({
                "name": name,
                "argument_order": args,
                "children": children,
            })
        })
        .collect::<Vec<_>>();
    let signatures_documented = WIDGET_SIGNATURES
        .iter()
        .map(|entry| entry.0)
        .collect::<Vec<_>>();
    json!({
        "version": 1,
        "description": "Self-description of the Ame CLI/DSL for AI agents.",
        "widgets": widgets,
        "widget_names": WIDGET_NAMES,
        "argument_order_coverage": {
            "documented": signatures_documented,
            "all_names": WIDGET_NAMES,
            "note": "argument_order is published for the listed widgets; other builtins accept named arguments only",
        },
        "modifiers": MODIFIERS,
        "theme": THEME_KEYS,
        "accessibility": ACCESSIBILITY_KEYS,
        "commands": [
            {"name": "check", "flags": ["--format json|text", "--lib", "--dry-run", "--scenario FILE", "--translations FILE.ame", "--locales DIR", "--strict-locales", "--strict"]},
            {"name": "schema", "flags": []},
            {"name": "measure", "flags": ["--list-targets", "--bindings NAME=VALUE"]},
        ],
    })
}

/// `amec schema` -- no source file required; describes the language surface.
pub fn schema_command(rest: &[String]) -> Result<(), String> {
    if !rest.is_empty() {
        return Err(format!("unexpected schema argument `{}`", rest[0]));
    }
    print_json(&schema_json());
    Ok(())
}

#[cfg(test)]
mod dock_keyword_tests {
    use super::*;

    #[test]
    fn declarative_dock_keywords_are_published() {
        for name in ["DockWorkspace", "DockSplit", "DockTabs", "DockPane"] {
            assert!(
                WIDGET_NAMES.contains(&name),
                "{name} must be published to agents"
            );
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn schema_publishes_knob_name_and_signature() {
        let schema = schema_json();
        let names = schema["widget_names"]
            .as_array()
            .expect("widget names array");
        assert!(names.iter().any(|name| name == "Knob"));
        let widgets = schema["widgets"].as_array().expect("widgets array");
        let knob = widgets
            .iter()
            .find(|entry| entry["name"] == "Knob")
            .expect("Knob signature");
        assert_eq!(
            knob["argument_order"],
            json!(["binding", "min", "max", "action", "step", "default", "name"])
        );
        assert_eq!(knob["children"], json!(false));
    }

    /// The REQ-463 zoom-band gate must be discoverable by declarative apps.
    #[test]
    fn schema_publishes_zoom_lod_name_and_signature() {
        let schema = schema_json();
        let names = schema["widget_names"]
            .as_array()
            .expect("widget names array");
        assert!(names.iter().any(|name| name == "ZoomLod"));
        let widgets = schema["widgets"].as_array().expect("widgets array");
        let zoom_lod = widgets
            .iter()
            .find(|entry| entry["name"] == "ZoomLod")
            .expect("ZoomLod signature");
        assert_eq!(
            zoom_lod["argument_order"],
            json!(["min_scale", "max_scale"])
        );
        assert_eq!(zoom_lod["children"], json!(true));
    }

    #[test]
    fn check_command_rejects_unknown_flags_and_orphan_scenario() {
        let err = check_command(&["app.ame".to_owned(), "--bogus".to_owned()])
            .expect_err("unknown flag must fail");
        assert!(err.contains("unexpected check argument `--bogus`"));

        let err = check_command(&[
            "app.ame".to_owned(),
            "--scenario".to_owned(),
            "s.json".to_owned(),
        ])
        .expect_err("--scenario without --dry-run must fail");
        assert!(err.contains("--scenario requires --dry-run"));
    }

    #[test]
    fn check_command_catches_gui_lints_and_strict_i18n_literals() {
        let dir = std::env::temp_dir().join(format!(
            "amec-gui-lint-{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .expect("clock")
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).expect("mkdir");
        let probe_path = dir.join("probe.ame");
        std::fs::write(
            &probe_path,
            r#"
app SelectIfMismatchProbe {
  window { title: "Select mismatch probe" size: 640, 480 min_size: 320, 240 }
  action change_fill;
  bind locked: Bool = false;
  bind fill_type: String = "solid";
  view {
    VStack(spacing: 8) {
      If(locked) {
        Caption("{fill_type}")
      } else {
        Select(fill_type, action: change_fill) {
          Option("solid", "Solid")
          Option("radial", "Radial")
        }
      }
      If(fill_type == "circle") {
        Caption("Radius: 100px")
      }
    }
  }
}
"#,
        )
        .expect("write probe");

        let err = check_command(&[probe_path.to_string_lossy().into_owned()])
            .expect_err("probe must fail gui lint check");
        assert!(err.contains("select_if_literal_mismatch"));
        assert!(err.contains("raw_select_binding_display"));

        let i18n_path = dir.join("i18n.ame");
        std::fs::write(
            &i18n_path,
            r#"
app LocalizedProbe {
  window { title: "{t.title}" size: 640, 480 min_size: 320, 240 }
  translations(locale: "en", fallback: "en") {
    locale "en" { title: "App" }
  }
  view {
    VStack(spacing: 8) {
      Text("Raw English")
    }
  }
}
"#,
        )
        .expect("write i18n");
        check_command(&[i18n_path.to_string_lossy().into_owned()])
            .expect("non-strict check should pass");
        let strict_err = check_command(&[
            i18n_path.to_string_lossy().into_owned(),
            "--strict".to_owned(),
        ])
        .expect_err("--strict must flag non-i18n literal");
        assert!(strict_err.contains("non_i18n_literal_in_localized_app"));
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn check_command_supports_lib_mode_for_component_only_files() {
        let dir = std::env::temp_dir().join(format!(
            "amec_check_lib_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).expect("mkdir");
        let comp_path = dir.join("badge.ame");
        std::fs::write(
            &comp_path,
            r#"
component StatusPill(label: String) {
  Text("{label}")
}
"#,
        )
        .expect("write component");

        check_command(&["--lib".to_owned(), comp_path.to_string_lossy().into_owned()])
            .expect("component-only file should pass with --lib");

        let bad_path = dir.join("bad_badge.ame");
        std::fs::write(
            &bad_path,
            r#"
component BrokenPill(label: String) {
  UnknownWidget("{label}")
}
"#,
        )
        .expect("write bad component");
        let err = check_command(&["--lib".to_owned(), bad_path.to_string_lossy().into_owned()])
            .expect_err("invalid component must fail with --lib");
        assert!(err.contains("UnknownWidget"));

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn check_command_supports_multiple_files_in_batch() {
        let dir = std::env::temp_dir().join(format!(
            "amec_check_batch_{}",
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&dir).expect("mkdir");
        let ok_a = dir.join("a.ame");
        let ok_b = dir.join("b.ame");
        let bad = dir.join("bad.ame");
        std::fs::write(
            &ok_a,
            r#"
app A {
  window { title: "A" size: 400, 200 min_size: 200, 100 }
  view { Text("A") }
}
"#,
        )
        .expect("write a");
        std::fs::write(
            &ok_b,
            r#"
app B {
  window { title: "B" size: 400, 200 min_size: 200, 100 }
  view { Text("B") }
}
"#,
        )
        .expect("write b");
        std::fs::write(
            &bad,
            r#"
app Bad {
  window { title: "Bad" size: 400, 200 min_size: 200, 100 }
  view { MissingWidget("x") }
}
"#,
        )
        .expect("write bad");

        check_command(&[
            ok_a.to_string_lossy().into_owned(),
            ok_b.to_string_lossy().into_owned(),
        ])
        .expect("batch of valid files should pass");

        let err = check_command(&[
            ok_a.to_string_lossy().into_owned(),
            bad.to_string_lossy().into_owned(),
        ])
        .expect_err("batch with invalid file must fail");
        assert!(err.contains("1/2 file(s)"), "unexpected error: {err}");
        assert!(err.contains("MissingWidget"), "unexpected error: {err}");

        let dry_err = check_command(&[
            ok_a.to_string_lossy().into_owned(),
            ok_b.to_string_lossy().into_owned(),
            "--dry-run".to_owned(),
        ])
        .expect_err("--dry-run must reject multiple files");
        assert!(dry_err.contains("single .ame file"));

        let _ = std::fs::remove_dir_all(&dir);
    }
}
