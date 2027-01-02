//! End-to-end coverage for the `amec` subcommands whose real `run()` paths were
//! not exercised by the existing CLI tests: `svg`, `fmt`, `visual`, `snapshot`
//! and `new`.
//!
//! Every test invokes the compiled binary through `CARGO_BIN_EXE_amec` (the
//! same pattern as `tests/codegen_cli.rs`) so argument dispatch in `amec.rs`,
//! file I/O, PNG decoding and exit codes are all covered — not just the pure
//! helpers those commands call.

use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::atomic::{AtomicUsize, Ordering};

use serde_json::Value;

static TEMP_SEQ: AtomicUsize = AtomicUsize::new(0);

fn workspace_root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
}

#[test]
fn measure_click_dispatches_timeline_scrub_and_marker_delete() {
    let source = workspace_root().join("tests/fixtures/timeline_cli.ame");
    let output = amec(&[
        "measure",
        path_str(&source),
        "--viewport",
        "640x220",
        "--click",
        "at:84,36",
        "--click",
        "at:148,36",
        "--click",
        "at:148,36",
        "--assert-state",
        "scrubbed=true",
        "--assert-state",
        "deleted=true",
    ]);
    assert_ok(&output, "Timeline ruler click and marker double-click");
    assert_eq!(
        json_stdout(&output, "measure")["state_assertions_passed"],
        true
    );
}

/// Unique, self-cleaning temp directory. PID + in-process sequence keeps
/// parallel tests from stepping on each other even with a shared TMPDIR.
struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new(label: &str) -> Self {
        let seq = TEMP_SEQ.fetch_add(1, Ordering::Relaxed);
        let path =
            std::env::temp_dir().join(format!("amec_e2e_{}_{}_{}", label, std::process::id(), seq));
        let _ = std::fs::remove_dir_all(&path);
        std::fs::create_dir_all(&path).expect("unique temp directory");
        Self { path }
    }

    fn join(&self, name: &str) -> PathBuf {
        self.path.join(name)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn amec(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_amec"))
        .args(args)
        .output()
        .expect("amec binary runs")
}

fn amec_in_root(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_amec"))
        .current_dir(workspace_root())
        .args(args)
        .output()
        .expect("amec binary runs")
}

fn out_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn err_text(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn path_str(path: &Path) -> &str {
    path.to_str().expect("temp paths are UTF-8")
}

fn assert_ok(output: &Output, context: &str) {
    assert!(
        output.status.success(),
        "{context} failed:\nstdout: {}\nstderr: {}",
        out_text(output),
        err_text(output)
    );
}

fn json_stdout(output: &Output, context: &str) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "{context}: stdout is not JSON ({error}): {}",
            out_text(output)
        )
    })
}

/// Read the count from `<title>amec svg snapshot (N painted nodes)</title>`.
fn painted_node_count(svg: &str) -> usize {
    let after = svg
        .split_once("amec svg snapshot (")
        .map(|(_, rest)| rest)
        .expect("svg has a snapshot title");
    let digits: String = after.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().expect("numeric painted-node count")
}

#[test]
fn amec_svg_writes_svg_markup_with_painted_nodes() {
    let dir = TempDir::new("svg");
    let destination = dir.join("snapshot.svg");
    let output = amec_in_root(&[
        "svg",
        "examples/badge.ame",
        "--output",
        path_str(&destination),
    ]);
    assert_ok(&output, "amec svg --output");

    let svg = std::fs::read_to_string(&destination).expect("svg file written");
    assert!(svg.starts_with("<svg "), "svg root missing: {svg}");
    assert!(svg.contains("xmlns=\"http://www.w3.org/2000/svg\""));
    assert!(svg.trim_end().ends_with("</svg>"));
    let count = painted_node_count(&svg);
    assert!(count > 0, "expected painted nodes in svg: {svg}");
    let stdout = out_text(&output);
    assert!(stdout.contains("svg snapshot written"), "{stdout}");
    assert!(stdout.contains(&format!("({count} nodes)")), "{stdout}");
}

#[test]
fn amec_svg_honors_viewport_flags_on_stdout() {
    let output = amec_in_root(&[
        "svg",
        "examples/badge.ame",
        "--width",
        "640",
        "--height",
        "480",
    ]);
    assert_ok(&output, "amec svg stdout");
    let stdout = out_text(&output);
    assert!(stdout.contains("<svg "), "{stdout}");
    assert!(stdout.contains("viewBox=\"0 0 640 480\""), "{stdout}");
    assert!(painted_node_count(&stdout) > 0, "{stdout}");
}

