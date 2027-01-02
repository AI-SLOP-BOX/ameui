use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    time::Instant,
};

use ame_ui::{
    app::Viewport,
    atomic_file::atomic_write,
    lang::{compile_file, emit_bytecode_amec, format_source},
    testing::UiTestHarness,
};
use serde_json::{Value, json};

pub(super) fn usage() -> &'static str {
    "usage: amec doctor PATH... [--format json|text] [--strict-fmt] [--fix-fmt]\n       amec doctor --env [--json] [--target android|ios|macos|linux|windows|web]\n\nBatch-verifies one or more .ame files or directories (compile + lowering + bytecode + headless render + fmt check). With --env, diagnoses the host toolchain and target prerequisites."
}

pub(super) fn run(args: Vec<String>) -> Result<(), String> {
    if args.iter().any(|arg| arg == "--env") {
        let remaining: Vec<String> = args.into_iter().filter(|arg| arg != "--env").collect();
        return crate::doctor_env::run_env(&remaining);
    }
    let mut format = "text".to_owned();
    let mut strict_fmt = false;
    let mut fix_fmt = false;
    let mut paths: Vec<PathBuf> = Vec::new();
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                let _ = writeln!(std::io::stdout(), "{}", usage());
                return Ok(());
            }
            "--format" => {
                let val = iter
                    .next()
                    .ok_or_else(|| "--format requires json or text".to_owned())?;
                if val != "json" && val != "text" {
                    return Err("--format must be json or text".to_owned());
                }
                format = val;
            }
            "--strict-fmt" => strict_fmt = true,
            "--fix-fmt" => fix_fmt = true,
            other if other.starts_with('-') => {
                return Err(format!("unexpected doctor argument `{other}`"));
            }
            other => paths.push(PathBuf::from(other)),
        }
    }
    if paths.is_empty() {
        return Err(usage().to_owned());
    }

    let mut files = Vec::new();
    for path in &paths {
        collect_ame_files(path, &mut files)?;
    }
    files.sort();
    files.dedup();
    if files.is_empty() {
        return Err("no .ame files found".to_owned());
    }

    // #2664: validate plugin manifests declared beside the checked sources.
    let mut checked_plugin_dirs = std::collections::BTreeSet::new();
    for file in &files {
        let Some(dir) = file.parent() else {
            continue;
        };
        if !checked_plugin_dirs.insert(dir.to_path_buf()) {
            continue;
        }
        let manifests = super::plugin_manifest::load_plugin_manifests_for_source(
            file.to_string_lossy().as_ref(),
        )
        .map_err(|error| error.to_string())?;
        if !manifests.is_empty() {
            super::plugin_manifest::merge_manifests(&manifests)
                .map_err(|error| error.to_string())?;
        }
    }

    let started = Instant::now();
    let mut passed = 0usize;
    let mut failed = 0usize;
    let mut unformatted = 0usize;
    let mut reports: Vec<Value> = Vec::with_capacity(files.len());

    for file in &files {
        let report = check_one_file(file, strict_fmt, fix_fmt);
        let ok = report["ok"].as_bool().unwrap_or(false);
        let fmt_ok = report["fmt_ok"].as_bool().unwrap_or(true);
        if !fmt_ok {
            unformatted += 1;
        }
        if ok {
            passed += 1;
        } else {
            failed += 1;
        }
        if format == "text" {
            let status = if ok { "OK" } else { "FAIL" };
            let fmt_tag = if fmt_ok { "" } else { " [unformatted]" };
            let ms = report["elapsed_ms"].as_f64().unwrap_or(0.0);
            if ok {
                let _ = writeln!(
                    std::io::stdout(),
                    "{status:4} {}{fmt_tag} ({ms:.1}ms)",
                    file.display()
                );
            } else {
                let err = report["error"].as_str().unwrap_or("unknown error");
                let _ = writeln!(
                    std::io::stdout(),
                    "{status:4} {}{fmt_tag} ({ms:.1}ms): {err}",
                    file.display()
                );
            }
        }
        reports.push(report);
    }

    let total_ms = started.elapsed().as_secs_f64() * 1000.0;
    if format == "json" {
        let payload = json!({
            "total": files.len(),
            "passed": passed,
            "failed": failed,
            "unformatted": unformatted,
            "elapsed_ms": (total_ms * 100.0).round() / 100.0,
            "files": reports,
        });
        let _ = writeln!(
            std::io::stdout(),
            "{}",
            serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?
        );
    } else {
        let _ = writeln!(
            std::io::stdout(),
            "doctor: {passed}/{} passed, {failed} failed, {unformatted} unformatted ({total_ms:.1}ms)",
            files.len()
        );
    }

    if failed > 0 {
        if format == "json" {
            Err(String::new())
        } else {
            Err(format!("amec doctor: {failed} file(s) failed"))
        }
    } else {
        Ok(())
    }
}

