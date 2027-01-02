use std::path::Path;
use std::process::Command;

fn workspace_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
}

fn generate(target: &str) -> String {
    let output = Command::new(env!("CARGO_BIN_EXE_amec"))
        .current_dir(workspace_root())
        .args([
            "codegen",
            "--target",
            target,
            "examples/ame_keyed_catalog.ame",
        ])
        .output()
        .expect("amec codegen runs");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("generated declarations are UTF-8")
}

#[test]
fn amec_codegen_emits_record_aware_typescript_and_python() {
    let typescript = generate("typescript");
    assert!(typescript.contains("export interface CatalogEntry"));
    assert!(typescript.contains("entries: CatalogEntry[];"));

    let python = generate("python");
    assert!(python.contains("class CatalogEntry(TypedDict):"));
    assert!(python.contains("entries: list[CatalogEntry]"));
}

#[test]
fn amec_tree_handles_lazy_virtual_list_examples() {
    // Headless CLI has no host to push virtual-list windows. It must seed a
    // default total so `lazy: true` examples still build a view tree.
    for path in [
        "examples/lazy_virtual_list.ame",
        "examples/lazy_horizontal_virtual_list.ame",
    ] {
        let output = Command::new(env!("CARGO_BIN_EXE_amec"))
            .current_dir(workspace_root())
            .args(["tree", path])
            .output()
            .expect("amec tree runs");
        assert!(
            output.status.success(),
            "{path}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        let tree: serde_json::Value = serde_json::from_slice(&output.stdout).expect("tree is JSON");
        assert!(tree["version"].is_number(), "{path} produced a tree");
    }
}

#[test]
fn amec_empty_source_reports_diagnostic_without_panicking() {
    let dir = std::env::temp_dir().join(format!("amec_empty_{}", std::process::id()));
    let _ = std::fs::create_dir_all(&dir);
    let file = dir.join("empty.ame");
    std::fs::write(&file, "").expect("empty fixture written");
    let output = Command::new(env!("CARGO_BIN_EXE_amec"))
        .args(["check", file.to_str().unwrap()])
        .output()
        .expect("amec check runs");
    assert!(!output.status.success(), "empty source is invalid");
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(!stderr.contains("panicked"), "must not panic: {stderr}");
}

#[test]
fn amec_check_json_reports_missing_file_as_json() {
    let missing = format!(
        "{}/missing_{}.ame",
        std::env::temp_dir().display(),
        std::process::id()
    );
    let output = Command::new(env!("CARGO_BIN_EXE_amec"))
        .args(["check", "--format", "json", &missing])
        .output()
        .expect("amec check runs");
    assert!(!output.status.success());
    let json: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("stdout must be valid JSON");
    assert_eq!(json["status"], "error");
    assert!(
        json["diagnostics"]
            .as_array()
            .is_some_and(|d| !d.is_empty())
    );
}

#[test]
fn amec_trace_rejects_excessive_frame_count() {
    let output = Command::new(env!("CARGO_BIN_EXE_amec"))
        .current_dir(workspace_root())
        .args(["trace", "examples/table.ame", "--frames", "100000"])
        .output()
        .expect("amec trace runs");
    assert!(!output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("at most 1000"), "{stderr}");
}

#[test]
fn amec_codegen_output_is_deterministic() {
    assert_eq!(generate("typescript"), generate("typescript"));
    assert_eq!(generate("python"), generate("python"));
}

#[test]
fn amec_export_assets_extracts_svg_files() {
    let temp_dir = std::env::temp_dir().join(format!("amec_export_test_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&temp_dir);

    let output = Command::new(env!("CARGO_BIN_EXE_amec"))
        .current_dir(workspace_root())
        .args([
            "export-assets",
            "examples/test_modal.ame",
            "--output",
            temp_dir.to_str().unwrap(),
        ])
        .output()
        .expect("amec export-assets runs");
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );

    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Successfully exported"));

    let exported = std::fs::read_dir(&temp_dir)
        .expect("temp dir exists")
        .filter_map(|e| e.ok())
        .collect::<Vec<_>>();
    assert!(!exported.is_empty(), "expected exported files in temp dir");
    let content = std::fs::read_to_string(exported[0].path()).expect("read exported file");
    assert!(content.contains("<svg"), "exported file must be SVG");

    let _ = std::fs::remove_dir_all(&temp_dir);
}

#[test]
fn amec_measure_sweep_width_resolves_imports() {
    // REQ-410: --sweep-width lowers multiple viewports, forcing measure to
    // re-compile the source per viewport. That path must use compile_file
    // (which expands `import`) just like the initial compile, otherwise the
    // re-compile fails with `unknown app declaration import`.
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let directory =
        std::env::temp_dir().join(format!("amec-sweep-import-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&directory).unwrap();
    let module = directory.join("sweep_sub.ame");
    let root = directory.join("sweep_main.ame");
    std::fs::write(&module, "component SweepLabel() { Text(\"Sweep\") }\n").unwrap();
    std::fs::write(
        &root,
        "import \"sweep_sub.ame\";\napp Req410 {\n  window { title: \"Req410\" size: 600, 600 min_size: 320, 120 }\n  view { SweepLabel() }\n}\n",
    )
    .unwrap();

    let output = Command::new(env!("CARGO_BIN_EXE_amec"))
        .current_dir(&directory)
        .args([
            "measure",
            "sweep_main.ame",
            "--sweep-width",
            "400:800:200",
            "--height",
            "600",
        ])
        .output()
        .expect("amec measure runs");
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    assert!(
        output.status.success(),
        "amec measure --sweep-width with import must succeed: {stderr}"
    );
    assert!(
        !stderr.contains("unknown app declaration import"),
        "no unresolved import error: {stderr}"
    );
    std::fs::remove_dir_all(directory).unwrap();
}

#[test]
fn amec_measure_system_theme_changes_snapshot() {
    // REQ-421: --system-theme dark must produce a different palette than light
    // even for an app with no explicit theme declaration.
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("amec-theme-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let app = dir.join("theme.ame");
    std::fs::write(
        &app,
        "app ThemeFollow { window { title: \"TF\" size: 400, 200 min_size: 240, 160 } view { Padding(20) { Card { Padding(12) { Text(\"System Theme Test\") } } } } }\n",
    )
    .unwrap();

    let snap = |name: &str, theme: &str| {
        let path = dir.join(name);
        let output = Command::new(env!("CARGO_BIN_EXE_amec"))
            .current_dir(&dir)
            .args([
                "measure",
                "theme.ame",
                "--system-theme",
                theme,
                "--snapshot",
                name,
            ])
            .output()
            .expect("amec measure runs");
        assert!(
            output.status.success(),
            "measure {theme}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        std::fs::read(&path).expect("snapshot written")
    };

    let light = snap("light.png", "light");
    let dark = snap("dark.png", "dark");
    assert_ne!(
        light, dark,
        "--system-theme dark and light must paint different snapshots (REQ-421)"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn amec_build_target_rust_emits_static_view_slice() {
    // REQ-204 phase: `amec build --target rust` emits a static-view Rust
    // slice that contains the app's declared view structure.
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("amec-aot-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let app = dir.join("aot.ame");
    std::fs::write(
        &app,
        "app AotProbe { window { title: \"AOT\" size: 400, 200 min_size: 240, 160 } view { VStack(spacing: 8) { Text(\"hello\") Text(\"world\") } } }\n",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_amec"))
        .current_dir(&dir)
        .args(["build", "--target", "rust", "aot.ame"])
        .output()
        .expect("amec build runs");
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    assert!(
        output.status.success(),
        "amec build --target rust: {stderr}"
    );
    let code = String::from_utf8(output.stdout).expect("UTF-8 Rust output");
    assert!(
        code.contains("pub fn static_view"),
        "emitted slice must define static_view: {code}"
    );
    assert!(
        code.contains("VStack") && code.contains("hello"),
        "emitted slice must contain the declared VStack/Text nodes: {code}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn amec_build_target_bytecode_writes_amec_blob() {
    // REQ-204 phase: `amec build --target bytecode` writes a binary .amec blob.
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("amec-amec-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let app = dir.join("aot.ame");
    std::fs::write(
        &app,
        "app AotBytes { window { title: \"AOT\" size: 400, 200 min_size: 240, 160 } view { Text(\"hello\") } }\n",
    )
    .unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_amec"))
        .current_dir(&dir)
        .args(["build", "--target", "bytecode", "aot.ame", "-o", "aot.amec"])
        .output()
        .expect("amec build runs");
    assert!(
        output.status.success(),
        "build bytecode: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let blob = std::fs::read(dir.join("aot.amec")).expect("blob written");
    assert!(
        blob.len() > 8,
        "bytecode blob should be non-trivial, got {} bytes",
        blob.len()
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn amec_check_accepts_new_dsl_slices() {
    // REQ-408/409/412: CLI check must accept the newly added DSL forms.
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("amec-dsl-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let sources = [
        (
            "req408.ame",
            "app R408 { window { title: \"R408\" size: 400, 200 min_size: 240, 160 } bind s: Float = 0.5; view { Text(\"x\").relative_frame(width: 0.78, height: 0.82, min_width: 320, max_width: 960, min_height: 240, max_height: 700) } }",
        ),
        (
            "req409.ame",
            "app R409 { window { title: \"R409\" size: 400, 200 min_size: 240, 160 } record Item { id: String; label: String; } bind items: List<Item> = []; action pick; view { HorizontalVirtualList(items, item, key: id, width: 300, height: 32, item_width: auto, overscan: 4, id: \"item_list\") { Button(\"{item.label}\", action: pick) } } }",
        ),
        (
            "req412.ame",
            "app R412 { window { title: \"R412\" size: 400, 200 min_size: 240, 160 } action run; view { CommandPalette(action: run, placeholder: \"Find a command…\") { Command(\"c\", \"Cmd\") } } }",
        ),
    ];
    for (name, source) in sources {
        std::fs::write(dir.join(name), source).unwrap();
        let output = Command::new(env!("CARGO_BIN_EXE_amec"))
            .current_dir(&dir)
            .args(["check", name])
            .output()
            .expect("amec check runs");
        assert!(
            output.status.success(),
            "amec check {name}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    }
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn amec_bundle_writes_manifest_and_source() {
    // REQ-223: `amec bundle` validates the source and emits a deterministic
    // distribution directory: the source (app.ame), a manifest naming the app
    // and its imported modules, and a one-line README.
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("amec-bundle-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(
        dir.join("bundle_sub.ame"),
        "component BundleLabel() { Text(\"Sub\") }\n",
    )
    .unwrap();
    std::fs::write(
        dir.join("bundle_main.ame"),
        "import \"bundle_sub.ame\";\napp Req223 {\n  window { title: \"Bundled App\" size: 400, 200 min_size: 240, 160 }\n  view { BundleLabel() }\n}\n",
    )
    .unwrap();

    let out = dir.join("out");
    let output = Command::new(env!("CARGO_BIN_EXE_amec"))
        .current_dir(&dir)
        .args(["bundle", "bundle_main.ame", "--out", "out"])
        .output()
        .expect("amec bundle runs");
    assert!(
        output.status.success(),
        "amec bundle: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let app = std::fs::read_to_string(out.join("app.ame")).expect("app.ame written");
    assert!(app.contains("app Req223"), "source copied verbatim: {app}");
    assert!(
        app.contains("import \"bundle_sub.ame\""),
        "import preserved: {app}"
    );

    let manifest = std::fs::read_to_string(out.join("manifest.json")).expect("manifest written");
    assert!(
        manifest.contains("Req223"),
        "manifest names app: {manifest}"
    );
    assert!(
        manifest.contains("bundle_sub.ame"),
        "manifest names imported module: {manifest}"
    );
    for field in ["app_name", "window_title", "target_platform", "imports"] {
        assert!(
            manifest.contains(field),
            "manifest has `{field}`: {manifest}"
        );
    }

    let readme = std::fs::read_to_string(out.join("README.txt")).expect("README written");
    assert!(
        readme.contains("amec run app.ame"),
        "README run line: {readme}"
    );

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn notebook_app_ame_compiles_and_measures() {
    // REQ-225: examples/notebook_app.ame is a practical notes app expressed
    // entirely in the .ame DSL. Keep the stock compiler and measurer green on
    // it, and prove the measurement actually paints a snapshot. Removing the
    // source file must make this pin fail at the `check` step.
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let snapshot = std::env::temp_dir().join(format!(
        "notebook_app_ame_{}_{nonce}.png",
        std::process::id()
    ));
    let _ = std::fs::remove_file(&snapshot);

    let check = Command::new(env!("CARGO_BIN_EXE_amec"))
        .current_dir(workspace_root())
        .args(["check", "examples/notebook_app.ame"])
        .output()
        .expect("amec check runs");
    assert!(
        check.status.success(),
        "amec check examples/notebook_app.ame must succeed: {}",
        String::from_utf8_lossy(&check.stderr)
    );

    let measure = Command::new(env!("CARGO_BIN_EXE_amec"))
        .current_dir(workspace_root())
        .args([
            "measure",
            "examples/notebook_app.ame",
            "--snapshot",
            snapshot.to_str().unwrap(),
        ])
        .output()
        .expect("amec measure runs");
    assert!(
        measure.status.success(),
        "amec measure examples/notebook_app.ame must succeed: {}",
        String::from_utf8_lossy(&measure.stderr)
    );
    assert!(
        std::fs::metadata(&snapshot)
            .map(|meta| meta.len() > 0)
            .unwrap_or(false),
        "measure must write a non-empty snapshot at {}",
        snapshot.display()
    );

    let _ = std::fs::remove_file(&snapshot);
}

#[test]
fn amec_build_rust_emits_basic_controls() {
    // REQ-424: Button / TextField / Checkbox must be static-view emittable
    // instead of failing `unsupported widget kind`.
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir =
        std::env::temp_dir().join(format!("amec-aot-controls-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let app = dir.join("controls.ame");
    let source = r##"
app AotControls {
  window { title: "Controls" size: 400, 300 min_size: 240, 160 }
  bind txt: String = "";
  bind flag: Bool = true;
  action inc;
  action text_changed;
  action toggled;
  view {
    VStack(spacing: 8) {
      Button("+1", action: inc)
      TextField(txt, "Input", action: text_changed)
      Checkbox("ok", flag, action: toggled)
    }
  }
}
"##;
    std::fs::write(&app, source).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_amec"))
        .current_dir(&dir)
        .args(["build", "--target", "rust", "controls.ame"])
        .output()
        .expect("amec build runs");
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    assert!(
        output.status.success(),
        "build --target rust with controls: {stderr}"
    );
    let code = String::from_utf8(output.stdout).expect("UTF-8 output");
    assert!(
        code.contains("ButtonView::new")
            && code.contains("TextFieldView::new")
            && code.contains("CheckboxView::new"),
        "emitted code must construct basic controls: {code}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn amec_build_rust_emits_conditional_if_branches() {
    // REQ-490: `amec build --target rust` must emit a `View::If` for a
    // state-dependent `If`, with only the active branch carried into the
    // static snapshot. Literal `If(true)` / `If(false)` are folded at lowering
    // and produce no `Conditional` node, so the snapshot conditions below read
    // a bind that is true / false at compile time — that is what reaches the
    // emitter as `ViewKind::Conditional`.
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("amec-aot-if-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let app = dir.join("cond.ame");
    let source = r##"
app AotConditional {
  window { title: "Cond" size: 400, 200 min_size: 240, 160 }
  bind condition_true: Bool = true
  bind condition_false: Bool = false
  view {
    VStack(spacing: 8) {
      If(condition_true) {
        Title("TRUE_BRANCH")
      } else {
        Title("FALSE_ALT_BRANCH")
      }
      If(condition_false) {
        Title("FALSE_THEN_BRANCH")
      } else {
        Title("ELSE_BRANCH")
      }
    }
  }
}
"##;
    std::fs::write(&app, source).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_amec"))
        .current_dir(&dir)
        .args(["build", "--target", "rust", "cond.ame"])
        .output()
        .expect("amec build runs");
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    assert!(
        output.status.success(),
        "build --target rust with If must succeed: {stderr}"
    );
    let code = String::from_utf8(output.stdout).expect("UTF-8 output");
    assert!(
        code.contains("View::If"),
        "emitted code must contain View::If: {code}"
    );
    assert!(
        code.contains("condition: true") && code.contains("condition: false"),
        "emitted If conditions must be literal snapshot bools: {code}"
    );
    assert!(
        code.contains("TRUE_BRANCH") && code.contains("ELSE_BRANCH"),
        "both active branches must be emitted: {code}"
    );
    assert!(
        !code.contains("FALSE_ALT_BRANCH") && !code.contains("FALSE_THEN_BRANCH"),
        "inactive branches must not be emitted: {code}"
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn amec_measure_inspect_emits_report_only_spacing_hud() {
    // REQ-448: `amec measure --inspect` must add an `inspect_hud` object built
    // from the existing headless measurement report (spacing/margin per node),
    // with no new GPU painting. Without the flag the field must be absent/null.
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("amec-inspect-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let app = dir.join("inspect.ame");
    std::fs::write(
        &app,
        "app InspectProbe { window { title: \"Inspect\" size: 400, 300 min_size: 240, 160 } view { VStack(spacing: 8) { Padding(12) { Text(\"First row\") } Padding(12) { Text(\"Second row\") } } } }\n",
    )
    .unwrap();

    let measure = |extra: &[&str]| {
        let mut args = vec!["measure", "inspect.ame"];
        args.extend_from_slice(extra);
        let output = Command::new(env!("CARGO_BIN_EXE_amec"))
            .current_dir(&dir)
            .args(&args)
            .output()
            .expect("amec measure runs");
        let stderr = String::from_utf8_lossy(&output.stderr).to_string();
        assert!(output.status.success(), "amec measure {extra:?}: {stderr}");
        serde_json::from_slice::<serde_json::Value>(&output.stdout)
            .unwrap_or_else(|error| panic!("measure must print JSON: {error}"))
    };

    let with = measure(&["--inspect"]);
    let hud = with
        .get("inspect_hud")
        .unwrap_or_else(|| panic!("--inspect must emit inspect_hud: {with}"));
    assert_eq!(hud["enabled"], true, "HUD must be enabled: {hud}");
    assert_eq!(
        hud["source"], "existing_measurement_report",
        "HUD source: {hud}"
    );
    assert_eq!(
        hud["painted"], false,
        "HUD is report-only, no GPU painting: {hud}"
    );
    assert_eq!(hud["overlay"], "report_only", "HUD overlay mode: {hud}");
    assert!(
        hud["node_count"].as_u64().unwrap_or(0) > 0,
        "HUD must count measured nodes: {hud}"
    );
    assert!(
        hud["nodes_with_spacing"].is_number(),
        "HUD must count nodes with spacing: {hud}"
    );
    assert!(
        hud["nodes"]
            .as_array()
            .is_some_and(|nodes| !nodes.is_empty()),
        "HUD must carry per-node spacing info: {hud}"
    );
    assert!(
        hud["frame_budget"].is_object(),
        "HUD must include frame budget: {hud}"
    );

    let without = measure(&[]);
    assert!(
        without
            .get("inspect_hud")
            .is_none_or(serde_json::Value::is_null),
        "inspect_hud must be absent/null without --inspect: {without}"
    );

    // The --inspect-hud alias must behave identically.
    let alias = measure(&["--inspect-hud"]);
    assert_eq!(alias["inspect_hud"]["enabled"], true, "alias HUD: {alias}");

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn amec_measure_frames_dir_writes_png_sequence() {
    // REQ-425: `--frames-dir` must dump a deterministic, time-advanced PNG
    // sequence of the current harness. Without the flag no directory is made.
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("amec-frames-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let app = dir.join("frames.ame");
    std::fs::write(
        &app,
        r##"app FramesProbe {
  window { title: "Frames" size: 320, 240 min_size: 240, 160 }
  bind fade: Float = 0.0;
  action start { fade = 1.0; }
  view {
    VStack(spacing: 8) {
      Button("Start", action: start)
      Text("Moving").opacity(fade).animate(duration_ms: 400, easing: linear)
    }.padding(12)
  }
}
"##,
    )
    .unwrap();
    let frames_dir = dir.join("frames");

    // Baseline: no --frames-dir must not create the output directory.
    let without = Command::new(env!("CARGO_BIN_EXE_amec"))
        .current_dir(&dir)
        .args(["measure", "frames.ame", "--action", "start"])
        .output()
        .expect("amec measure runs");
    assert!(
        without.status.success(),
        "baseline measure: {}",
        String::from_utf8_lossy(&without.stderr)
    );
    assert!(
        !frames_dir.exists(),
        "no frames directory may be created without --frames-dir"
    );

    let output = Command::new(env!("CARGO_BIN_EXE_amec"))
        .current_dir(&dir)
        .args([
            "measure",
            "frames.ame",
            "--action",
            "start",
            "--frames-dir",
            frames_dir.to_str().unwrap(),
            "--frame-count",
            "4",
        ])
        .output()
        .expect("amec measure runs");
    let stderr = String::from_utf8_lossy(&output.stderr).to_string();
    assert!(
        output.status.success(),
        "amec measure --frames-dir must succeed: {stderr}"
    );
    let report = serde_json::from_slice::<serde_json::Value>(&output.stdout)
        .unwrap_or_else(|error| panic!("measure must print JSON: {error}"));
    assert_eq!(report["frames"]["count"], 4, "frames summary: {report}");
    assert_eq!(report["frames"]["fps"], 30, "frames summary: {report}");
    assert_eq!(
        report["frames"]["dir"].as_str(),
        Some(frames_dir.to_str().unwrap()),
        "frames summary must name the output directory: {report}"
    );

    let mut files = std::fs::read_dir(&frames_dir)
        .expect("frames dir exists")
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().is_some_and(|extension| extension == "png"))
        .collect::<Vec<_>>();
    files.sort();
    assert_eq!(files.len(), 4, "expected four PNG frames: {files:?}");
    let mut images = Vec::with_capacity(files.len());
    for (index, path) in files.iter().enumerate() {
        assert_eq!(
            path.file_name().and_then(|name| name.to_str()),
            Some(format!("frame_{index:04}.png").as_str()),
            "sequential frame naming"
        );
        let bytes = std::fs::read(path).expect("frame PNG is readable");
        assert!(
            !bytes.is_empty(),
            "frame PNG must be nonzero: {}",
            path.display()
        );
        images.push(bytes);
    }
    assert!(
        images.iter().skip(1).any(|image| image != &images[0]),
        "at least two frames must differ in bytes (animation advanced)"
    );

    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn amec_measure_bench_interaction_measures_active_action_and_enforces_p95() {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!(
        "amec-bench-interaction-{}-{nonce}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let app = dir.join("bench_interaction.ame");
    std::fs::write(
        &app,
        r##"app BenchInteractionProbe {
  window { title: "Bench" size: 320, 200 min_size: 240, 160 }
  bind count: Int = 0;
  action bump { count = count + 1; }
  view {
    VStack(spacing: 8) {
      Button("Bump", action: bump)
      Text("count {count}")
    }
  }
}
"##,
    )
    .unwrap();

    let run = |budget: &str| {
        Command::new(env!("CARGO_BIN_EXE_amec"))
            .current_dir(&dir)
            .args([
                "measure",
                "bench_interaction.ame",
                "--action",
                "bump",
                "--bench-interaction",
                "--max-p95-ms",
                budget,
            ])
            .output()
            .expect("amec measure runs")
    };

    let generous = run("60000");
    let stderr = String::from_utf8_lossy(&generous.stderr).to_string();
    assert!(
        generous.status.success(),
        "measure with --bench-interaction must succeed under a generous budget: {stderr}"
    );
    let report: serde_json::Value = serde_json::from_slice(&generous.stdout)
        .unwrap_or_else(|error| panic!("measure must print JSON: {error}"));
    let bench = report["quality_assertions"]
        .as_array()
        .unwrap_or_else(|| panic!("quality_assertions expected: {report}"))
        .iter()
        .find(|assertion| assertion["kind"] == "interaction_benchmark")
        .unwrap_or_else(|| panic!("interaction_benchmark assertion missing: {report}"));
    let samples = bench["samples"].as_u64().unwrap();
    assert!(
        samples >= 1,
        "active interaction must produce measured samples: {bench}"
    );
    let p95 = bench["p95_ms"].as_f64().unwrap();
    assert!(
        p95 > 0.0 && p95.is_finite(),
        "p95 must be measured from active interactions: {bench}"
    );
    assert_eq!(bench["passed"], true, "generous budget must pass: {bench}");

    let tight = run("0.000001");
    let stderr = String::from_utf8_lossy(&tight.stderr).to_string();
    assert!(
        !tight.status.success(),
        "--max-p95-ms must fail when measured p95 exceeds the budget"
    );
    assert!(
        stderr.contains("interaction_benchmark"),
        "failure must name interaction_benchmark: {stderr}"
    );

    std::fs::remove_dir_all(dir).unwrap();
}