const UNFORMATTED_AME: &str = "app FmtE2E {\nwindow { title: \"Fmt\" size: 320, 200 }\nview {\nCard {\nText(\"Hello\")\n}\n}\n}\n";

#[test]
fn amec_fmt_check_accepts_formatted_and_rejects_unformatted() {
    let dir = TempDir::new("fmt");
    let formatted = ame_ui::lang::format_source(UNFORMATTED_AME);
    assert_ne!(formatted, UNFORMATTED_AME, "fixture must need formatting");
    assert_eq!(
        ame_ui::lang::format_source(&formatted),
        formatted,
        "canonical form is idempotent"
    );

    let good = dir.join("formatted.ame");
    std::fs::write(&good, &formatted).expect("formatted fixture written");
    let accepted = amec(&["fmt", path_str(&good), "--check"]);
    assert_ok(&accepted, "amec fmt --check on formatted source");
    assert!(
        out_text(&accepted).contains("formatted"),
        "{}",
        out_text(&accepted)
    );

    let bad = dir.join("bad.ame");
    std::fs::write(&bad, UNFORMATTED_AME).expect("unformatted fixture written");
    let rejected = amec(&["fmt", path_str(&bad), "--check"]);
    assert!(
        !rejected.status.success(),
        "fmt --check must fail on unformatted source"
    );
    assert!(
        err_text(&rejected).contains("needs formatting"),
        "{}",
        err_text(&rejected)
    );
    assert_eq!(
        std::fs::read_to_string(&bad).expect("bad fixture still readable"),
        UNFORMATTED_AME,
        "--check must not modify the file"
    );
}

#[test]
fn amec_fmt_rewrites_unformatted_source() {
    let dir = TempDir::new("fmt_write");
    let file = dir.join("rewrite.ame");
    std::fs::write(&file, UNFORMATTED_AME).expect("fixture written");
    let output = amec(&["fmt", path_str(&file)]);
    assert_ok(&output, "amec fmt");
    assert_eq!(
        std::fs::read_to_string(&file).expect("rewritten file"),
        ame_ui::lang::format_source(UNFORMATTED_AME)
    );
}

/// Save a solid-colour 4x4 PNG; `actual` gets one pixel changed by the caller.
fn write_png(path: &Path, changed_pixel: Option<(u32, u32)>) {
    let mut image = image::RgbaImage::from_pixel(4, 4, image::Rgba([10, 20, 30, 255]));
    if let Some((x, y)) = changed_pixel {
        image.put_pixel(x, y, image::Rgba([210, 20, 30, 255]));
    }
    image.save(path).expect("tiny PNG written");
}

#[test]
fn amec_visual_accepts_identical_pngs() {
    let dir = TempDir::new("visual_same");
    let baseline = dir.join("baseline.png");
    let actual = dir.join("actual.png");
    write_png(&baseline, None);
    write_png(&actual, None);

    let output = amec(&[
        "visual",
        path_str(&baseline),
        path_str(&actual),
        "--case",
        "e2e-identical",
    ]);
    assert_ok(&output, "amec visual on identical PNGs");
    let report = json_stdout(&output, "visual report");
    assert_eq!(report["status"], "PASS");
    assert_eq!(report["passed"], true);
    assert_eq!(report["diff"]["changed_pixels"], 0);
    assert_eq!(report["case"]["name"], "e2e-identical");
    assert_eq!(report["case"]["size"], serde_json::json!([4, 4]));
    let digest = report["case"]["digest"]
        .as_str()
        .expect("case digest is a string");
    assert_eq!(digest.len(), 32, "digest: {digest}");
}

#[test]
fn amec_visual_fails_on_one_changed_pixel_and_honors_budget() {
    let dir = TempDir::new("visual_diff");
    let baseline = dir.join("baseline.png");
    let actual = dir.join("actual.png");
    write_png(&baseline, None);
    write_png(&actual, Some((2, 1)));

    let output = amec(&["visual", path_str(&baseline), path_str(&actual)]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "changed pixel must fail:\n{}",
        err_text(&output)
    );
    let report = json_stdout(&output, "visual report");
    assert_eq!(report["status"], "FAIL");
    assert_eq!(report["passed"], false);
    assert_eq!(report["diff"]["changed_pixels"], 1);
    assert_eq!(report["diff"]["bbox"], serde_json::json!([2, 1, 1, 1]));
    assert!(
        err_text(&output).contains("visual regression"),
        "{}",
        err_text(&output)
    );

    let tolerated = amec(&[
        "visual",
        path_str(&baseline),
        path_str(&actual),
        "--max-changed-pixels",
        "1",
    ]);
    assert_ok(&tolerated, "amec visual with a changed-pixel budget");
    let report = json_stdout(&tolerated, "tolerated visual report");
    assert_eq!(report["status"], "PASS");
    assert_eq!(report["diff"]["changed_pixels"], 1);
}

