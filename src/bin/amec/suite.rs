use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum SuiteManifest {
    Array(Vec<SuiteCaseInput>),
    Object { cases: Vec<SuiteCaseInput> },
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum ViewportInput {
    Text(String),
    Pair([u32; 2]),
    Object { width: u32, height: u32 },
}

impl ViewportInput {
    fn as_flag_value(&self) -> Result<String, String> {
        match self {
            Self::Text(text) => {
                let trimmed = text.trim();
                let Some((w, h)) = trimmed.split_once('x').or_else(|| trimmed.split_once('X'))
                else {
                    return Err(format!("invalid viewport `{trimmed}` (expected WxH)"));
                };
                let w: u32 = w
                    .trim()
                    .parse()
                    .map_err(|_| format!("invalid viewport width in `{trimmed}`"))?;
                let h: u32 = h
                    .trim()
                    .parse()
                    .map_err(|_| format!("invalid viewport height in `{trimmed}`"))?;
                if w == 0 || h == 0 {
                    return Err(format!("viewport dimensions must be > 0 in `{trimmed}`"));
                }
                Ok(format!("{w}x{h}"))
            }
            Self::Pair([w, h]) => {
                if *w == 0 || *h == 0 {
                    return Err("viewport dimensions must be > 0".to_owned());
                }
                Ok(format!("{w}x{h}"))
            }
            Self::Object { width, height } => {
                if *width == 0 || *height == 0 {
                    return Err("viewport dimensions must be > 0".to_owned());
                }
                Ok(format!("{width}x{height}"))
            }
        }
    }
}

#[derive(Debug, Clone, Deserialize)]
#[serde(untagged)]
enum SnapshotInput {
    Enabled(bool),
    Filename(String),
}

#[derive(Debug, Clone, Deserialize)]
struct SuiteCaseInput {
    #[serde(default)]
    name: Option<String>,
    file: String,
    #[serde(default)]
    viewport: Option<ViewportInput>,
    #[serde(default)]
    scale: Option<f32>,
    #[serde(default)]
    theme: Option<String>,
    #[serde(default)]
    locale: Option<String>,
    #[serde(default)]
    locales: Vec<String>,
    #[serde(default)]
    translations: Option<String>,
    #[serde(default)]
    strict_locales: bool,
    #[serde(default)]
    bindings: BTreeMap<String, serde_json::Value>,
    #[serde(default)]
    assertions: Vec<String>,
    #[serde(default)]
    args: Vec<String>,
    #[serde(default)]
    snapshot: Option<SnapshotInput>,
    #[serde(default)]
    scenario: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutputFormat {
    Json,
    Junit,
}

#[derive(Debug, Clone)]
struct SuiteOptions {
    manifest_path: PathBuf,
    jobs: usize,
    format: OutputFormat,
    artifacts_dir: Option<PathBuf>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct CaseResult {
    pub(crate) index: usize,
    pub(crate) name: String,
    pub(crate) file: String,
    pub(crate) viewport: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) scale: Option<f32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) theme: Option<String>,
    pub(crate) passed: bool,
    pub(crate) duration_ms: f64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) failed_assertion: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) error: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) artifacts_dir: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub(crate) struct SuiteReport {
    pub(crate) total: usize,
    pub(crate) passed: usize,
    pub(crate) failed: usize,
    pub(crate) duration_ms: f64,
    pub(crate) cases: Vec<CaseResult>,
}

#[derive(Debug, Clone)]
struct CommandOutcome {
    success: bool,
    stdout: String,
    stderr: String,
}

trait CommandRunner: Send + Sync {
    fn run_amec(&self, args: &[String]) -> Result<CommandOutcome, String>;
}

struct SubprocessRunner {
    exe: PathBuf,
}

impl CommandRunner for SubprocessRunner {
    fn run_amec(&self, args: &[String]) -> Result<CommandOutcome, String> {
        let output = Command::new(&self.exe)
            .args(args)
            .output()
            .map_err(|error| format!("failed to spawn `{}`: {error}", self.exe.display()))?;
        Ok(CommandOutcome {
            success: output.status.success(),
            stdout: String::from_utf8_lossy(&output.stdout).into_owned(),
            stderr: String::from_utf8_lossy(&output.stderr).into_owned(),
        })
    }
}

