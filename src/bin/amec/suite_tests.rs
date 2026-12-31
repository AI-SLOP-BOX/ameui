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

#[test]
fn resolve_case_path_prefers_manifest_dir_and_neutralizes_option_like_paths() {
    let manifest_dir = Path::new("/tmp/suite-manifest-dir");
    assert_eq!(
        resolve_case_path(manifest_dir, "app.ame"),
        manifest_dir.join("app.ame")
    );
    assert_eq!(
        resolve_case_path(Path::new("."), "-app.ame"),
        PathBuf::from("./-app.ame")
    );
    assert_eq!(
        resolve_case_path(manifest_dir, "/abs/app.ame"),
        PathBuf::from("/abs/app.ame")
    );
}

#[test]
fn suite_arg_parser_rejects_missing_option_values() {
    let err = parse_args(&[
        "cases.json".to_owned(),
        "--artifacts".to_owned(),
        "--jobs".to_owned(),
    ])
    .unwrap_err();
    assert!(err.contains("--artifacts requires"), "{err}");

    let err = parse_args(&[
        "cases.json".to_owned(),
        "--jobs".to_owned(),
        "--format".to_owned(),
    ])
    .unwrap_err();
    assert!(err.contains("--jobs requires"), "{err}");
}

#[test]
fn suite_reports_panicking_worker_as_failed_case() {
    let dir = temp_dir("panic");
    let cases_path = dir.join("cases.json");
    fs::write(
        &cases_path,
        r#"[
  { "name": "panics", "file": "bad.ame", "viewport": "320x240" },
  { "name": "succeeds", "file": "good.ame", "viewport": "320x240" }
]"#,
    )
    .unwrap();
    let options = SuiteOptions {
        manifest_path: cases_path,
        jobs: 2,
        format: OutputFormat::Json,
        artifacts_dir: None,
    };
    struct PanickingRunner;
    impl CommandRunner for PanickingRunner {
        fn run_amec(&self, args: &[String]) -> Result<CommandOutcome, String> {
            if args.get(1).is_some_and(|path| path.ends_with("bad.ame")) {
                panic!("simulated worker panic");
            }
            Ok(CommandOutcome {
                success: true,
                stdout: "{}".to_owned(),
                stderr: String::new(),
            })
        }
    }
    let report = execute_suite(&options, &PanickingRunner).expect("suite executes");
    assert_eq!(report.total, 2);
    assert_eq!(report.cases.len(), 2);
    let panicked = report
        .cases
        .iter()
        .find(|case| case.name == "panics")
        .expect("panicked case present");
    assert!(!panicked.passed);
    assert!(
        panicked
            .error
            .as_deref()
            .unwrap_or("")
            .contains("panicked"),
        "{:?}",
        panicked.error
    );
    assert!(report.failed >= 1);
    let _ = fs::remove_dir_all(&dir);
}