pub(crate) fn collect_ame_files(path: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let mut visited_dirs = std::collections::HashSet::new();
    collect_ame_files_inner(path, out, &mut visited_dirs)
}

fn collect_ame_files_inner(
    path: &Path,
    out: &mut Vec<PathBuf>,
    visited_dirs: &mut std::collections::HashSet<PathBuf>,
) -> Result<(), String> {
    if path.is_file() {
        out.push(path.to_path_buf());
        return Ok(());
    }
    if path.is_dir() {
        let canonical = fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        if !visited_dirs.insert(canonical) {
            return Ok(());
        }
        let entries = fs::read_dir(path).map_err(|e| format!("{}: {e}", path.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| format!("{}: {e}", path.display()))?;
            let child = entry.path();
            if child.is_dir() {
                collect_ame_files_inner(&child, out, visited_dirs)?;
            } else if child.extension().and_then(|s| s.to_str()) == Some("ame") {
                out.push(child);
            }
        }
        return Ok(());
    }
    Err(format!("{}: path not found", path.display()))
}

fn check_one_file(path: &Path, strict_fmt: bool, fix_fmt: bool) -> Value {
    let t0 = Instant::now();
    let path_str = path.to_string_lossy().into_owned();
    let source = match crate::io_guard::read_text_bounded(path, crate::io_guard::MAX_TEXT_BYTES) {
        Ok(s) => s,
        Err(e) => {
            return json!({
                "file": path_str,
                "ok": false,
                "fmt_ok": false,
                "stage": "io",
                "error": e.to_string(),
                "elapsed_ms": t0.elapsed().as_secs_f64() * 1000.0,
            });
        }
    };
    let formatted = format_source(&source);
    let mut fmt_ok = formatted == source;
    if fix_fmt && !fmt_ok {
        if let Err(e) = atomic_write(path, formatted.as_bytes()) {
            return json!({
                "file": path_str,
                "ok": false,
                "fmt_ok": false,
                "stage": "fmt_write",
                "error": e.to_string(),
                "elapsed_ms": t0.elapsed().as_secs_f64() * 1000.0,
            });
        }
        fmt_ok = true;
    }
    if strict_fmt && !fmt_ok {
        return json!({
            "file": path_str,
            "ok": false,
            "fmt_ok": false,
            "stage": "fmt",
            "error": "needs formatting",
            "elapsed_ms": t0.elapsed().as_secs_f64() * 1000.0,
        });
    }

    let mut runtime = match compile_file(&path_str) {
        Ok(r) => r,
        Err(diag) => {
            if diag.message == "expected `app`" && is_valid_module_fragment(&source) {
                return json!({
                    "file": path_str,
                    "ok": true,
                    "fmt_ok": fmt_ok,
                    "stage": "module",
                    "elapsed_ms": (t0.elapsed().as_secs_f64() * 100000.0).round() / 100.0,
                });
            }
            return json!({
                "file": path_str,
                "ok": false,
                "fmt_ok": fmt_ok,
                "stage": "compile",
                "error": diag.to_string(),
                "elapsed_ms": t0.elapsed().as_secs_f64() * 1000.0,
            });
        }
    };
    runtime.initialize_lazy_windows_for_headless();

    if let Err(diag) = runtime.view_tree() {
        return json!({
            "file": path_str,
            "ok": false,
            "fmt_ok": fmt_ok,
            "stage": "lower",
            "error": diag.to_string(),
            "elapsed_ms": t0.elapsed().as_secs_f64() * 1000.0,
        });
    }

    if let Err(diag) = emit_bytecode_amec(&runtime) {
        return json!({
            "file": path_str,
            "ok": false,
            "fmt_ok": fmt_ok,
            "stage": "bytecode",
            "error": diag.to_string(),
            "elapsed_ms": t0.elapsed().as_secs_f64() * 1000.0,
        });
    }

    let viewport = Viewport {
        width: 1280,
        height: 800,
    };
    if let Err(err) = UiTestHarness::new_with_scale_factor(runtime, viewport, 1.0) {
        return json!({
            "file": path_str,
            "ok": false,
            "fmt_ok": fmt_ok,
            "stage": "measure",
            "error": err.to_string(),
            "elapsed_ms": t0.elapsed().as_secs_f64() * 1000.0,
        });
    }

    json!({
        "file": path_str,
        "ok": true,
        "fmt_ok": fmt_ok,
        "stage": "ok",
        "elapsed_ms": (t0.elapsed().as_secs_f64() * 100000.0).round() / 100.0,
    })
}