pub(super) fn usage() -> &'static str {
    "usage: amec suite CASES.json [--jobs N] [--format json|junit] [--artifacts DIR]"
}

pub(super) fn run(args: Vec<String>) -> Result<(), String> {
    if args
        .iter()
        .any(|arg| matches!(arg.as_str(), "--help" | "-h"))
    {
        println!("{}", usage());
        return Ok(());
    }
    let options = parse_args(&args)?;
    let exe = std::env::current_exe()
        .map_err(|error| format!("cannot locate current amec executable: {error}"))?;
    let runner = SubprocessRunner { exe };
    let report = execute_suite(&options, &runner)?;
    let rendered = match options.format {
        OutputFormat::Json => {
            serde_json::to_string_pretty(&report).map_err(|error| error.to_string())?
        }
        OutputFormat::Junit => format_junit_xml(&report),
    };
    println!("{rendered}");
    if report.failed > 0 {
        return Err(format!(
            "suite failed: {}/{} cases failed",
            report.failed, report.total
        ));
    }
    Ok(())
}

fn parse_args(args: &[String]) -> Result<SuiteOptions, String> {
    let mut manifest_path: Option<PathBuf> = None;
    let mut jobs: usize = 1;
    let mut format = OutputFormat::Json;
    let mut artifacts_dir: Option<PathBuf> = None;

    let mut i = 0;
    while i < args.len() {
        let arg = &args[i];
        match arg.as_str() {
            "--jobs" | "-j" => {
                let val = args
                    .get(i + 1)
                    .ok_or_else(|| "--jobs requires a positive integer".to_owned())?;
                jobs = val
                    .parse::<usize>()
                    .map_err(|_| format!("invalid --jobs value `{val}`"))?;
                if jobs == 0 {
                    return Err("--jobs must be at least 1".to_owned());
                }
                i += 2;
            }
            "--format" => {
                let val = args
                    .get(i + 1)
                    .ok_or_else(|| "--format requires `json` or `junit`".to_owned())?;
                format = match val.as_str() {
                    "json" => OutputFormat::Json,
                    "junit" => OutputFormat::Junit,
                    other => {
                        return Err(format!(
                            "unsupported --format `{other}` (expected `json` or `junit`)"
                        ));
                    }
                };
                i += 2;
            }
            "--artifacts" => {
                let val = args
                    .get(i + 1)
                    .ok_or_else(|| "--artifacts requires a directory path".to_owned())?;
                if val.trim().is_empty() {
                    return Err("--artifacts path cannot be empty".to_owned());
                }
                artifacts_dir = Some(PathBuf::from(val));
                i += 2;
            }
            flag if flag.starts_with('-') => {
                return Err(format!("unknown option `{flag}`\n{}", usage()));
            }
            positional => {
                if manifest_path.is_some() {
                    return Err(format!("unexpected positional argument `{positional}`"));
                }
                manifest_path = Some(PathBuf::from(positional));
                i += 1;
            }
        }
    }

    let manifest_path = manifest_path.ok_or_else(|| usage().to_owned())?;
    Ok(SuiteOptions {
        manifest_path,
        jobs,
        format,
        artifacts_dir,
    })
}

fn load_manifest(path: &Path) -> Result<Vec<SuiteCaseInput>, String> {
    let raw = fs::read_to_string(path)
        .map_err(|error| format!("failed to read `{}`: {error}", path.display()))?;
    let parsed: SuiteManifest = serde_json::from_str(&raw)
        .map_err(|error| format!("invalid suite JSON `{}`: {error}", path.display()))?;
    let cases = match parsed {
        SuiteManifest::Array(cases) => cases,
        SuiteManifest::Object { cases } => cases,
    };
    if cases.is_empty() {
        return Err(format!("suite `{}` contains no cases", path.display()));
    }
    Ok(cases)
}

fn resolve_case_path(manifest_dir: &Path, raw_path: &str) -> PathBuf {
    let path = PathBuf::from(raw_path);
    if path.is_absolute() || path.exists() {
        return path;
    }
    let joined = manifest_dir.join(&path);
    if joined.exists() { joined } else { path }
}

