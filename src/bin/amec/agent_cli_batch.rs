use ame_ui::lang::{
    ExternalTranslationSources, compile_file_with_translations, compile_library_file,
};
use serde_json::{Value, json};

use super::agent_cli_diagnostics::diagnostic_json;
use super::print_json;

pub(super) fn check_multiple_files(
    paths: &[String],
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
            Ok((app_name, window_title, edition, locale_warnings, icon_warnings)) => {
                if format == "json" {
                    results.push(json!({
                        "source": path,
                        "status": "ok",
                        "app_name": app_name,
                        "window_title": window_title,
                        "edition": edition,
                        "diagnostics": [],
                        "locale_warnings": locale_warnings,
                        "icon_contrast_warnings": icon_warnings,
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

type BatchCheckOk = (String, String, String, Vec<Value>, Vec<Value>);
type BatchCheckErr = (Vec<Value>, String);

fn check_single_file_result(
    path: &str,
    sources: &ExternalTranslationSources,
    strict_locales: bool,
    strict_lint: bool,
    lib_mode: bool,
) -> Result<BatchCheckOk, BatchCheckErr> {
    if std::fs::metadata(path).map(|m| m.len()).unwrap_or(0) > super::MAX_AGENT_CLI_BYTES {
        let message = format!("{path}: file exceeds 16 MiB limit");
        return Err((
            vec![json!({
                "source": path,
                "line": 1,
                "column": 1,
                "code": "io_error",
                "message": message,
            })],
            message,
        ));
    }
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
    let mut runtime = match if lib_mode {
        compile_library_file(path, sources)
    } else {
        compile_file_with_translations(path, sources)
    } {
        Ok(runtime) => runtime,
        Err(diagnostic)
            if diagnostic.message == "expected `app`"
                && crate::doctor::is_valid_module_fragment(&source) =>
        {
            return Ok((
                path.to_owned(),
                "module".to_owned(),
                "module".to_owned(),
                Vec::new(),
                Vec::new(),
            ));
        }
        Err(diagnostic) => {
            return Err((
                vec![diagnostic_json(&diagnostic, &source)],
                diagnostic.to_string(),
            ));
        }
    };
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
    let icon_warnings = icon_contrast_warnings(&ame_ui::app::App::theme(&runtime));
    Ok((
        runtime.app_name.clone(),
        runtime.rendered_window_title(),
        runtime.language_edition().label().to_owned(),
        locale_warnings,
        icon_warnings,
    ))
}

/// WCAG 2.1 non-text UI contrast floor (3.0:1) for icon/glyph tokens vs surface.
const MIN_ICON_CONTRAST_RATIO: f64 = 3.0;

fn color_to_rgb8(color: vello::peniko::Color, bg: [f32; 4]) -> [u8; 3] {
    let fg = color.components;
    let a = fg[3].clamp(0.0, 1.0);
    let to_u8 = |c: f32| (c.clamp(0.0, 1.0) * 255.0).round() as u8;
    [
        to_u8(fg[0] * a + bg[0] * (1.0 - a)),
        to_u8(fg[1] * a + bg[1] * (1.0 - a)),
        to_u8(fg[2] * a + bg[2] * (1.0 - a)),
    ]
}

pub(super) fn icon_contrast_warnings(theme: &ame_ui::theme::Theme) -> Vec<Value> {
    let surface_bg = [
        theme.surface.components[0],
        theme.surface.components[1],
        theme.surface.components[2],
        1.0,
    ];
    let surface_rgb = color_to_rgb8(theme.surface, surface_bg);
    let mut warnings = Vec::new();
    for (token, color) in [
        ("text", theme.text),
        ("secondary_text", theme.secondary_text),
    ] {
        let fg_rgb = color_to_rgb8(color, surface_bg);
        let ratio = ame_ui::testing::contrast_ratio(fg_rgb, surface_rgb);
        if ratio + 1e-6 < MIN_ICON_CONTRAST_RATIO {
            warnings.push(json!({
                "code": "low_icon_contrast",
                "token": token,
                "surface": "surface",
                "contrast_ratio": (ratio * 100.0).round() / 100.0,
                "required_ratio": MIN_ICON_CONTRAST_RATIO,
                "message": format!(
                    "theme `{token}` vs `surface` contrast is {:.2}:1 (below WCAG non-text minimum {MIN_ICON_CONTRAST_RATIO:.1}:1)",
                    ratio
                ),
            }));
        }
    }
    warnings
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_contrast_warnings_flags_low_contrast_token_on_surface() {
        let mut theme = ame_ui::theme::Theme::dark();
        theme.secondary_text = vello::peniko::Color::new([
            theme.surface.components[0],
            theme.surface.components[1],
            theme.surface.components[2],
            1.0,
        ]);
        let warnings = icon_contrast_warnings(&theme);
        assert!(
            warnings
                .iter()
                .any(|w| w["token"] == "secondary_text" && w["code"] == "low_icon_contrast"),
            "expected low_icon_contrast for secondary_text: {warnings:?}"
        );
    }

    #[test]
    fn icon_contrast_warnings_passes_default_themes() {
        assert!(
            icon_contrast_warnings(&ame_ui::theme::Theme::dark()).is_empty(),
            "default dark theme should meet 3.0:1 icon contrast"
        );
        assert!(
            icon_contrast_warnings(&ame_ui::theme::Theme::light()).is_empty(),
            "default light theme should meet 3.0:1 icon contrast"
        );
    }
}
