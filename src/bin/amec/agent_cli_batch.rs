use ame_ui::lang::{
    ExternalTranslationSources, compile_file_with_translations, compile_library_file,
};
use serde_json::{Value, json};

use super::agent_cli_diagnostics::diagnostic_json;
use super::print_json;

pub(super) fn check_multiple_files(
    paths: &[&String],
    format: &str,
    sources: &ExternalTranslationSources,
    strict_locales: bool,
    strict_lint: bool,
    lib_mode: bool,
) -> Result<(), String> {
    let mut results = Vec::with_capacity(paths.len());
    let mut failed = 0usize;
    let mut text_errors = Vec::new();
    for path in paths {
        let single_res =
            check_single_file_result(path, sources, strict_locales, strict_lint, lib_mode);
        match single_res {
            Ok((app_name, window_title, edition, locale_warnings)) => {
                if format == "json" {
                    results.push(json!({
                        "source": path,
                        "status": "ok",
                        "app_name": app_name,
                        "window_title": window_title,
                        "edition": edition,
                        "diagnostics": [],
                        "locale_warnings": locale_warnings,
                    }));
                } else {
                    println!("{path}: ok ({app_name}, {window_title}, Ame edition {edition})");
                }
            }
            Err((diagnostics, summary)) => {
                failed += 1;
                if format == "json" {
                    results.push(json!({
                        "source": path,
                        "status": "error",
                        "diagnostics": diagnostics,
                    }));
                } else {
                    eprintln!("{path}: error: {summary}");
                    text_errors.push(format!("{path}: {summary}"));
                }
            }
        }
    }
    if format == "json" {
        print_json(&json!({
            "status": if failed == 0 { "ok" } else { "error" },
            "format": "json",
            "files_checked": paths.len(),
            "failed": failed,
            "results": results,
        }));
        return if failed == 0 {
            Ok(())
        } else {
            Err(String::new())
        };
    }
    if failed > 0 {
        return Err(format!(
            "check failed for {failed}/{} file(s): {}",
            paths.len(),
            text_errors.join(" | ")
        ));
    }
    Ok(())
}

fn check_single_file_result(
    path: &str,
    sources: &ExternalTranslationSources,
    strict_locales: bool,
    strict_lint: bool,
    lib_mode: bool,
) -> Result<(String, String, String, Vec<Value>), (Vec<Value>, String)> {
    let source = std::fs::read_to_string(path).map_err(|error| {
        let message = format!("{path}: {error}");
        (
            vec![json!({
                "source": path,
                "line": 1,
                "column": 1,
                "code": "io_error",
                "message": message,
            })],
            message,
        )
    })?;
    let mut runtime = if lib_mode {
        compile_library_file(path, sources)
    } else {
        compile_file_with_translations(path, sources)
    }
    .map_err(|diagnostic| {
        (
            vec![diagnostic_json(&diagnostic, &source)],
            diagnostic.to_string(),
        )
    })?;
    runtime.initialize_lazy_windows_for_headless();
    if let Err(diagnostic) = runtime.view_tree() {
        return Err((
            vec![diagnostic_json(&diagnostic, &source)],
            diagnostic.to_string(),
        ));
    }
    let gui_lints = runtime.check_gui_lints(strict_lint);
    if !gui_lints.is_empty() {
        let diagnostics = gui_lints
            .iter()
            .map(|lint| {
                json!({
                    "source": path,
                    "line": 1,
                    "column": 1,
                    "code": lint.code,
                    "message": lint.message,
                })
            })
            .collect();
        let summary = gui_lints
            .iter()
            .map(|lint| format!("[{}] {}", lint.code, lint.message))
            .collect::<Vec<_>>()
            .join(" | ");
        return Err((diagnostics, format!("gui lint check failed: {summary}")));
    }
    let parity_issues = runtime.check_locale_parity();
    if strict_locales && !parity_issues.is_empty() {
        let diagnostics = parity_issues
            .iter()
            .map(|issue| {
                json!({
                    "source": path,
                    "line": 1,
                    "column": 1,
                    "code": "locale_parity",
                    "message": issue.summary(),
                })
            })
            .collect();
        let summary = parity_issues
            .iter()
            .map(|issue| issue.summary())
            .collect::<Vec<_>>()
            .join(" | ");
        return Err((
            diagnostics,
            format!("locale parity check failed: {summary}"),
        ));
    }
    let locale_warnings = parity_issues
        .iter()
        .map(|issue| {
            json!({
                "locale": issue.locale,
                "missing_keys": issue.missing_keys,
                "extra_keys": issue.extra_keys,
                "kind_mismatches": issue.kind_mismatches,
                "placeholder_mismatches": issue.placeholder_mismatches,
            })
        })
        .collect();
    Ok((
        runtime.app_name.clone(),
        runtime.rendered_window_title(),
        runtime.language_edition().label().to_owned(),
        locale_warnings,
    ))
}