fn sanitize_slug(raw: &str) -> String {
    let mut slug = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' {
            slug.push(ch);
        } else {
            slug.push('_');
        }
    }
    let trimmed = slug.trim_matches('_');
    if trimmed.is_empty() {
        "case".to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn format_binding_value(value: &serde_json::Value) -> String {
    match value {
        serde_json::Value::String(s) => s.clone(),
        serde_json::Value::Bool(b) => b.to_string(),
        serde_json::Value::Number(n) => n.to_string(),
        other => other.to_string(),
    }
}

fn push_assertion_tokens(raw: &str, out: &mut Vec<String>) {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return;
    }
    if trimmed.starts_with("--")
        && let Some((flag, rest)) = trimmed.split_once(' ')
    {
        out.push(flag.to_owned());
        let rest = rest.trim();
        if !rest.is_empty() {
            out.push(rest.to_owned());
        }
        return;
    }
    out.push(trimmed.to_owned());
}

fn execute_suite(
    options: &SuiteOptions,
    runner: &dyn CommandRunner,
) -> Result<SuiteReport, String> {
    let suite_started = Instant::now();
    let cases = load_manifest(&options.manifest_path)?;
    let manifest_dir = options
        .manifest_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf();

    if let Some(dir) = &options.artifacts_dir {
        fs::create_dir_all(dir)
            .map_err(|error| format!("failed to create `{}`: {error}", dir.display()))?;
    }

    let total = cases.len();
    let worker_count = options.jobs.max(1).min(total);
    let next_index = Arc::new(AtomicUsize::new(0));
    let results: Arc<Mutex<Vec<Option<CaseResult>>>> = Arc::new(Mutex::new(vec![None; total]));

    std::thread::scope(|scope| {
        for _ in 0..worker_count {
            let next_index = Arc::clone(&next_index);
            let results = Arc::clone(&results);
            let cases = &cases;
            let manifest_dir = &manifest_dir;
            let artifacts_dir = options.artifacts_dir.as_deref();
            scope.spawn(move || {
                loop {
                    let idx = next_index.fetch_add(1, Ordering::Relaxed);
                    if idx >= cases.len() {
                        break;
                    }
                    let result =
                        run_single_case(idx, &cases[idx], manifest_dir, artifacts_dir, runner);
                    if let Ok(mut guard) = results.lock() {
                        guard[idx] = Some(result);
                    }
                }
            });
        }
    });

    let guard = results
        .lock()
        .map_err(|_| "suite worker lock poisoned".to_owned())?;
    let collected: Vec<CaseResult> = guard.iter().flatten().cloned().collect();
    let passed = collected.iter().filter(|case| case.passed).count();
    let failed = collected.len().saturating_sub(passed);
    Ok(SuiteReport {
        total: collected.len(),
        passed,
        failed,
        duration_ms: suite_started.elapsed().as_secs_f64() * 1000.0,
        cases: collected,
    })
}