fn scene(width: u64, label: &str) -> Value {
    serde_json::json!({
        "theme": "dark",
        "width": width,
        "height": 720,
        "scale": 1.0,
        "items": [
            { "id": label, "kind": "text", "rect": [8, 12, 200, 24], "color": 4278190080u64 }
        ]
    })
}

#[test]
fn amec_snapshot_emits_digest_from_scene_json() {
    let dir = TempDir::new("snapshot");
    let scene_path = dir.join("scene.json");
    std::fs::write(&scene_path, scene(1280, "title").to_string()).expect("scene written");

    let output = amec(&["snapshot", "--scene", path_str(&scene_path)]);
    assert_ok(&output, "amec snapshot --scene");
    let report = json_stdout(&output, "snapshot report");
    let digest = report["capture_digest"]
        .as_str()
        .expect("capture_digest is a string");
    assert_eq!(digest.len(), 32, "digest: {digest}");
    assert!(
        digest.bytes().all(|byte| byte.is_ascii_hexdigit()),
        "digest must be hex: {digest}"
    );
    assert_eq!(report["status"], "PASS");
    assert_eq!(report["passed"], true);
    assert_eq!(report["scene_params"]["items"][0]["id"], "title");
}

#[test]
fn amec_snapshot_fails_when_baseline_digest_differs() {
    let dir = TempDir::new("snapshot_diff");
    let scene_path = dir.join("scene.json");
    let baseline_path = dir.join("baseline.json");
    std::fs::write(&scene_path, scene(1280, "title").to_string()).expect("scene written");
    std::fs::write(&baseline_path, scene(640, "title").to_string()).expect("baseline written");

    let output = amec(&[
        "snapshot",
        "--scene",
        path_str(&scene_path),
        "--baseline",
        path_str(&baseline_path),
    ]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "digest change must fail:\n{}",
        err_text(&output)
    );
    let report = json_stdout(&output, "snapshot diff report");
    assert_eq!(report["status"], "FAIL");
    assert_eq!(report["passed"], false);
    assert_eq!(report["snapshots_match"], false);
    assert_eq!(report["diff"]["equal"], false);
    assert!(
        err_text(&output).contains("snapshot check"),
        "{}",
        err_text(&output)
    );
}

#[test]
fn amec_new_android_scaffolds_expected_files() {
    let dir = TempDir::new("new");
    let project = dir.join("E2EDemo");
    // `new` takes the project name first; the destination goes in --output.
    let output = amec(&[
        "new",
        "E2EDemo",
        "--android",
        "--output",
        path_str(&project),
    ]);
    assert_ok(&output, "amec new --android");
    assert!(
        out_text(&output).contains("Created Android project"),
        "{}",
        out_text(&output)
    );

    for relative in [
        "ame.toml",
        "README.md",
        "settings.gradle.kts",
        "build.gradle.kts",
        "gradle.properties",
        "gradle/wrapper/gradle-wrapper.properties",
        "gradle/wrapper/gradle-wrapper.jar",
        "gradle/wrapper/gradle-wrapper.jar.sha256",
        "gradlew",
        "gradlew.bat",
        "app/build.gradle.kts",
        "app/src/main/AndroidManifest.xml",
        "rust/Cargo.toml",
        "rust/src/lib.rs",
        "rust/src/main.ame",
    ] {
        let file = project.join(relative);
        assert!(file.is_file(), "missing generated file: {}", file.display());
    }

    let manifest = std::fs::read_to_string(project.join("app/src/main/AndroidManifest.xml"))
        .expect("manifest");
    assert!(
        manifest.contains("android:value=\"ame_e2edemo\""),
        "{manifest}"
    );
    assert!(manifest.contains("android:label=\"E2EDemo\""), "{manifest}");
    let cargo = std::fs::read_to_string(project.join("rust/Cargo.toml")).expect("rust manifest");
    assert!(cargo.contains("name = \"ame_e2edemo\""), "{cargo}");
    let source = std::fs::read_to_string(project.join("rust/src/main.ame")).expect("main.ame");
    assert!(source.contains("app E2EDemo {"), "{source}");
}

