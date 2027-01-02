use std::{
    io::{self, BufRead, Write},
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
};

use ame_ui::{
    app::{App, State, StateContext, Viewport, WindowConfig},
    asset::{AssetData, AssetKey, AssetMime, AssetStore},
    event::AmeEvent,
    lang::{AmeRuntime, Value, compile},
    theme::Theme,
    view::ViewTree,
    widgets::{AssetRenderStatus, WidgetRenderer},
};
use vello::Scene;

struct JsonHost {
    tree: State<ViewTree>,
    theme: State<Theme>,
    assets: State<AssetStore>,
}

struct AmeProgramHost {
    program: Arc<Mutex<AmeRuntime>>,
    tree: State<ViewTree>,
    theme: State<Theme>,
    assets: State<AssetStore>,
    window: WindowConfig,
}

enum HostUpdate {
    Tree(ViewTree),
    Theme(Theme),
    Asset {
        key: AssetKey,
        data: Result<AssetData, String>,
    },
}

#[allow(clippy::large_enum_variant)]
enum ProgramUpdate {
    Binding {
        name: String,
        value: Value,
        json_value: serde_json::Value,
    },
    Theme(Theme),
    Asset {
        key: AssetKey,
        data: Result<AssetData, String>,
    },
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if let Some(index) = arguments.iter().position(|argument| argument == "--ame") {
        let source_path = arguments
            .get(index + 1)
            .ok_or("--ame requires a .ame source path")?;
        let source_path = PathBuf::from(source_path);
        let source = std::fs::read_to_string(&source_path)?;
        let mut program = compile(source_path.display().to_string(), &source)?;
        if arguments.iter().any(|argument| argument == "--transparent") {
            program.window.transparent = true;
        }
        if arguments.iter().any(|argument| argument == "--headless") {
            let stdin = io::stdin();
            let stdout = io::stdout();
            return run_ame_headless(stdin.lock(), stdout.lock(), program);
        }
        return run_ame_native(program);
    }

    if std::env::args().any(|argument| argument == "--validate-stream") {
        let stdin = io::stdin();
        let accepted = validate_stream(stdin.lock(), io::stdout().lock())?;
        eprintln!("validated stream: {accepted} accepted tree(s)");
        return Ok(());
    }

    if std::env::args().any(|argument| argument == "--validate-update-stream") {
        let stdin = io::stdin();
        let accepted = validate_update_stream(stdin.lock(), io::stdout().lock())?;
        eprintln!("validated update stream: {accepted} accepted update(s)");
        return Ok(());
    }

    if std::env::args().any(|argument| argument == "--validate-only") {
        let stdin = io::stdin();
        let mut lines = stdin.lock().lines();
        let line = lines
            .next()
            .ok_or("expected one ViewTree JSON line on stdin")??;
        let tree = read_tree(&line)?;
        println!(
            "{}",
            serde_json::json!({
                "type": "valid",
                "version": tree.version,
                "nodes": tree.node_paths().count(),
            })
        );
        return Ok(());
    }

    let initial = {
        let stdin = io::stdin();
        let mut lines = stdin.lock().lines();
        let line = lines
            .next()
            .ok_or("expected initial ViewTree JSON on stdin")??;
        read_tree(&line)?
    };

    if std::env::args().any(|argument| argument == "--headless") {
        let stdin = io::stdin();
        let stdout = io::stdout();
        return run_headless(stdin.lock(), stdout.lock(), initial);
    }

    println!(
        "{}",
        serde_json::json!({
            "type": "ready",
            "protocol_version": ame_ui::event::HOST_PROTOCOL_VERSION,
            "tree_version": ViewTree::CURRENT_VERSION,
        })
    );
    io::stdout().flush()?;