fn run_single_case(
    index: usize,
    case: &SuiteCaseInput,
    manifest_dir: &Path,
    artifacts_root: Option<&Path>,
    runner: &dyn CommandRunner,
) -> CaseResult {
    let started = Instant::now();
    let case_name = case
        .name
        .clone()
        .unwrap_or_else(|| format!("case_{:03}", index + 1));
    let resolved_file = resolve_case_path(manifest_dir, &case.file);
    let file_str = resolved_file.to_string_lossy().into_owned();

    let viewport_str = match case.viewport.as_ref().map(ViewportInput::as_flag_value) {
        Some(Ok(vp)) => vp,
        Some(Err(err)) => {
            return CaseResult {
                index,
                name: case_name,
                file: file_str,
                viewport: "invalid".to_owned(),
                scale: case.scale,
                theme: case.theme.clone(),
                passed: false,
                duration_ms: started.elapsed().as_secs_f64() * 1000.0,
                failed_assertion: Some(err.clone()),
                error: Some(err),
                artifacts_dir: None,
            };
        }
        None => "default".to_owned(),
    };

    let case_artifacts = artifacts_root.map(|root| {
        let dir = root.join(format!("{:03}_{}", index + 1, sanitize_slug(&case_name)));
        let _ = fs::create_dir_all(&dir);
        dir
    });

    // 1. Verify `.ame` input with `amec check` before running `amec measure`.
    let mut check_args = vec![
        "check".to_owned(),
        file_str.clone(),
        "--format".to_owned(),
        "json".to_owned(),
    ];
    append_locale_args(&mut check_args, case, manifest_dir);
    let check_outcome = match runner.run_amec(&check_args) {
        Ok(outcome) => outcome,
        Err(error) => {
            return CaseResult {
                index,
                name: case_name,
                file: file_str,
                viewport: viewport_str,
                scale: case.scale,
                theme: case.theme.clone(),
                passed: false,
                duration_ms: started.elapsed().as_secs_f64() * 1000.0,
                failed_assertion: Some("amec check invocation failed".to_owned()),
                error: Some(error),
                artifacts_dir: case_artifacts
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned()),
            };
        }
    };
    if !check_outcome.success {
        let detail = first_non_empty(&[&check_outcome.stderr, &check_outcome.stdout])
            .unwrap_or_else(|| "amec check failed".to_owned());
        if let Some(dir) = &case_artifacts {
            let _ = fs::write(dir.join("check_error.log"), &detail);
        }
        return CaseResult {
            index,
            name: case_name,
            file: file_str,
            viewport: viewport_str,
            scale: case.scale,
            theme: case.theme.clone(),
            passed: false,
            duration_ms: started.elapsed().as_secs_f64() * 1000.0,
            failed_assertion: Some(format!("amec check failed: {detail}")),
            error: Some(detail),
            artifacts_dir: case_artifacts
                .as_ref()
                .map(|p| p.to_string_lossy().into_owned()),
        };
    }

    // 2. Build `amec measure` arguments.
    let mut measure_args = vec!["measure".to_owned(), file_str.clone()];
    if viewport_str != "default" {
        measure_args.push("--viewport".to_owned());
        measure_args.push(viewport_str.clone());
    }
    if let Some(scale) = case.scale {
        measure_args.push("--scale".to_owned());
        measure_args.push(scale.to_string());
    }
    if let Some(theme) = &case.theme {
        measure_args.push("--system-theme".to_owned());
        measure_args.push(theme.clone());
    }
    append_locale_args(&mut measure_args, case, manifest_dir);
    for (key, value) in &case.bindings {
        measure_args.push("--bindings".to_owned());
        measure_args.push(format!("{key}={}", format_binding_value(value)));
    }
    if let Some(snapshot) = &case.snapshot {
        let filename = match snapshot {
            SnapshotInput::Enabled(true) => Some("snapshot.png".to_owned()),
            SnapshotInput::Enabled(false) => None,
            SnapshotInput::Filename(name) => Some(name.clone()),
        };
        if let Some(name) = filename {
            let snap_path = if let Some(dir) = &case_artifacts {
                dir.join(
                    Path::new(&name)
                        .file_name()
                        .unwrap_or_else(|| std::ffi::OsStr::new("snapshot.png")),
                )
            } else {
                PathBuf::from(name)
            };
            measure_args.push("--snapshot".to_owned());
            measure_args.push(snap_path.to_string_lossy().into_owned());
        }
    }
    if let Some(scenario) = &case.scenario {
        let resolved_scenario = resolve_case_path(manifest_dir, scenario);
        measure_args.push("--scenario".to_owned());
        measure_args.push(resolved_scenario.to_string_lossy().into_owned());
        if let Some(dir) = &case_artifacts {
            let scenario_dir = dir.join("scenario");
            measure_args.push("--scenario-dir".to_owned());
            measure_args.push(scenario_dir.to_string_lossy().into_owned());
        }
    }
    for assertion in &case.assertions {
        push_assertion_tokens(assertion, &mut measure_args);
    }
    for extra in &case.args {
        measure_args.push(extra.clone());
    }
    if !measure_args.iter().any(|arg| arg == "--output") {
        measure_args.push("--output".to_owned());
        measure_args.push("json".to_owned());
    }

    let measure_outcome = match runner.run_amec(&measure_args) {
        Ok(outcome) => outcome,
        Err(error) => {
            return CaseResult {
                index,
                name: case_name,
                file: file_str,
                viewport: viewport_str,
                scale: case.scale,
                theme: case.theme.clone(),
                passed: false,
                duration_ms: started.elapsed().as_secs_f64() * 1000.0,
                failed_assertion: Some("amec measure invocation failed".to_owned()),
                error: Some(error),
                artifacts_dir: case_artifacts
                    .as_ref()
                    .map(|p| p.to_string_lossy().into_owned()),
            };
        }
    };

    if let Some(dir) = &case_artifacts {
        if !measure_outcome.stdout.trim().is_empty() {
            let _ = fs::write(dir.join("measure.json"), &measure_outcome.stdout);
        }
        if !measure_outcome.stderr.trim().is_empty() {
            let _ = fs::write(dir.join("stderr.log"), &measure_outcome.stderr);
        }
    }

    let failed_assertion = if measure_outcome.success {
        None
    } else {
        Some(extract_failed_assertion_detail(
            &measure_outcome.stdout,
            &measure_outcome.stderr,
        ))
    };

    CaseResult {
        index,
        name: case_name,
        file: file_str,
        viewport: viewport_str,
        scale: case.scale,
        theme: case.theme.clone(),
        passed: measure_outcome.success,
        duration_ms: started.elapsed().as_secs_f64() * 1000.0,
        failed_assertion: failed_assertion.clone(),
        error: failed_assertion,
        artifacts_dir: case_artifacts
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned()),
    }
}

