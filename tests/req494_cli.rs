//! REQ-494 pins: AI-agent-friendly self-describing CLI.
//!
//! Each pin fails if its corresponding emission is removed from the `amec`
//! binary. The four sub-items are:
//!   1. `check --format json` -> structured diagnostics
//!   2. `schema`              -> widget/argument/modifier/theme/a11y catalog
//!   3. `measure --list-targets` -> interactive element inventory
//!   4. `check --dry-run --scenario` -> syntax + target validation

use std::{
    path::PathBuf,
    process::{Command, Output},
};

use serde_json::Value;

const BASE: &str = r#"
app AiFriendlyCliBase {
  window { title: "AI CLI" size: 400, 300 min_size: 240, 160 }
  bind query: String = "draft";
  bind done: Bool = false;
  action query_changed;
  action run;
  view {
    VStack(spacing: 8) {
      TextField(query, "Search", action: query_changed)
      Checkbox("Done", done, action: run)
      Button("Run", action: run)
    }
  }
}
"#;

fn temp_dir(tag: &str) -> PathBuf {
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("req494_{tag}_{}_{nonce}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn run_amec(dir: &PathBuf, args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_amec"))
        .current_dir(dir)
        .args(args)
        .output()
        .expect("amec runs")
}

fn parse_json(output: &Output) -> Value {
    serde_json::from_slice(&output.stdout).unwrap_or_else(|error| {
        panic!(
            "amec must print JSON: {error}\nstdout: {}\nstderr: {}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        )
    })
}

fn find_target<'a>(targets: &'a [Value], label: &str) -> &'a Value {
    targets
        .iter()
        .find(|target| target["label"].as_str() == Some(label))
        .unwrap_or_else(|| {
            panic!(
                "no target labelled `{label}` in {}",
                serde_json::json!(targets)
            )
        })
}

/// Pin (1): `amec check --format json` must return line/column/code/hint and
/// `valid_options` for a broken source, and a clean `ok` document for a valid
/// source. Removing the JSON emission makes this fail at `parse_json`.
#[test]
fn req494_check_json_reports_structured_diagnostics() {
    let dir = temp_dir("check");
    std::fs::write(
        dir.join("bad.ame"),
        "app Bad { window { title: \"B\" size: 400, 200 min_size: 240, 160 } view { Buton(\"x\") } }\n",
    )
    .unwrap();
    std::fs::write(dir.join("good.ame"), BASE).unwrap();

    let bad = run_amec(&dir, &["check", "--format", "json", "bad.ame"]);
    assert!(
        !bad.status.success(),
        "broken source must fail: {}",
        String::from_utf8_lossy(&bad.stderr)
    );
    let value = parse_json(&bad);
    assert_eq!(value["status"], "error", "status: {value}");
    let diagnostic = &value["diagnostics"][0];
    assert!(
        diagnostic["line"].as_u64().unwrap_or(0) >= 1,
        "line: {diagnostic}"
    );
    assert!(
        diagnostic["column"].as_u64().unwrap_or(0) >= 1,
        "column: {diagnostic}"
    );
    assert_eq!(diagnostic["code"], "unknown_widget", "code: {diagnostic}");
    assert!(
        diagnostic["message"]
            .as_str()
            .unwrap_or("")
            .contains("Buton"),
        "message: {diagnostic}"
    );
    assert!(
        diagnostic["hint"]
            .as_str()
            .unwrap_or("")
            .contains("did you mean"),
        "hint: {diagnostic}"
    );
    let options = diagnostic["valid_options"]
        .as_array()
        .expect("valid_options array");
    assert!(
        options.iter().any(|item| item == "Button"),
        "Button must be a valid option: {diagnostic}"
    );

    let good = run_amec(&dir, &["check", "--format", "json", "good.ame"]);
    assert!(
        good.status.success(),
        "valid source must pass: {}",
        String::from_utf8_lossy(&good.stderr)
    );
    let value = parse_json(&good);
    assert_eq!(value["status"], "ok", "status: {value}");
    assert_eq!(value["app_name"], "AiFriendlyCliBase");
    assert_eq!(value["diagnostics"].as_array().map(Vec::len), Some(0));

    std::fs::remove_dir_all(dir).unwrap();
}