#[test]
fn amec_new_ios_scaffolds_valid_manifest_and_plist() {
    let dir = TempDir::new("new_ios");
    let project = dir.join("E2EIos");
    let output = amec(&["new", "E2EIos", "--ios", "--output", path_str(&project)]);
    assert_ok(&output, "amec new --ios");

    let manifest = std::fs::read_to_string(project.join("ame.toml")).expect("ame.toml");
    assert!(
        manifest.contains("[language]") && manifest.contains("edition = \"2026\""),
        "{manifest}"
    );
    let plist = std::fs::read_to_string(project.join("ios/Info.plist")).expect("Info.plist");
    for key in [
        "CFBundleExecutable",
        "CFBundleIdentifier",
        "CFBundlePackageType",
        "UILaunchScreen",
        "UISupportedInterfaceOrientations",
    ] {
        assert!(plist.contains(key), "missing {key} in Info.plist:\n{plist}");
    }
    assert!(plist.contains("dev.ameui.e2eios"), "{plist}");
    assert!(project.join("rust/src/main.ame").is_file());
    let cargo = std::fs::read_to_string(project.join("rust/Cargo.toml")).expect("rust manifest");
    assert!(cargo.contains("name = \"ame-ios-e2eios\""), "{cargo}");
    assert!(cargo.contains("name = \"ame_ios_e2eios\""), "{cargo}");
    assert!(
        !cargo.contains("../../.."),
        "generated manifest must point at the Ame UI checkout: {cargo}"
    );
    let host = std::fs::read_to_string(project.join("rust/src/lib.rs")).expect("host lib.rs");
    assert!(
        host.contains("register_host_scene_lifecycle_backend"),
        "{host}"
    );
    let host_compact: String = host.split_whitespace().collect();
    assert!(host_compact.contains("program.run()"), "{host}");
}

#[test]
fn amec_new_web_scaffolds_static_host_page() {
    let dir = TempDir::new("new_web");
    let project = dir.join("E2EWeb");
    let output = amec(&["new", "E2EWeb", "--web", "--output", path_str(&project)]);
    assert_ok(&output, "amec new --web");
    assert!(
        out_text(&output).contains("Created Web project"),
        "{}",
        out_text(&output)
    );

    for relative in ["ame.toml", "README.md", "web/index.html", "web/main.ame"] {
        let file = project.join(relative);
        assert!(file.is_file(), "missing generated file: {}", file.display());
    }
    let html = std::fs::read_to_string(project.join("web/index.html")).expect("web/index.html");
    for marker in [
        "./pkg/ame_ui.js",
        "requestAnimationFrame",
        "pointercancel",
        "compositionstart",
        "compositionupdate",
        "compositionend",
        "clipboard_paste(",
        "dragover",
        "passive: false",
        "deltaMode",
        "free()",
        "pagehide",
    ] {
        assert!(html.contains(marker), "host page lost `{marker}`");
    }
    let source = std::fs::read_to_string(project.join("web/main.ame")).expect("web/main.ame");
    assert!(source.contains("app E2EWeb"), "{source}");
    let readme = std::fs::read_to_string(project.join("README.md")).expect("README.md");
    assert!(readme.contains("wasm-bindgen"), "{readme}");
}

#[test]
fn amec_measure_accepts_app_message_flag() {
    let dir = TempDir::new("app_message");
    let source = dir.join("app.ame");
    std::fs::write(
        &source,
        "app MsgTest {\n  window { title: \"Msg\" size: 400, 300 min_size: 320, 240 }\n  view { Text(\"ok\") }\n}\n",
    )
    .expect("source written");
    let output = amec(&[
        "measure",
        path_str(&source),
        "--app-message",
        "tick",
        "--output",
        "summary",
    ]);
    assert_ok(&output, "amec measure --app-message tick");
    let report = json_stdout(&output, "app_message summary");
    assert_eq!(report["passed"], true);
}

#[test]
fn amec_semantic_tree_outputs_measured_bounds_and_labels() {
    let dir = TempDir::new("semantic_probe");
    let source = dir.join("probe.ame");
    std::fs::write(
        &source,
        r##"app SemanticTreeProbe {
  theme dark;
  window { title: "Semantic Probe" size: 480, 240 min_size: 320, 180 }
  action go_home;
  action open_settings;
  view {
    Padding(20) {
      HStack(spacing: 12, align_items: center) {
        HitArea("ホームへ戻る", action: go_home) {
          Surface(padding: 8, radius: 6, background: "#232933") { Text("ホーム") }
        }
        IconButton("settings", action: open_settings, tone: ghost)
      }
    }
  }
}
"##,
    )
    .expect("probe written");
    let output = amec(&["semantic-tree", path_str(&source)]);
    assert_ok(&output, "amec semantic-tree");
    let nodes = json_stdout(&output, "semantic-tree json");
    let arr = nodes.as_array().expect("semantic-tree returns array");
    assert!(
        arr.iter().all(|n| {
            let b = n["bounds"].as_array().expect("bounds array");
            b[2].as_f64().unwrap_or(0.0) > 0.0 && b[3].as_f64().unwrap_or(0.0) > 0.0
        }),
        "all semantic nodes must have non-zero measured bounds: {nodes}"
    );
    assert!(
        arr.iter()
            .filter(|n| n["role"] == "button")
            .all(|n| !n["label"].as_str().unwrap_or("").trim().is_empty()),
        "all button nodes must have non-empty labels: {nodes}"
    );
}