fn append_locale_args(args: &mut Vec<String>, case: &SuiteCaseInput, manifest_dir: &Path) {
    if let Some(locale) = &case.locale {
        let resolved = resolve_case_path(manifest_dir, locale);
        if resolved.extension().and_then(|e| e.to_str()) == Some("ame") {
            args.push("--translations".to_owned());
        } else {
            args.push("--locales".to_owned());
        }
        args.push(resolved.to_string_lossy().into_owned());
    }
    for dir in &case.locales {
        let resolved = resolve_case_path(manifest_dir, dir);
        args.push("--locales".to_owned());
        args.push(resolved.to_string_lossy().into_owned());
    }
    if let Some(translations) = &case.translations {
        let resolved = resolve_case_path(manifest_dir, translations);
        args.push("--translations".to_owned());
        args.push(resolved.to_string_lossy().into_owned());
    }
    if case.strict_locales {
        args.push("--strict-locales".to_owned());
    }
}

fn extract_failed_assertion_detail(stdout: &str, stderr: &str) -> String {
    if let Ok(json) = serde_json::from_str::<serde_json::Value>(stdout)
        && let Some(obj) = json.as_object()
    {
        let mut details = Vec::new();
        for (key, value) in obj {
            if key.ends_with("_assertions")
                && let Some(arr) = value.as_array()
            {
                for item in arr {
                    if item.get("passed").and_then(|v| v.as_bool()) == Some(false) {
                        if let Some(expected) = item.get("expected_text").and_then(|v| v.as_str()) {
                            details.push(format!("{key}: expected_text=\"{expected}\""));
                        } else {
                            details.push(format!("{key}: {item}"));
                        }
                    }
                }
            }
        }
        if !details.is_empty() {
            return details.join("; ");
        }
    }
    first_non_empty(&[stderr, stdout]).unwrap_or_else(|| "amec measure failed".to_owned())
}

fn first_non_empty(candidates: &[&str]) -> Option<String> {
    candidates
        .iter()
        .map(|s| s.trim())
        .find(|s| !s.is_empty())
        .map(str::to_owned)
}

