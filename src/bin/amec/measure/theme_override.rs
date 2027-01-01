use std::cell::RefCell;
use std::path::{Path, PathBuf};

use ame_ui::lang::AmeRuntime;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ThemeOverride {
    Light,
    Dark,
    Both,
}

pub(crate) fn extract_theme_override(
    arguments: Vec<String>,
) -> Result<(Option<ThemeOverride>, Vec<String>), String> {
    let mut selected = None;
    let mut remaining = Vec::with_capacity(arguments.len());
    let mut iter = arguments.into_iter();
    while let Some(arg) = iter.next() {
        if arg == "--theme" {
            let value = iter
                .next()
                .ok_or_else(|| "--theme requires `light`, `dark`, or `both`".to_owned())?;
            selected = Some(parse_theme_value(&value)?);
        } else if let Some(value) = arg.strip_prefix("--theme=") {
            selected = Some(parse_theme_value(value)?);
        } else {
            remaining.push(arg);
        }
    }
    Ok((selected, remaining))
}

fn parse_theme_value(value: &str) -> Result<ThemeOverride, String> {
    match value {
        "light" => Ok(ThemeOverride::Light),
        "dark" => Ok(ThemeOverride::Dark),
        "both" => Ok(ThemeOverride::Both),
        other => Err(format!(
            "--theme must be `light`, `dark`, or `both` (got `{other}`)"
        )),
    }
}

thread_local! {
    static THEME_JSON_CAPTURE: RefCell<Option<Vec<String>>> = const { RefCell::new(None) };
}

pub(crate) fn emit_measurement_json(rendered: String) {
    let captured = THEME_JSON_CAPTURE.with(|slot| {
        let mut slot = slot.borrow_mut();
        if let Some(outputs) = slot.as_mut() {
            outputs.push(rendered.clone());
            true
        } else {
            false
        }
    });
    if !captured {
        println!("{rendered}");
    }
}

fn output_format(arguments: &[String]) -> &str {
    let mut format = "json";
    let mut iter = arguments.iter();
    while let Some(arg) = iter.next() {
        if let Some(value) = arg.strip_prefix("--output=") {
            format = value;
        } else if arg == "--output"
            && let Some(value) = iter.next()
        {
            format = value;
        }
    }
    format
}

fn wants_json_output(arguments: &[String]) -> bool {
    output_format(arguments) != "quiet"
}

fn combine_theme_json_outputs(outputs: &[String]) -> Result<serde_json::Value, String> {
    let light: serde_json::Value =
        serde_json::from_str(outputs.first().map(String::as_str).unwrap_or("null"))
            .map_err(|error| format!("invalid light theme JSON: {error}"))?;
    let dark: serde_json::Value =
        serde_json::from_str(outputs.get(1).map(String::as_str).unwrap_or("null"))
            .map_err(|error| format!("invalid dark theme JSON: {error}"))?;
    Ok(serde_json::json!({ "themes": { "light": light, "dark": dark } }))
}

pub(crate) fn suffix_path_for_theme(raw: &str, theme: &str) -> String {
    let path = Path::new(raw);
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("output");
    let suffixed_name = match path.extension().and_then(|e| e.to_str()) {
        Some(ext) if !ext.is_empty() => format!("{stem}-{theme}.{ext}"),
        _ => format!("{stem}-{theme}"),
    };
    let out: PathBuf = match path.parent() {
        Some(parent) if !parent.as_os_str().is_empty() => parent.join(suffixed_name),
        _ => PathBuf::from(suffixed_name),
    };
    out.display().to_string()
}

const THEMED_OUTPUT_FLAGS: &[&str] = &[
    "--snapshot",
    "--diff",
    "--report-html",
    "--approve-baseline",
    "--annotate",
    "--frames-dir",
    "--scenario-dir",
    "--sweep-scroll-dir",
];