#[test]
fn amec_doctor_accepts_declarative_docking_example() {
    let source = workspace_root().join("examples/declarative_docking.ame");
    let output = amec(&[
        "doctor",
        path_str(&source),
        "--strict-fmt",
        "--format",
        "json",
    ]);
    assert_ok(&output, "doctor on declarative_docking.ame");
    let report = json_stdout(&output, "doctor json");
    assert_eq!(report["passed"], 1, "doctor report: {report}");
    assert_eq!(report["failed"], 0, "doctor report: {report}");
}

#[test]
fn amec_measure_touch_targets_respect_density_and_min_override() {
    let dir = TempDir::new("touch_density");
    let source = dir.join("touch.ame");
    std::fs::write(
        &source,
        "app TouchDensity {\n  window { title: \"Touch\" size: 390, 844 min_size: 320, 480 }\n  theme {\n    mode: dark;\n    density: standard;\n  }\n  action noop;\n  view { Button(\"Ok\", action: noop) }\n}\n",
    )
    .expect("standard touch source written");
    let standard_default = amec(&[
        "measure",
        path_str(&source),
        "--width",
        "390",
        "--height",
        "844",
        "--assert-touch-targets",
        "--output",
        "summary",
    ]);
    assert_eq!(standard_default.status.code(), Some(1));
    assert_eq!(
        json_stdout(&standard_default, "standard default touch summary")["passed"],
        false
    );

    let standard_relaxed = amec(&[
        "measure",
        path_str(&source),
        "--width",
        "390",
        "--height",
        "844",
        "--assert-touch-targets",
        "--min-touch-target",
        "36",
        "--output",
        "summary",
    ]);
    assert_ok(&standard_relaxed, "standard touch audit at 36dp");
    assert_eq!(
        json_stdout(&standard_relaxed, "standard relaxed touch summary")["passed"],
        true
    );

    std::fs::write(
        &source,
        "app TouchDensity {\n  window { title: \"Touch\" size: 390, 844 min_size: 320, 480 }\n  theme {\n    mode: dark;\n    density: comfortable;\n  }\n  action noop;\n  view { Button(\"Ok\", action: noop) }\n}\n",
    )
    .expect("comfortable touch source written");
    let comfortable = amec(&[
        "measure",
        path_str(&source),
        "--width",
        "390",
        "--height",
        "844",
        "--assert-touch-targets",
        "--output",
        "summary",
    ]);
    assert_ok(&comfortable, "comfortable touch audit at 44dp");
    assert_eq!(
        json_stdout(&comfortable, "comfortable touch summary")["passed"],
        true
    );
}

#[test]
fn amec_measure_tactile_motion_example_passes_touch_targets() {
    let source = workspace_root().join("examples/tactile_motion.ame");
    let output = amec(&[
        "measure",
        path_str(&source),
        "--assert-touch-targets",
        "--output",
        "summary",
    ]);
    assert_ok(&output, "tactile_motion touch audit");
    assert_eq!(
        json_stdout(&output, "tactile_motion touch summary")["passed"],
        true
    );
}

#[test]
fn amec_check_json_reports_oversized_file_as_json() {
    let dir = TempDir::new("check_size");
    let huge = dir.join("huge.ame");
    let file = std::fs::File::create(&huge).expect("oversized fixture created");
    file.set_len(16 * 1024 * 1024 + 1).expect("fixture sized");
    let output = amec(&["check", "--format", "json", path_str(&huge)]);
    assert!(!output.status.success());
    let json = json_stdout(&output, "oversized check");
    assert_eq!(json["status"], "error");
    assert!(
        json["diagnostics"][0]["message"]
            .as_str()
            .is_some_and(|message| message.contains("16 MiB")),
        "unexpected JSON diagnostic: {json}"
    );
}

#[test]
fn amec_measure_accepts_source_after_flag_values_ending_in_ame() {
    let dir = TempDir::new("measure_source_order");
    let source = dir.join("order.ame");
    std::fs::write(
        &source,
        "app OrderProbe {\n  window { title: \"Order probe\" size: 320, 200 min_size: 200, 100 }\n  bind title: String = \"a\";\n  view { Text(\"{title}\") }\n}\n",
    )
    .expect("fixture written");
    let output = amec(&[
        "measure",
        "--bindings",
        "title=foo.ame",
        path_str(&source),
        "--output",
        "summary",
    ]);
    assert_ok(
        &output,
        "measure with a flag value ending in .ame before the source",
    );
    let report = json_stdout(&output, "measure summary");
    assert_eq!(report["passed"], true);
}