/// Pin (2): `amec schema` must enumerate widgets with argument order, modifier
/// names, theme keys and accessibility keys as one JSON document.
#[test]
fn req494_schema_describes_widgets_arguments_modifiers_theme_accessibility() {
    let dir = temp_dir("schema");
    let out = run_amec(&dir, &["schema"]);
    assert!(
        out.status.success(),
        "schema: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let value = parse_json(&out);

    let widgets = value["widgets"].as_array().expect("widgets array");
    assert!(!widgets.is_empty(), "widgets must not be empty");
    let button = widgets
        .iter()
        .find(|widget| widget["name"] == "Button")
        .expect("Button widget documented");
    assert_eq!(
        button["argument_order"][0], "label",
        "argument order: {button}"
    );
    assert_eq!(button["children"], false);

    let all_names = value["widget_names"]
        .as_array()
        .expect("widget_names array");
    for name in ["Button", "TextField", "VStack", "Table"] {
        assert!(
            all_names.iter().any(|item| item == name),
            "widget_names must include {name}"
        );
    }
    let modifiers = value["modifiers"].as_array().expect("modifiers array");
    for modifier in ["padding", "frame", "grow", "accessibility"] {
        assert!(
            modifiers.iter().any(|item| item == modifier),
            "modifiers must include {modifier}"
        );
    }
    let theme = value["theme"].as_array().expect("theme array");
    for key in ["accent", "panel_radius", "background", "body_font_size"] {
        assert!(
            theme.iter().any(|item| item == key),
            "theme must include {key}"
        );
    }
    let accessibility = value["accessibility"]
        .as_array()
        .expect("accessibility array");
    for key in ["role", "name", "description", "reduced_motion"] {
        assert!(
            accessibility.iter().any(|item| item == key),
            "accessibility must include {key}"
        );
    }

    std::fs::remove_dir_all(dir).unwrap();
}

/// Pin (3): `amec measure --list-targets` must report the "Search" and "Run"
/// operation targets with label, role, bounds, current value and binding name.
#[test]
fn req494_list_targets_reports_search_and_run() {
    let dir = temp_dir("targets");
    std::fs::write(dir.join("app.ame"), BASE).unwrap();

    let out = run_amec(&dir, &["measure", "--list-targets", "app.ame"]);
    assert!(
        out.status.success(),
        "list-targets: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let value = parse_json(&out);
    assert_eq!(value["status"], "ok");
    let targets = value["targets"].as_array().expect("targets array");

    let search = find_target(targets, "Search");
    assert_eq!(search["role"], "textfield", "Search role: {search}");
    assert_eq!(search["typable"], true, "Search must be typable: {search}");
    assert_eq!(search["binding"], "query", "Search binding: {search}");
    assert_eq!(
        search["current_value"], "draft",
        "Search current value: {search}"
    );
    let bounds = search["bounds"].as_array().expect("bounds array");
    assert_eq!(bounds.len(), 4, "bounds must be [x, y, w, h]: {search}");
    assert!(
        bounds.iter().all(|item| item.is_number()),
        "bounds must be numeric: {search}"
    );

    let run = find_target(targets, "Run");
    assert_eq!(run["role"], "button", "Run role: {run}");
    assert_eq!(run["clickable"], true, "Run must be clickable: {run}");
    assert_eq!(run["action"], "run", "Run action: {run}");
    assert_eq!(run["typable"], false);

    let done = find_target(targets, "Done");
    assert_eq!(done["role"], "checkbox");
    assert_eq!(done["current_value"], false);
    assert_eq!(done["binding"], "done");

    assert_eq!(
        value["bindings"]["query"], "draft",
        "binding inventory: {value}"
    );

    // Without the flag the report is the ordinary measurement JSON, which has
    // no `targets` field — this proves the field is emitted by the flag path.
    let baseline = run_amec(&dir, &["measure", "app.ame"]);
    assert!(
        baseline.status.success(),
        "baseline measure: {}",
        String::from_utf8_lossy(&baseline.stderr)
    );
    let baseline = parse_json(&baseline);
    assert!(
        baseline.get("targets").is_none(),
        "no --list-targets => no targets field"
    );

    std::fs::remove_dir_all(dir).unwrap();
}

/// Pin (4): `check --dry-run` must validate a recorded scenario against the
/// live target list, reporting per-step resolution as JSON.
#[test]
fn req494_dry_run_validates_scenario_targets() {
    let dir = temp_dir("dryrun");
    std::fs::write(dir.join("app.ame"), BASE).unwrap();
    std::fs::write(
        dir.join("scenario.json"),
        r#"{"steps":[
            {"op":"type","label":"Search","value":"hello"},
            {"op":"click","label":"Run"},
            {"op":"action","name":"run"}
        ]}"#,
    )
    .unwrap();
    std::fs::write(
        dir.join("bad.json"),
        r#"{"steps":[{"op":"click","label":"Missing"}]}"#,
    )
    .unwrap();

    let good = run_amec(
        &dir,
        &[
            "check",
            "--dry-run",
            "--scenario",
            "scenario.json",
            "app.ame",
        ],
    );
    assert!(
        good.status.success(),
        "dry-run good: {}",
        String::from_utf8_lossy(&good.stderr)
    );
    let value = parse_json(&good);
    assert_eq!(value["status"], "ok", "dry-run status: {value}");
    assert_eq!(value["dry_run"], true);
    let steps = value["steps"].as_array().expect("steps array");
    assert_eq!(steps.len(), 3);
    assert!(
        steps.iter().all(|step| step["resolved"] == true),
        "all steps resolve: {value}"
    );
    assert!(value["target_count"].as_u64().unwrap_or(0) >= 3);

    let bad = run_amec(
        &dir,
        &["check", "--dry-run", "--scenario", "bad.json", "app.ame"],
    );
    assert!(!bad.status.success(), "unresolved target must fail");
    let value = parse_json(&bad);
    assert_eq!(value["status"], "error", "dry-run error status: {value}");
    assert_eq!(value["steps"][0]["resolved"], false);

    std::fs::remove_dir_all(dir).unwrap();
}
