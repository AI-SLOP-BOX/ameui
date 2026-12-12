use std::{
    fs,
    path::{Path, PathBuf},
    time::Instant,
};

use ame_ui::{
    app::Viewport,
    lang::{compile_file, emit_bytecode_amec, format_source},
    testing::UiTestHarness,
};
use serde_json::{Value, json};

pub(super) fn usage() -> &'static str {
    "usage: amec doctor PATH... [--format json|text] [--strict-fmt] [--fix-fmt]\n\nBatch-verifies one or more .ame files or directories (compile + lowering + bytecode + headless render + fmt check)."
}

pub(super) fn run(args: Vec<String>) -> Result<(), String> {
    let mut format = "text".to_owned();
    let mut strict_fmt = false;
    let mut fix_fmt = false;
    let mut paths: Vec<PathBuf> = Vec::new();
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--help" | "-h" => {
                println!("{}", usage());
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
                println!("{status:4} {}{fmt_tag} ({ms:.1}ms)", file.display());
            } else {
                let err = report["error"].as_str().unwrap_or("unknown error");
                println!("{status:4} {}{fmt_tag} ({ms:.1}ms): {err}", file.display());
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
        println!(
            "{}",
            serde_json::to_string_pretty(&payload).map_err(|e| e.to_string())?
        );
    } else {
        println!(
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

fn collect_ame_files(path: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    if path.is_file() {
        out.push(path.to_path_buf());
        return Ok(());
    }
    if path.is_dir() {
        let entries = fs::read_dir(path).map_err(|e| format!("{}: {e}", path.display()))?;
        for entry in entries {
            let entry = entry.map_err(|e| format!("{}: {e}", path.display()))?;
            let child = entry.path();
            if child.is_dir() {
                collect_ame_files(&child, out)?;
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
    let source = match fs::read_to_string(path) {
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
        if let Err(e) = fs::write(path, &formatted) {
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
            r#"app Unfmt{window{title:"U" size:400,300 min_size:200,150} view{Text("hi")}}"#,
        )
        .unwrap();
        let strict_fail = check_one_file(&unfmt_path, true, false);
        assert_eq!(strict_fail["ok"], false);
        assert_eq!(strict_fail["stage"], "fmt");

        let fixed = check_one_file(&unfmt_path, true, true);
        assert_eq!(fixed["ok"], true, "expected fixed: {fixed}");
        assert_eq!(fixed["fmt_ok"], true);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