    ame_ui::app::run_with(|context: &StateContext| {
        let tree = context.state(initial);
        let theme = context.state(Theme::light());
        let assets = context.state(AssetStore::default());
        let updates = tree.clone();
        let theme_updates = theme.clone();
        let asset_updates = assets.clone();
        thread::spawn(move || {
            let stdin = io::stdin();
            for line in stdin.lock().lines() {
                match line {
                    Ok(line) => match read_update(&line) {
                        Ok(HostUpdate::Tree(tree)) => {
                            let mut store = asset_updates.get();
                            store.retain(&tree.asset_keys());
                            asset_updates.set(store);
                            updates.set(tree);
                        }
                        Ok(HostUpdate::Theme(theme)) => theme_updates.set(theme),
                        Ok(HostUpdate::Asset { key, data }) => {
                            if updates.get().asset_keys().contains(&key) {
                                let mut store = asset_updates.get();
                                store.insert(key, data);
                                asset_updates.set(store);
                            }
                        }
                        Err(error) => eprintln!("ignored invalid host update: {error}"),
                    },
                    Err(error) => {
                        eprintln!("ViewTree input closed: {error}");
                        break;
                    }
                }
            }
        });
        JsonHost {
            tree,
            theme,
            assets,
        }
    })?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{
        HostUpdate, ProgramUpdate, read_program_update, read_tree, read_update, validate_stream,
        validate_update_stream,
    };
    use ame_ui::event::{ActionValue, AmeEvent};
    use std::io::Cursor;

    #[test]
    fn stream_rejects_bad_updates_and_continues_to_later_trees() {
        let valid = format!(
            r#"{{"version":{},"root":{{"id":0,"identity":{{"segments":[]}},"kind":{{"type":"text","value":"ok"}},"children":[]}}}}"#,
            ame_ui::view::ViewTree::CURRENT_VERSION
        );
        let invalid_version = r#"{"version":999,"root":{"id":0,"identity":{"segments":[]},"kind":{"type":"text","value":"bad"},"children":[]}}"#;
        let input = format!("{valid}\n{{\"version\":\n{invalid_version}\n{valid}\n");
        let mut output = Vec::new();

        let accepted = validate_stream(Cursor::new(input), &mut output).unwrap();

        assert_eq!(accepted, 2);
        let reports = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(reports.len(), 4);
        assert_eq!(reports[0]["type"], "accepted");
        assert_eq!(reports[1]["type"], "rejected");
        assert_eq!(reports[2]["type"], "rejected");
        assert_eq!(reports[3]["type"], "accepted");
        assert_eq!(reports[3]["line"], 4);
    }