#[test]
fn amec_measure_detects_small_touch_targets() {
    let dir = TempDir::new("touch_targets");
    let source = dir.join("mobile.ame");
    std::fs::write(
        &source,
        "app TouchProbe {\n  window { title: \"Touch\" size: 390, 844 min_size: 320, 480 }\n  action noop;\n  view { Button(\"Ok\", action: noop, size: small) }\n}\n",
    )
    .expect("mobile ame written");
    let output = amec(&[
        "measure",
        path_str(&source),
        "--width",
        "390",
        "--height",
        "844",
        "--assert-touch-targets",
        "--output",
        "summary",
    ]);
    assert_eq!(output.status.code(), Some(1));
    let report = json_stdout(&output, "touch_targets summary");
    assert_eq!(report["passed"], false);
}

#[test]
fn amec_verify_dump_checks_rust_host_layout_json() {
    let dir = TempDir::new("verify_dump");
    let dump_ok = dir.join("ok.json");
    let ok_json = serde_json::json!({
        "viewport": [800, 600],
        "scale_factor": 1.0,
        "nodes": [{
            "id": 1,
            "identity": {"segments": []},
            "kind": "text",
            "label": "ok"
        }],
        "overflows": [],
        "paint_clips": [],
        "text_rasters": [],
        "layout_quality": {
            "edge_hugging_nodes": [],
            "unbalanced_empty_space": [],
            "off_center_controls": [],
            "default_gap_overconstrained": []
        }
    });
    std::fs::write(&dump_ok, serde_json::to_string_pretty(&ok_json).unwrap()).unwrap();
    let out_ok = amec(&["verify-dump", path_str(&dump_ok)]);
    assert_eq!(out_ok.status.code(), Some(0));
    let summary_ok = json_stdout(&out_ok, "verify-dump ok");
    assert_eq!(summary_ok["passed"], true);

    let dump_bad = dir.join("bad.json");
    let bad_json = serde_json::json!({
        "viewport": [800, 600],
        "scale_factor": 1.0,
        "nodes": [],
        "overflows": [{
            "parent": 1,
            "node": 2,
            "horizontal": true,
            "vertical": false,
            "overflow_x": 24.0,
            "overflow_y": 0.0
        }],
        "paint_clips": [],
        "text_rasters": [],
        "layout_quality": {
            "edge_hugging_nodes": [],
            "unbalanced_empty_space": [],
            "off_center_controls": [],
            "default_gap_overconstrained": []
        }
    });
    std::fs::write(&dump_bad, serde_json::to_string_pretty(&bad_json).unwrap()).unwrap();
    let out_bad = amec(&["verify-dump", path_str(&dump_bad)]);
    assert_eq!(out_bad.status.code(), Some(1));
    let summary_bad = json_stdout(&out_bad, "verify-dump bad");
    assert_eq!(summary_bad["passed"], false);
    assert_eq!(summary_bad["overflow_count"], 1);
}

const IMPORTED_THEME_LIB: &str = "const LIB_TITLE: String = \"Imported\";\n";
const IMPORTED_THEME_APP: &str = "import \"lib.ame\";\n\napp ImportedThemeE2E {\n  window { title: \"Imported\" size: 420, 280 min_size: 240, 160 }\n  theme dark;\n  view { VStack(spacing: 8) { Text(LIB_TITLE) } }\n}\n";

#[test]
fn measure_theme_both_expands_imports_and_emits_one_json_document() {
    let dir = TempDir::new("theme_both");
    std::fs::write(dir.join("lib.ame"), IMPORTED_THEME_LIB).expect("import lib written");
    let app = dir.join("app.ame");
    std::fs::write(&app, IMPORTED_THEME_APP).expect("importing app written");

    let output = amec(&[
        "measure",
        path_str(&app),
        "--width",
        "420",
        "--height",
        "280",
        "--theme",
        "both",
    ]);
    assert_ok(&output, "--theme both on an app with imports");
    let json = json_stdout(&output, "--theme both combined report");
    assert!(json["themes"]["light"].is_object(), "{json}");
    assert!(json["themes"]["dark"].is_object(), "{json}");
}