pub(crate) fn expand_args_for_theme(
    base_args: &[String],
    theme: &str,
    suffix_paths: bool,
) -> Vec<String> {
    let mut expanded = Vec::with_capacity(base_args.len() + 2);
    expanded.push("--system-theme".to_owned());
    expanded.push(theme.to_owned());

    let mut iter = base_args.iter();
    while let Some(arg) = iter.next() {
        if suffix_paths && THEMED_OUTPUT_FLAGS.contains(&arg.as_str()) {
            expanded.push(arg.clone());
            if let Some(value) = iter.next() {
                expanded.push(suffix_path_for_theme(value, theme));
            }
            continue;
        }
        if suffix_paths
            && let Some((flag, value)) = arg.split_once('=')
            && THEMED_OUTPUT_FLAGS.contains(&flag)
        {
            expanded.push(format!("{flag}={}", suffix_path_for_theme(value, theme)));
            continue;
        }
        expanded.push(arg.clone());
    }
    expanded
}

pub(crate) fn run_with_theme_override<F>(
    path: String,
    source: String,
    runtime: AmeRuntime,
    compile_ms: f64,
    arguments: Vec<String>,
    runner: F,
) -> Result<(), String>
where
    F: Fn(String, String, AmeRuntime, f64, Vec<String>) -> Result<(), String>,
{
    let (theme_override, remaining) = extract_theme_override(arguments)?;
    match theme_override {
        Some(ThemeOverride::Light) => {
            let args = expand_args_for_theme(&remaining, "light", false);
            runner(path, source, runtime, compile_ms, args)
        }
        Some(ThemeOverride::Dark) => {
            let args = expand_args_for_theme(&remaining, "dark", false);
            runner(path, source, runtime, compile_ms, args)
        }
        Some(ThemeOverride::Both) => {
            let light_args = expand_args_for_theme(&remaining, "light", true);
            let dark_args = expand_args_for_theme(&remaining, "dark", true);
            let capture_json = wants_json_output(&remaining);
            if capture_json {
                THEME_JSON_CAPTURE.with(|slot| *slot.borrow_mut() = Some(Vec::new()));
            }
            let (translation_sources, _) =
                crate::bundle::extract_measure_translation_sources(&remaining);
            let dark_runtime = crate::compile_headless_source_with_translations(
                &path,
                &source,
                &translation_sources,
            )?;
            let mut errors = Vec::new();
            if let Err(err) = runner(
                path.clone(),
                source.clone(),
                runtime,
                compile_ms,
                light_args,
            ) {
                errors.push(format!("light: {err}"));
            }
            if let Err(err) = runner(path, source, dark_runtime, compile_ms, dark_args) {
                errors.push(format!("dark: {err}"));
            }
            let captured = if capture_json {
                THEME_JSON_CAPTURE.with(|slot| slot.borrow_mut().take())
            } else {
                None
            };
            if errors.is_empty() {
                if let Some(outputs) = captured {
                    let combined = combine_theme_json_outputs(&outputs)?;
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&combined).map_err(|e| e.to_string())?
                    );
                }
                Ok(())
            } else {
                Err(format!("theme audit failed ({})", errors.join("; ")))
            }
        }
        None => runner(path, source, runtime, compile_ms, remaining),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(items: &[&str]) -> Vec<String> {
        items.iter().map(|i| (*i).to_owned()).collect()
    }

    #[test]
    fn combines_theme_both_json_as_single_document() {
        let combined = combine_theme_json_outputs(&[
            r#"{"status":"ok","theme":"light"}"#.to_owned(),
            r#"{"status":"ok","theme":"dark"}"#.to_owned(),
        ])
        .unwrap();
        assert_eq!(combined["themes"]["light"]["theme"], "light");
        assert_eq!(combined["themes"]["dark"]["theme"], "dark");
        assert!(wants_json_output(&s(&["--output", "json"])));
        assert!(wants_json_output(&s(&["--output=json"])));
        assert!(wants_json_output(&s(&[])));
        assert!(wants_json_output(&s(&["--output", "summary"])));
        assert!(!wants_json_output(&s(&["--output", "quiet"])));
    }

    #[test]
    fn extract_theme_override_handles_valid_and_invalid_values() {
        let (mode, rest) =
            extract_theme_override(s(&["--theme", "dark", "--output", "compact"])).unwrap();
        assert_eq!(mode, Some(ThemeOverride::Dark));
        assert_eq!(rest, s(&["--output", "compact"]));

        let (mode, rest) = extract_theme_override(s(&["--theme=both", "--scale", "2"])).unwrap();
        assert_eq!(mode, Some(ThemeOverride::Both));
        assert_eq!(rest, s(&["--scale", "2"]));

        let (mode, rest) = extract_theme_override(s(&["--theme", "light"])).unwrap();
        assert_eq!(mode, Some(ThemeOverride::Light));
        assert!(rest.is_empty());

        let (mode, rest) = extract_theme_override(s(&["--output", "json"])).unwrap();
        assert_eq!(mode, None);
        assert_eq!(rest, s(&["--output", "json"]));

        assert!(extract_theme_override(s(&["--theme"])).is_err());
        assert!(extract_theme_override(s(&["--theme", "sepia"])).is_err());
    }

    #[test]
    fn expand_args_suffixes_every_per_theme_output_path() {
        let base = s(&[
            "--annotate",
            "out/annot.png",
            "--frames-dir=out/frames",
            "--scenario-dir",
            "out/scenario",
            "--sweep-scroll-dir",
            "out/sweep",
        ]);
        let light = expand_args_for_theme(&base, "light", true);
        let joined = light.join(" ");
        assert!(joined.contains("out/annot-light.png"), "{joined}");
        assert!(joined.contains("--frames-dir=out/frames-light"), "{joined}");
        assert!(joined.contains("out/scenario-light"), "{joined}");
        assert!(joined.contains("out/sweep-light"), "{joined}");
        let dark = expand_args_for_theme(&base, "dark", true);
        let joined = dark.join(" ");
        assert!(joined.contains("out/annot-dark.png"), "{joined}");
        assert!(joined.contains("--frames-dir=out/frames-dark"), "{joined}");
        assert!(joined.contains("out/scenario-dark"), "{joined}");
        assert!(joined.contains("out/sweep-dark"), "{joined}");
    }

    #[test]
    fn expand_args_prepends_system_theme_and_suffixes_output_paths_when_both() {
        let base = s(&[
            "--snapshot",
            "out/app.png",
            "--diff=out/diff.png",
            "--report-html",
            "out/report.html",
            "--baseline",
            "base.png",
        ]);
        let single = expand_args_for_theme(&base, "dark", false);
        assert_eq!(&single[..2], &["--system-theme", "dark"]);
        assert_eq!(&single[2..], base.as_slice());

        let light = expand_args_for_theme(&base, "light", true);
        assert_eq!(&light[..2], &["--system-theme", "light"]);
        assert_eq!(light[3], "out/app-light.png");
        assert_eq!(light[4], "--diff=out/diff-light.png");
        assert_eq!(light[6], "out/report-light.html");
        assert_eq!(light[8], "base.png");
    }

    #[test]
    fn expand_args_suffixes_directory_and_annotate_outputs_when_both() {
        let base = s(&[
            "--annotate=out/annot.png",
            "--frames-dir",
            "out/frames",
            "--scenario-dir",
            "out/scenario",
            "--sweep-scroll-dir",
            "out/sweep",
            "--output",
            "json",
        ]);
        let light = expand_args_for_theme(&base, "light", true);
        assert_eq!(
            light,
            s(&[
                "--system-theme",
                "light",
                "--annotate=out/annot-light.png",
                "--frames-dir",
                "out/frames-light",
                "--scenario-dir",
                "out/scenario-light",
                "--sweep-scroll-dir",
                "out/sweep-light",
                "--output",
                "json",
            ])
        );
    }

    #[test]
    fn suffix_path_handles_extensions_and_no_extension() {
        assert_eq!(
            suffix_path_for_theme("dir/shot.png", "dark"),
            "dir/shot-dark.png"
        );
        assert_eq!(suffix_path_for_theme("shot.png", "light"), "shot-light.png");
        assert_eq!(suffix_path_for_theme("out/shot", "dark"), "out/shot-dark");
    }
}