fn escape_xml(raw: &str) -> String {
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

pub(crate) fn format_junit_xml(report: &SuiteReport) -> String {
    let total_secs = report.duration_ms / 1000.0;
    let mut xml = String::new();
    xml.push_str("<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n");
    xml.push_str(&format!(
        "<testsuites tests=\"{}\" failures=\"{}\" time=\"{:.3}\">\n",
        report.total, report.failed, total_secs
    ));
    xml.push_str(&format!(
        "  <testsuite name=\"amec-suite\" tests=\"{}\" failures=\"{}\" time=\"{:.3}\">\n",
        report.total, report.failed, total_secs
    ));
    for case in &report.cases {
        let classname = format!("{}@{}", case.file, case.viewport);
        xml.push_str(&format!(
            "    <testcase name=\"{}\" classname=\"{}\" time=\"{:.3}\">\n",
            escape_xml(&case.name),
            escape_xml(&classname),
            case.duration_ms / 1000.0
        ));
        xml.push_str("      <properties>\n");
        xml.push_str(&format!(
            "        <property name=\"viewport\" value=\"{}\" />\n",
            escape_xml(&case.viewport)
        ));
        if let Some(scale) = case.scale {
            xml.push_str(&format!(
                "        <property name=\"scale\" value=\"{}\" />\n",
                scale
            ));
        }
        if let Some(theme) = &case.theme {
            xml.push_str(&format!(
                "        <property name=\"theme\" value=\"{}\" />\n",
                escape_xml(theme)
            ));
        }
        xml.push_str("      </properties>\n");
        if !case.passed {
            let message = case
                .failed_assertion
                .as_deref()
                .or(case.error.as_deref())
                .unwrap_or("assertion failed");
            xml.push_str(&format!(
                "      <failure message=\"{}\" type=\"AssertionError\">case={} viewport={} assertion={}</failure>\n",
                escape_xml(message),
                escape_xml(&case.name),
                escape_xml(&case.viewport),
                escape_xml(message),
            ));
        }
        xml.push_str("    </testcase>\n");
    }
    xml.push_str("  </testsuite>\n");
    xml.push_str("</testsuites>");
    xml
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    struct InProcessRunner;

    impl CommandRunner for InProcessRunner {
        fn run_amec(&self, args: &[String]) -> Result<CommandOutcome, String> {
            let cmd = args.first().map(String::as_str).unwrap_or("");
            match cmd {
                "check" => match crate::agent_cli::check_command(&args[1..]) {
                    Ok(()) => Ok(CommandOutcome {
                        success: true,
                        stdout: String::new(),
                        stderr: String::new(),
                    }),
                    Err(err) => Ok(CommandOutcome {
                        success: false,
                        stdout: String::new(),
                        stderr: err,
                    }),
                },
                "measure" => {
                    let rest = &args[1..];
                    let path = rest
                        .first()
                        .cloned()
                        .ok_or_else(|| "missing file".to_owned())?;
                    let arguments = rest[1..].to_vec();
                    let source = fs::read_to_string(&path).map_err(|e| e.to_string())?;
                    let (translation_sources, _) =
                        crate::bundle::extract_measure_translation_sources(&arguments);
                    let runtime =
                        crate::compile_headless_with_translations(&path, &translation_sources)?;
                    match crate::measure::run(path, source, runtime, 0.1, arguments) {
                        Ok(()) => Ok(CommandOutcome {
                            success: true,
                            stdout: "{\"ok\":true}".to_owned(),
                            stderr: String::new(),
                        }),
                        Err(err) => Ok(CommandOutcome {
                            success: false,
                            stdout: String::new(),
                            stderr: err,
                        }),
                    }
                }
                other => Err(format!("unexpected command `{other}`")),
            }
        }
    }

    fn temp_dir(name: &str) -> PathBuf {
        let nonce = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("amec-suite-{name}-{}-{nonce}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn suite_runs_matrix_continues_on_failure_and_emits_junit_and_json() {
        let dir = temp_dir("matrix");
        let ame_path = dir.join("suite.ame");
        fs::write(
            &ame_path,
            r#"
app MeasureSuiteProbe {
  window { title: "Suite probe" size: 640, 480 min_size: 320, 240 }
  theme dark;
  bind narrow: Bool = false;
  view {
    If(narrow) {
      VStack(spacing: 8) { Text("Narrow layout") Button("Open", action: open_project) }
    } else {
      HStack(spacing: 8) { Text("Wide layout") Button("Open", action: open_project) }
    }
  }
  action open_project;
}
"#,
        )
        .unwrap();

        let cases_path = dir.join("cases.json");
        fs::write(
            &cases_path,
            r#"[
  {
    "name": "wide_ok",
    "file": "suite.ame",
    "viewport": "640x480",
    "scale": 1.0,
    "theme": "dark",
    "bindings": { "narrow": false },
    "assertions": ["--assert-text", "Wide layout"],
    "snapshot": "snap.png"
  },
  {
    "name": "narrow_fail_assertion",
    "file": "suite.ame",
    "viewport": "360x640",
    "scale": 2.0,
    "theme": "light",
    "bindings": { "narrow": true },
    "assertions": ["--assert-text", "Wide layout"],
    "snapshot": "snap.png"
  },
  {
    "name": "narrow_ok",
    "file": "suite.ame",
    "viewport": "360x640",
    "bindings": { "narrow": true },
    "assertions": ["--assert-text", "Narrow layout"]
  }
]"#,
        )
        .unwrap();

        let artifacts_dir = dir.join("artifacts");
        let options = SuiteOptions {
            manifest_path: cases_path,
            jobs: 2,
            format: OutputFormat::Junit,
            artifacts_dir: Some(artifacts_dir.clone()),
        };

        let report = execute_suite(&options, &InProcessRunner).expect("suite executes");
        assert_eq!(report.total, 3);
        assert_eq!(report.passed, 2);
        assert_eq!(report.failed, 1);
        assert!(report.cases[0].passed);
        assert!(!report.cases[1].passed);
        assert!(
            report.cases[1]
                .failed_assertion
                .as_deref()
                .unwrap_or("")
                .contains("visible-text assertions failed"),
            "expected failed assertion detail, got: {:?}",
            report.cases[1]
        );
        // Case 3 still ran to completion after Case 2 failed.
        assert!(report.cases[2].passed);

        // Snapshots with identical filename `"snap.png"` did not collide.
        assert!(artifacts_dir.join("001_wide_ok/snap.png").exists());
        assert!(
            artifacts_dir
                .join("002_narrow_fail_assertion/snap.png")
                .exists()
        );

        let xml = format_junit_xml(&report);
        assert!(xml.contains("name=\"narrow_fail_assertion\""), "{xml}");
        assert!(xml.contains("value=\"360x640\""), "{xml}");
        assert!(xml.contains("<failure "), "{xml}");
    }

    #[test]
    fn suite_fails_invalid_ame_in_check_step_without_stopping_other_cases() {
        let dir = temp_dir("check-gate");
        let valid = dir.join("ok.ame");
        fs::write(
            &valid,
            r#"
app ValidSuiteApp {
  window { title: "Valid" size: 320, 240 min_size: 200, 120 }
  view { Text("Hello") }
}
"#,
        )
        .unwrap();
        let invalid = dir.join("bad.ame");
        fs::write(&invalid, "app Broken { view { UnknownWidget() } }").unwrap();

        let cases_path = dir.join("cases.json");
        fs::write(
            &cases_path,
            r#"{
  "cases": [
    { "name": "broken_case", "file": "bad.ame", "viewport": "320x240" },
    { "name": "valid_case", "file": "ok.ame", "viewport": "320x240" }
  ]
}"#,
        )
        .unwrap();

        let options = parse_args(&[
            cases_path.to_string_lossy().into_owned(),
            "--jobs".to_owned(),
            "2".to_owned(),
            "--format".to_owned(),
            "json".to_owned(),
        ])
        .unwrap();

        let calls = Arc::new(AtomicUsize::new(0));
        let calls_ref = Arc::clone(&calls);
        struct CountingRunner(Arc<AtomicUsize>);
        impl CommandRunner for CountingRunner {
            fn run_amec(&self, args: &[String]) -> Result<CommandOutcome, String> {
                self.0.fetch_add(1, Ordering::Relaxed);
                InProcessRunner.run_amec(args)
            }
        }
        let report = execute_suite(&options, &CountingRunner(calls_ref)).unwrap();
        assert_eq!(report.total, 2);
        assert_eq!(report.passed, 1);
        assert_eq!(report.failed, 1);
        assert!(!report.cases[0].passed);
        assert!(
            report.cases[0]
                .failed_assertion
                .as_deref()
                .unwrap_or("")
                .contains("amec check failed"),
            "{:?}",
            report.cases[0]
        );
        assert!(report.cases[1].passed);
        // broken_case only ran `check` (1 call), valid_case ran `check` + `measure` (2 calls) => 3 total.
        assert_eq!(calls.load(Ordering::Relaxed), 3);
    }
}