#[test]
fn measure_snapshot_state_reports_metadata_in_output() {
    let dir = TempDir::new("snapshot_state");
    let app = dir.join("app.ame");
    let source = "app SnapshotStateE2E {\n  window { title: \"Snapshot state\" size: 320, 200 min_size: 240, 160 }\n  action hover_me;\n  view { VStack(spacing: 8) { Button(\"Hover me\", action: hover_me) } }\n}\n";
    std::fs::write(&app, source).expect("snapshot state app written");
    let shot = dir.join("shot.png");
    let output = amec(&[
        "measure",
        path_str(&app),
        "--snapshot-state",
        "hover",
        "--snapshot",
        path_str(&shot),
        "--output",
        "json",
    ]);
    assert_ok(&output, "measure --snapshot-state hover");
    let json = json_stdout(&output, "snapshot state report");
    assert_eq!(json["snapshot_state"]["state"], "hover", "{json}");
    assert_eq!(json["snapshot_state"]["applied"], true, "{json}");
    assert_eq!(json["snapshot_state"]["target"], "Hover me", "{json}");
    assert!(shot.exists(), "snapshot PNG should be written");

    let missing_shot = dir.join("missing.png");
    let missing = amec(&[
        "measure",
        path_str(&app),
        "--snapshot-state",
        "focus:Missing",
        "--snapshot",
        path_str(&missing_shot),
        "--output",
        "json",
    ]);
    assert_ok(&missing, "measure --snapshot-state focus:Missing");
    let missing_json = json_stdout(&missing, "snapshot state missing target report");
    assert_eq!(
        missing_json["snapshot_state"]["applied"], false,
        "{missing_json}"
    );
}

const FIXED_WIDTH_APP: &str = "app MinWidthE2E {\n  window { title: \"Min width E2E\" size: 640, 400 min_size: 100, 100 }\n  view {\n    VStack(spacing: 0) {\n      Text(\"fixed\").frame(width: 620, height: 40)\n    }\n  }\n}\n";

#[test]
fn find_min_width_matches_the_normal_measure_layout() {
    let dir = TempDir::new("min_width_layout");
    let app = dir.join("app.ame");
    std::fs::write(&app, FIXED_WIDTH_APP).expect("fixed-width app written");

    let output = amec(&[
        "measure",
        path_str(&app),
        "--height",
        "400",
        "--max-overflows",
        "0",
        "--find-min-width",
        "600:640:10:1",
        "--output",
        "json",
    ]);
    assert_ok(&output, "--find-min-width without layout overrides");
    let json = json_stdout(&output, "find-min-width report");
    assert_eq!(json["min_passing_width"], 619, "{json}");
    assert_eq!(json["adjacent_failing_width"], 618, "{json}");

    let capped = amec(&[
        "measure",
        path_str(&app),
        "--height",
        "400",
        "--max-overflows",
        "0",
        "--content-max-width",
        "400",
        "--find-min-width",
        "600:900:100:100",
        "--output",
        "json",
    ]);
    assert!(
        !capped.status.success(),
        "--content-max-width must be honoured by --find-min-width: {}",
        out_text(&capped)
    );
}

#[test]
fn find_min_width_expands_imports() {
    let dir = TempDir::new("min_width_import");
    std::fs::write(dir.join("lib.ame"), IMPORTED_THEME_LIB).expect("import lib written");
    let app = dir.join("app.ame");
    std::fs::write(&app, IMPORTED_THEME_APP).expect("importing app written");
    let output = amec(&[
        "measure",
        path_str(&app),
        "--height",
        "400",
        "--find-min-width",
        "300:700:100:50",
        "--output",
        "json",
    ]);
    assert_ok(&output, "--find-min-width on an app with imports");
    let json = json_stdout(&output, "find-min-width import report");
    assert_eq!(json["found"], true, "{json}");
}

fn write_solid_frame(path: &Path, width: u32, height: u32, rgb: [u8; 3]) {
    image::RgbaImage::from_pixel(width, height, image::Rgba([rgb[0], rgb[1], rgb[2], 255]))
        .save(path)
        .expect("tiny frame PNG written");
}