pub(crate) fn is_valid_module_fragment(source: &str) -> bool {
    let mut first_word: Option<&str> = None;
    for line in source.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with("//") {
            continue;
        }
        first_word = trimmed
            .split(|ch: char| ch.is_whitespace() || matches!(ch, '{' | '(' | ';'))
            .next()
            .filter(|w| !w.is_empty());
        break;
    }
    let Some(word) = first_word else {
        return false;
    };
    if !matches!(
        word,
        "import"
            | "const"
            | "component"
            | "record"
            | "enum"
            | "theme"
            | "font"
            | "fonts"
            | "translations"
            | "material"
            | "setting"
            | "shortcut"
            | "menu"
            | "undo"
            | "bind"
            | "state"
            | "action"
    ) {
        return false;
    }
    let mut braces = 0i32;
    let mut parens = 0i32;
    let mut brackets = 0i32;
    let mut in_string = false;
    let mut escaped = false;
    let mut chars = source.chars().peekable();
    while let Some(ch) = chars.next() {
        if in_string {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_string = false;
            }
            continue;
        }
        if ch == '/' && chars.peek() == Some(&'/') {
            while let Some(comment_char) = chars.next() {
                if comment_char == '\n' {
                    break;
                }
            }
            continue;
        }
        match ch {
            '"' => in_string = true,
            '{' => braces += 1,
            '}' => {
                braces -= 1;
                if braces < 0 {
                    return false;
                }
            }
            '(' => parens += 1,
            ')' => {
                parens -= 1;
                if parens < 0 {
                    return false;
                }
            }
            '[' => brackets += 1,
            ']' => {
                brackets -= 1;
                if brackets < 0 {
                    return false;
                }
            }
            _ => {}
        }
    }
    !in_string && braces == 0 && parens == 0 && brackets == 0
}

#[cfg(test)]
mod tests {
    use super::check_one_file;

    #[test]
    fn doctor_validates_lowering_and_strict_fmt() {
        let dir = std::env::temp_dir().join("amec_doctor_unit_test");
        let _ = std::fs::create_dir_all(&dir);
        let ok_path = dir.join("ok.ame");
        let bad_lower_path = dir.join("bad_lower.ame");

        std::fs::write(
            &ok_path,
            r#"app OkApp {
  window { title: "Ok" size: 400, 300 min_size: 200, 150 }
  view { Text("hi") }
}
"#,
        )
        .unwrap();
        std::fs::write(
            &bad_lower_path,
            r#"app BadLower {
  window {
    title: "Bad"
    size: 400, 300
    min_size: 200, 150
  }
  view {
    Text("hi").material(true)
  }
}
"#,
        )
        .unwrap();

        let ok_res = check_one_file(&ok_path, false, false);
        assert_eq!(ok_res["ok"], true, "expected ok: {ok_res}");
        assert_eq!(ok_res["stage"], "ok");

        let bad_res = check_one_file(&bad_lower_path, false, false);
        assert_eq!(bad_res["ok"], false);
        assert_eq!(bad_res["stage"], "lower");
        assert!(
            bad_res["error"]
                .as_str()
                .unwrap_or("")
                .contains("unknown material"),
            "unexpected error: {bad_res}"
        );

        let unfmt_path = dir.join("unfmt.ame");
        std::fs::write(
            &unfmt_path,
            "app Unfmt{window{title:\"U\" size:400,300 min_size:200,150} view{Text(\"hi\")}}",
        )
        .unwrap();
        let strict_fail = check_one_file(&unfmt_path, true, false);
        assert_eq!(strict_fail["ok"], false);
        assert_eq!(strict_fail["stage"], "fmt");

        let fixed = check_one_file(&unfmt_path, true, true);
        assert_eq!(fixed["ok"], true, "expected fixed: {fixed}");
        assert_eq!(fixed["fmt_ok"], true);

        let mod_path = dir.join("tokens.ame");
        std::fs::write(&mod_path, "const SPACE_SM: Int = 8;\n").unwrap();
        let mod_res = check_one_file(&mod_path, true, false);
        assert_eq!(mod_res["ok"], true, "expected module ok: {mod_res}");
        assert_eq!(mod_res["stage"], "module");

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

    #[cfg(unix)]
    #[test]
    fn collect_ame_files_skips_symlink_directory_cycles() {
        let dir =
            std::env::temp_dir().join(format!("amec_doctor_symlink_cycle_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.ame"), "const X: Int = 1;\n").unwrap();
        std::os::unix::fs::symlink(&dir, dir.join("loop")).unwrap();

        let mut files = Vec::new();
        super::collect_ame_files(&dir, &mut files).unwrap();

        assert_eq!(files, vec![dir.join("a.ame")]);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn module_fragment_ignores_braces_inside_line_comments() {
        assert!(super::is_valid_module_fragment(
            "const OPEN: String = \"{\"; // } stays commented\n"
        ));
    }
}