    #[test]
    fn host_updates_accept_only_supported_theme_names() {
        assert!(
            matches!(read_update(r#"{"type":"set_theme","theme":"dark"}"#), Ok(HostUpdate::Theme(theme)) if theme == ame_ui::theme::Theme::dark())
        );
        assert!(
            matches!(read_update(r#"{"type":"set_theme","theme":"light"}"#), Ok(HostUpdate::Theme(theme)) if theme == ame_ui::theme::Theme::light())
        );
        assert!(read_update(r#"{"type":"set_theme","theme":"auto"}"#).is_err());
        assert!(read_update(r#"{"type":"set_theme","theme":3}"#).is_err());
    }

    #[test]
    fn host_updates_apply_a_custom_accent_and_reject_bad_ones() {
        let themed =
            read_update(r##"{"type":"set_theme","theme":"dark","accent":"#E98245"}"##).unwrap();
        let HostUpdate::Theme(theme) = themed else {
            panic!("expected a theme update");
        };
        // REQ-713: a host palette is not shipped as a whole theme; the derived
        // ramp must follow the same rules as `theme { accent: ... }` in .ame.
        assert_eq!(
            theme.accent,
            vello::peniko::Color::from_rgb8(0xE9, 0x82, 0x45)
        );
        assert_eq!(
            theme.accent_hover,
            vello::peniko::Color::from_rgb8(0xE9u8 + 14, 0x82 + 14, 0x45 + 14)
        );
        assert_eq!(
            theme.accent_text,
            vello::peniko::Color::from_rgb8(20, 24, 28)
        );
        let HostUpdate::Theme(plain) =
            read_update(r#"{"type":"set_theme","theme":"dark"}"#).unwrap()
        else {
            panic!("expected a theme update");
        };
        assert_eq!(plain.accent, ame_ui::theme::Theme::dark().accent);
        assert_ne!(theme.accent, plain.accent);

        for bad in [
            r#"{"type":"set_theme","theme":"dark","accent":"orange"}"#,
            r##"{"type":"set_theme","theme":"dark","accent":"#ABC"}"##,
            r#"{"type":"set_theme","theme":"dark","accent":3}"#,
            r#"{"type":"set_theme","theme":"dark","palette":"brand"}"#,
        ] {
            assert!(read_update(bad).is_err(), "must reject {bad}");
        }

        let program =
            read_program_update(r##"{"type":"set_theme","theme":"light","accent":"#3888E8"}"##)
                .unwrap();
        let ProgramUpdate::Theme(theme) = program else {
            panic!("program mode must propagate the accented theme");
        };
        assert_eq!(
            theme.accent,
            vello::peniko::Color::from_rgb8(0x38, 0x88, 0xE8)
        );
    }

    #[test]
    fn v10_host_protocol_fixtures_match_the_protocol_schema() {
        assert_eq!(ame_ui::event::HOST_PROTOCOL_VERSION, 10);
        let fixtures: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/host-protocol-v10.json")).unwrap();
        let schema: serde_json::Value =
            serde_json::from_str(include_str!("../schemas/ame-host-protocol-v10.schema.json"))
                .unwrap();
        let validator = jsonschema::validator_for(&schema).unwrap();
        for case in fixtures["cases"].as_array().unwrap() {
            assert_eq!(
                validator.is_valid(&case["input"]),
                case["valid"].as_bool().unwrap(),
                "protocol fixture: {}",
                case["name"]
            );
        }
    }

    #[test]
    fn program_updates_enforce_schema_name_and_integer_limits() {
        let max_name = "a".repeat(128);
        assert!(
            read_program_update(&format!(
                r#"{{"type":"set_binding","name":"{max_name}","value":1}}"#
            ))
            .is_ok()
        );
        let too_long = "a".repeat(129);
        assert!(
            read_program_update(&format!(
                r#"{{"type":"set_binding","name":"{too_long}","value":1}}"#
            ))
            .is_err()
        );
        assert!(
            read_program_update(
                r#"{"type":"set_binding","name":"count","value":18446744073709551615}"#
            )
            .is_err()
        );
        assert!(
            read_program_update(
                r#"{"type":"set_binding","name":"count","value":9007199254740991}"#
            )
            .is_ok()
        );
        assert!(
            read_update(r#"{"type":"set_theme","theme":"dark","accent":"E98245"}"#).is_err(),
            "accent must include the leading #"
        );
    }

    #[test]
    fn typed_binding_updates_validate_type_and_rebuild_ame_tree() {
        let source = include_str!("../examples/host_bound_controls.ame");
        let mut program = ame_ui::lang::compile("host_bound_controls.ame", source).unwrap();
        let update =
            read_program_update(r#"{"type":"set_binding","name":"query","value":"東京"}"#).unwrap();
        let ProgramUpdate::Binding { name, value, .. } = update else {
            panic!("expected binding update");
        };
        program.set_binding(&name, value).unwrap();
        let tree = serde_json::to_string(&program.view_tree().unwrap()).unwrap();
        assert!(tree.contains("Query: 東京"));

        let wrong_type =
            read_program_update(r#"{"type":"set_binding","name":"query","value":false}"#).unwrap();
        let ProgramUpdate::Binding { name, value, .. } = wrong_type else {
            panic!("expected binding update");
        };
        assert!(program.set_binding(&name, value).is_err());
        assert!(
            read_program_update(r#"{"type":"set_binding","name":"missing","value":1}"#).is_ok()
        );
        assert!(
            read_program_update(r#"{"type":"set_binding","name":"query","value":null}"#).is_ok()
        );
    }

    #[test]
    fn shared_tree_fixtures_match_host_validation() {
        let fixtures: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/view-tree-v80.json")).unwrap();
        for case in fixtures["cases"].as_array().unwrap() {
            let input = case["input"].to_string();
            let result = read_tree(&input);
            assert_eq!(result.is_ok(), case["valid"], "fixture: {}", case["name"]);
        }
    }

    #[test]
    fn shared_asset_response_fixtures_match_host_validation() {
        let fixtures: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/asset-responses-v3.json"))
                .unwrap();
        let schema: serde_json::Value =
            serde_json::from_str(include_str!("../schemas/archive/ame-host-protocol-v4.schema.json"))
                .unwrap();
        let validator = jsonschema::validator_for(&schema).unwrap();
        for case in fixtures["cases"].as_array().unwrap() {
            let input = case["input"].to_string();
            let result = read_update(&input);
            assert_eq!(result.is_ok(), case["valid"], "fixture: {}", case["name"]);
            let schema_valid = case.get("schema_valid").unwrap_or(&case["valid"]);
            assert_eq!(
                validator.is_valid(&case["input"]),
                schema_valid.as_bool().unwrap(),
                "schema fixture: {}",
                case["name"]
            );
        }
    }

    #[test]
    fn shared_host_protocol_fixtures_match_the_protocol_schema() {
        let fixtures: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/host-protocol-v6.json")).unwrap();
        let schema: serde_json::Value =
            serde_json::from_str(include_str!("../schemas/archive/ame-host-protocol-v6.schema.json"))
                .unwrap();
        let validator = jsonschema::validator_for(&schema).unwrap();
        for case in fixtures["cases"].as_array().unwrap() {
            assert_eq!(
                validator.is_valid(&case["input"]),
                case["valid"].as_bool().unwrap(),
                "protocol fixture: {}",
                case["name"]
            );
        }
    }

    #[test]
    fn update_stream_reports_asset_errors_and_continues_after_invalid_records() {
        let valid_asset = r#"{"type":"asset_response","asset_id":"gallery.hero","revision":4,"mime":"image/png","data":"eA=="}"#;
        let invalid_asset = r#"{"type":"asset_response","asset_id":"photo","revision":1,"mime":"image/png","data":"eA==","error":"ambiguous"}"#;
        let valid_theme = r#"{"type":"set_theme","theme":"dark"}"#;
        let input = format!("{valid_asset}\n{invalid_asset}\n{valid_theme}\n");
        let mut output = Vec::new();
        let accepted = validate_update_stream(Cursor::new(input), &mut output).unwrap();
        let reports = String::from_utf8(output)
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str::<serde_json::Value>(line).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(accepted, 2);
        assert_eq!(reports[0]["update"], "asset");
        assert_eq!(reports[1]["type"], "rejected");
        assert_eq!(reports[2]["update"], "theme");
    }

    #[test]
    fn asset_request_event_has_the_python_host_envelope() {
        let event = AmeEvent::AssetRequested {
            asset_id: "gallery.hero".to_owned(),
            revision: 4,
        };
        assert_eq!(
            serde_json::to_value(event).unwrap(),
            serde_json::json!({
                "type": "asset_requested",
                "data": {"asset_id": "gallery.hero", "revision": 4}
            })
        );
    }

    #[test]
    fn shared_action_fixtures_preserve_typed_values() {
        let fixtures: serde_json::Value =
            serde_json::from_str(include_str!("../tests/fixtures/actions-v2.json")).unwrap();
        for case in fixtures["cases"].as_array().unwrap() {
            let result = serde_json::from_value::<AmeEvent>(case["input"].clone());
            assert_eq!(result.is_ok(), case["valid"], "fixture: {}", case["name"]);
            if let Ok(AmeEvent::ActionInvoked { value, .. }) = result {
                match case["name"].as_str().unwrap() {
                    "button_without_value" => assert!(value.is_none()),
                    "checkbox_boolean" => assert_eq!(value, Some(ActionValue::Checked(true))),
                    "text_string" => {
                        assert_eq!(value, Some(ActionValue::Text("日本語".to_owned())))
                    }
                    _ => {}
                }
            }
        }
    }
}

#[path = "json_host/part01.rs"]
mod part01;
use part01::*;
#[path = "json_host/part02.rs"]
mod part02;
use part02::*;