#[test]
fn amec_frames_reports_sequence_metrics_json_and_text() {
    let dir = TempDir::new("frames_seq");
    write_solid_frame(&dir.join("f000.png"), 8, 8, [40, 40, 40]);
    write_solid_frame(&dir.join("f001.png"), 8, 8, [80, 80, 80]);
    write_solid_frame(&dir.join("f002.png"), 8, 8, [120, 120, 120]);

    let output = amec(&["frames", path_str(&dir.path)]);
    assert_ok(&output, "amec frames on a moving sequence");
    let report = json_stdout(&output, "frames report");
    assert_eq!(report["command"], "frames");
    assert_eq!(report["status"], "PASS");
    assert_eq!(report["passed"], true);
    assert_eq!(report["frame_count"], 3);
    assert_eq!(report["source"], "png");
    assert_eq!(report["size"], serde_json::json!([8, 8]));
    assert_eq!(report["frames"][0]["file"], "f000.png");
    assert!((report["frames"][0]["mean_luma"].as_f64().unwrap() - 40.0).abs() < 0.01);
    assert_eq!(report["frames"][0]["diff_prev"], Value::Null);
    assert!(
        (report["frames"][1]["diff_prev"]["mean_abs_diff"]
            .as_f64()
            .unwrap()
            - 40.0)
            .abs()
            < 0.01
    );
    assert_eq!(report["aggregate"]["motion_still"], false);
    assert_eq!(report["aggregate"]["static_pairs"], 0);
    assert_eq!(report["aggregate"]["black_frames"]["count"], 0);

    let text = amec(&["frames", path_str(&dir.path), "--format", "text"]);
    assert_ok(&text, "amec frames text output");
    let stdout = out_text(&text);
    assert!(stdout.contains("PASS:"), "{stdout}");
    assert!(stdout.contains("f001.png"), "{stdout}");
    assert!(stdout.contains("aggregate:"), "{stdout}");

    let help = amec(&["frames", "--help"]);
    assert_ok(&help, "amec frames --help");
    assert!(out_text(&help).contains("--min-motion F"));
}

#[test]
fn amec_frames_gates_static_and_black_sequences() {
    let dir = TempDir::new("frames_static");
    write_solid_frame(&dir.join("f000.png"), 4, 4, [0, 0, 0]);
    write_solid_frame(&dir.join("f001.png"), 4, 4, [0, 0, 0]);

    let output = amec(&["frames", path_str(&dir.path), "--min-motion", "0.5"]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "static sequence must fail --min-motion:\n{}",
        err_text(&output)
    );
    let report = json_stdout(&output, "static frames report");
    assert_eq!(report["status"], "FAIL");
    assert_eq!(report["aggregate"]["motion_still"], true);
    assert!(
        err_text(&output).contains("frames QC failed"),
        "{}",
        err_text(&output)
    );

    let black = amec(&["frames", path_str(&dir.path), "--max-black-frames", "1"]);
    assert_eq!(
        black.status.code(),
        Some(1),
        "two black frames exceed --max-black-frames 1:\n{}",
        err_text(&black)
    );
    let report = json_stdout(&black, "black frames report");
    assert_eq!(report["aggregate"]["black_frames"]["count"], 2);

    let text = amec(&[
        "frames",
        path_str(&dir.path),
        "--min-motion",
        "0.5",
        "--format",
        "text",
    ]);
    assert_eq!(text.status.code(), Some(1));
    assert!(out_text(&text).contains("FAIL:"), "{}", out_text(&text));
}

#[test]
fn amec_frames_reads_raw_rgba_buffers_and_regions() {
    let dir = TempDir::new("frames_raw");
    let mut bytes = Vec::new();
    for _y in 0..4 {
        for x in 0..4 {
            let value = if x < 2 { 255u8 } else { 0u8 };
            bytes.extend_from_slice(&[value, value, value, 255]);
        }
    }
    std::fs::write(dir.join("f000.rgba"), &bytes).expect("raw frame written");
    std::fs::write(dir.join("f001.rgba"), &bytes).expect("raw frame written");

    let output = amec(&[
        "frames",
        path_str(&dir.path),
        "--raw",
        "4x4",
        "--region",
        "left=0,0,2,4",
        "--region",
        "right=2,0,2,4",
        "--max-region-single-color-ratio",
        "0.9",
    ]);
    assert_eq!(
        output.status.code(),
        Some(1),
        "flat region must fail --max-region-single-color-ratio:\n{}",
        err_text(&output)
    );
    let report = json_stdout(&output, "raw frames report");
    assert_eq!(report["source"], "raw_rgba8");
    assert_eq!(report["frames"][0]["regions"][0]["name"], "left");
    assert_eq!(report["frames"][0]["regions"][0]["mean_luma"], 255.0);
    assert_eq!(report["frames"][0]["regions"][1]["mean_luma"], 0.0);
    assert_eq!(report["frames"][0]["dominant_ratio"], 0.5);

    let region_ok = amec(&[
        "frames",
        path_str(&dir.path),
        "--raw",
        "4x4",
        "--region",
        "left=0,0,2,4",
        "--min-region-luma",
        "200",
        "--max-region-luma",
        "255",
        "--min-motion",
        "0",
    ]);
    assert_ok(&region_ok, "region luma bounds pass on raw frames");
}
