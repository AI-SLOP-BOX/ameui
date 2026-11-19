// Runs a versioned JSON ViewTree, or a compiled `.ame` program, over stdio.
//
// In tree mode, the first stdin line is a ViewTree. In `.ame` mode, pass
// `--ame FILE.ame`; subsequent set_binding, set_theme, and asset_response
// records update the running program. Both modes use the same renderer and
// versioned action/event protocol.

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

impl App for AmeProgramHost {
    fn theme(&self) -> Theme {
        self.theme.get()
    }

    fn window_config(&self) -> WindowConfig {
        self.window.clone()
    }

    fn asset_store(&self) -> AssetStore {
        self.assets.get()
    }

    fn shared_view_tree(&mut self) -> Option<ViewTree> {
        Some(self.tree.get())
    }

    fn on_event(&mut self, event: &AmeEvent) {
        if let AmeEvent::ActionInvoked { .. } = event {
            let (tree, host_action) = {
                let Ok(mut program) = self.program.lock() else {
                    return;
                };
                ame_ui::app::App::on_event(&mut *program, event);
                let tree = program.view_tree().ok();
                let action = program.take_pending_event();
                (tree, action)
            };
            if let Some(tree) = tree {
                let mut assets = self.assets.get();
                assets.retain(&tree.asset_keys());
                self.assets.set(assets);
                self.tree.set(tree);
            }
            if let Some(action) = host_action {
                let mut record = serde_json::to_value(event).unwrap_or_default();
                if let (Some(target), Some(data)) = (
                    action.target,
                    record
                        .get_mut("data")
                        .and_then(serde_json::Value::as_object_mut),
                ) {
                    data.insert(
                        "target_path".to_owned(),
                        serde_json::to_value(target).unwrap_or(serde_json::Value::Null),
                    );
                }
                let mut output = io::stdout().lock();
                let _ = serde_json::to_writer(&mut output, &record);
                let _ = writeln!(output);
                let _ = output.flush();
            }
        } else if matches!(
            event,
            AmeEvent::CloseRequested | AmeEvent::AssetRequested { .. }
        ) {
            let mut output = io::stdout().lock();
            if serde_json::to_writer(&mut output, event).is_ok() {
                let _ = writeln!(output);
                let _ = output.flush();
            }
        }
    }
}

impl App for JsonHost {
    fn theme(&self) -> Theme {
        self.theme.get()
    }

    fn window_config(&self) -> WindowConfig {
        WindowConfig {
            title: "Ame UI JSON Host".to_owned(),
            width: 840.0,
            height: 620.0,
            min_width: 480.0,
            min_height: 360.0,
            ..WindowConfig::default()
        }
    }

    fn asset_store(&self) -> AssetStore {
        self.assets.get()
    }

    fn shared_view_tree(&mut self) -> Option<ViewTree> {
        Some(self.tree.get())
    }

    fn on_event(&mut self, event: &AmeEvent) {
        if matches!(
            event,
            AmeEvent::ActionInvoked { .. }
                | AmeEvent::CloseRequested
                | AmeEvent::AssetRequested { .. }
        ) {
            let mut output = io::stdout().lock();
            if serde_json::to_writer(&mut output, event).is_ok() {
                let _ = writeln!(output);
                let _ = output.flush();
            }
        }
    }
}

fn read_tree(line: &str) -> Result<ViewTree, Box<dyn std::error::Error>> {
    let tree: ViewTree = serde_json::from_str(line)?;
    tree.validate()
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    Ok(tree)
}

enum HostUpdate {
    Tree(ViewTree),
    Theme(Theme),
    Asset {
        key: AssetKey,
        data: Result<AssetData, String>,
    },
}

fn read_update(line: &str) -> Result<HostUpdate, Box<dyn std::error::Error>> {
    let value: serde_json::Value = serde_json::from_str(line)?;
    if value.get("type").and_then(serde_json::Value::as_str) == Some("set_theme") {
        let name = value
            .get("theme")
            .and_then(serde_json::Value::as_str)
            .ok_or("set_theme requires a string theme")?;
        let theme = match name {
            "light" => Theme::light(),
            "dark" => Theme::dark(),
            _ => return Err(format!("unsupported theme: {name}").into()),
        };
        return Ok(HostUpdate::Theme(theme));
    }
    if value.get("type").and_then(serde_json::Value::as_str) == Some("asset_response") {
        let object = value
            .as_object()
            .ok_or("asset_response must be an object")?;
        let is_error = object.contains_key("error");
        let allowed = if is_error {
            ["type", "asset_id", "revision", "error"].as_slice()
        } else {
            ["type", "asset_id", "revision", "mime", "data"].as_slice()
        };
        if object.keys().any(|key| !allowed.contains(&key.as_str()))
            || allowed.iter().any(|key| !object.contains_key(*key))
        {
            return Err("asset_response fields do not match the v3 contract".into());
        }
        let asset_id = value
            .get("asset_id")
            .and_then(serde_json::Value::as_str)
            .ok_or("asset_response requires asset_id")?;
        let revision = value
            .get("revision")
            .and_then(serde_json::Value::as_u64)
            .ok_or("asset_response requires an unsigned revision")?;
        let key = AssetKey::new(asset_id, revision)?;
        let data = if is_error {
            let error = value["error"]
                .as_str()
                .filter(|error| !error.is_empty())
                .ok_or("asset_response error must be a non-empty string")?;
            Err(error.chars().take(1024).collect())
        } else {
            let mime = AssetMime::parse(
                value
                    .get("mime")
                    .and_then(serde_json::Value::as_str)
                    .ok_or("asset_response requires mime")?,
            )?;
            let encoded = value
                .get("data")
                .and_then(serde_json::Value::as_str)
                .ok_or("asset_response requires base64 data")?;
            if encoded.len() > 5_592_408 {
                return Err("asset_response data exceeds the 4 MiB decoded limit".into());
            }
            use base64::Engine as _;
            let bytes = base64::engine::general_purpose::STANDARD.decode(encoded)?;
            Ok(AssetData::new(mime, bytes)?)
        };
        return Ok(HostUpdate::Asset { key, data });
    }
    Ok(HostUpdate::Tree(read_tree(line)?))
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

fn read_program_update(line: &str) -> Result<ProgramUpdate, Box<dyn std::error::Error>> {
    let value: serde_json::Value = serde_json::from_str(line)?;
    if value.get("type").and_then(serde_json::Value::as_str) == Some("set_binding") {
        let object = value.as_object().ok_or("set_binding must be an object")?;
        if object.len() != 3
            || object
                .keys()
                .any(|key| !["type", "name", "value"].contains(&key.as_str()))
        {
            return Err("set_binding requires exactly type, name, and value fields".into());
        }
        let name = value
            .get("name")
            .and_then(serde_json::Value::as_str)
            .filter(|name| !name.is_empty())
            .ok_or("set_binding requires a non-empty name")?;
        if !ame_identifier(name) {
            return Err("set_binding name must be an Ame identifier".into());
        }
        let json_value = value.get("value").ok_or("set_binding requires value")?;
        return Ok(ProgramUpdate::Binding {
            name: name.to_owned(),
            value: decode_binding_value(json_value)?,
            json_value: json_value.clone(),
        });
    }
    match read_update(line)? {
        HostUpdate::Theme(theme) => Ok(ProgramUpdate::Theme(theme)),
        HostUpdate::Asset { key, data } => Ok(ProgramUpdate::Asset { key, data }),
        HostUpdate::Tree(_) => {
            Err("program mode accepts set_binding, set_theme, and asset_response updates".into())
        }
    }
}

fn decode_binding_value(value: &serde_json::Value) -> Result<Value, Box<dyn std::error::Error>> {
    Ok(match value {
        serde_json::Value::Bool(value) => Value::Bool(*value),
        serde_json::Value::Number(value) => {
            if let Some(integer) = value.as_i64() {
                if integer.unsigned_abs() > 9_007_199_254_740_991 {
                    return Err("binding integer exceeds the cross-language safe range".into());
                }
                Value::Int(integer)
            } else {
                let float = value.as_f64().ok_or("binding number is out of range")?;
                if !float.is_finite() {
                    return Err("binding Float values must be finite".into());
                }
                Value::Float(float)
            }
        }
        serde_json::Value::String(value) => Value::String(value.clone()),
        serde_json::Value::Array(values) => Value::List(
            values
                .iter()
                .map(decode_binding_value)
                .collect::<Result<_, _>>()?,
        ),
        serde_json::Value::Object(fields) => Value::Record(
            fields
                .iter()
                .map(|(name, value)| Ok((name.clone(), decode_binding_value(value)?)))
                .collect::<Result<_, Box<dyn std::error::Error>>>()?,
        ),
        serde_json::Value::Null => Value::Optional(None),
    })
}

fn ame_identifier(name: &str) -> bool {
    let mut characters = name.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    (first == '_' || first.is_ascii_alphabetic())
        && characters.all(|character| character == '_' || character.is_ascii_alphanumeric())
}

fn validate_stream<R: BufRead, W: Write>(
    reader: R,
    mut writer: W,
) -> Result<usize, Box<dyn std::error::Error>> {
    let mut accepted = 0usize;
    for (line_number, line) in reader.lines().enumerate() {
        let line = line?;
        let report = match read_tree(&line) {
            Ok(tree) => {
                accepted += 1;
                serde_json::json!({
                    "type": "accepted",
                    "line": line_number + 1,
                    "version": tree.version,
                    "nodes": tree.node_paths().count(),
                })
            }
            Err(error) => serde_json::json!({
                "type": "rejected",
                "line": line_number + 1,
                "error": error.to_string(),
            }),
        };
        serde_json::to_writer(&mut writer, &report)?;
        writeln!(writer)?;
    }
    Ok(accepted)
}

fn validate_update_stream<R: BufRead, W: Write>(
    reader: R,
    mut writer: W,
) -> Result<usize, Box<dyn std::error::Error>> {
    let mut accepted = 0usize;
    for (line_number, line) in reader.lines().enumerate() {
        let line = line?;
        let report = match read_update(&line) {
            Ok(update) => {
                accepted += 1;
                let (kind, details) = match update {
                    HostUpdate::Tree(tree) => (
                        "tree",
                        serde_json::json!({"version": tree.version, "nodes": tree.node_paths().count()}),
                    ),
                    HostUpdate::Theme(_) => ("theme", serde_json::json!({})),
                    HostUpdate::Asset { key, data } => (
                        "asset",
                        serde_json::json!({"asset_id": key.id, "revision": key.revision, "ok": data.is_ok()}),
                    ),
                };
                serde_json::json!({"type":"accepted", "line":line_number + 1, "update":kind, "details":details})
            }
            Err(error) => {
                serde_json::json!({"type":"rejected", "line":line_number + 1, "error":error.to_string()})
            }
        };
        serde_json::to_writer(&mut writer, &report)?;
        writeln!(writer)?;
    }
    Ok(accepted)
}

fn emit<W: Write>(writer: &mut W, value: &impl serde::Serialize) -> io::Result<()> {
    serde_json::to_writer(&mut *writer, value)?;
    writeln!(writer)?;
    writer.flush()
}

#[allow(clippy::too_many_arguments)]
fn headless_frame<W: Write>(
    tree: &ViewTree,
    theme: &Theme,
    assets: &AssetStore,
    renderer: &mut WidgetRenderer,
    states: &mut ame_ui::state::ViewStateStore,
    context: &StateContext,
    output: &mut W,
    wait_for_assets: bool,
) -> Result<(), Box<dyn std::error::Error>> {
    let viewport = Viewport {
        width: 800,
        height: 600,
    };
    let mut scene = Scene::new();
    renderer.draw_with_assets(
        &mut scene, tree, viewport, states, theme, 1.0, false, assets, context,
    )?;
    for key in renderer.take_asset_requests() {
        emit(
            output,
            &AmeEvent::AssetRequested {
                asset_id: key.id,
                revision: key.revision,
            },
        )?;
    }

    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(3);
    let mut timed_out = false;
    if wait_for_assets {
        loop {
            let pending = tree.asset_keys().iter().any(|key| {
                matches!(assets.get(key), Some(Ok(_)))
                    && renderer.asset_render_status(key) == AssetRenderStatus::Loading
            });
            if !pending {
                break;
            }
            if std::time::Instant::now() >= deadline {
                timed_out = true;
                break;
            }
            scene = Scene::new();
            renderer.draw_with_assets(
                &mut scene, tree, viewport, states, theme, 1.0, true, assets, context,
            )?;
            for key in renderer.take_asset_requests() {
                emit(
                    output,
                    &AmeEvent::AssetRequested {
                        asset_id: key.id,
                        revision: key.revision,
                    },
                )?;
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
    }

    let assets_report: Vec<_> = tree
        .asset_keys()
        .into_iter()
        .map(|key| {
            let status = match assets.get(&key) {
                Some(Err(_)) => "failed",
                _ => match renderer.asset_render_status(&key) {
                    AssetRenderStatus::Requested => "requested",
                    AssetRenderStatus::Loading => "loading",
                    AssetRenderStatus::Ready => "ready",
                    AssetRenderStatus::Failed => "failed",
                },
            };
            serde_json::json!({"asset_id": key.id, "revision": key.revision, "status": status})
        })
        .collect();
    emit(
        output,
        &serde_json::json!({
            "type": "headless_frame",
            "tree_version": tree.version,
            "theme": if *theme == Theme::dark() { "dark" } else { "light" },
            "assets": assets_report,
            "timed_out": timed_out,
            "scene_recorded": true
        }),
    )?;
    Ok(())
}

fn run_headless<R: BufRead, W: Write>(
    mut input: R,
    mut output: W,
    mut tree: ViewTree,
) -> Result<(), Box<dyn std::error::Error>> {
    emit(
        &mut output,
        &serde_json::json!({
            "type": "ready",
            "protocol_version": ame_ui::event::HOST_PROTOCOL_VERSION,
            "tree_version": ViewTree::CURRENT_VERSION,
            "mode": "headless"
        }),
    )?;
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut theme = Theme::light();
    let mut assets = AssetStore::default();
    headless_frame(
        &tree,
        &theme,
        &assets,
        &mut renderer,
        &mut states,
        &context,
        &mut output,
        false,
    )?;

    for line in (&mut input).lines() {
        let line = line?;
        match read_update(&line) {
            Ok(HostUpdate::Tree(next_tree)) => {
                assets.retain(&next_tree.asset_keys());
                tree = next_tree;
            }
            Ok(HostUpdate::Theme(next_theme)) => theme = next_theme,
            Ok(HostUpdate::Asset { key, data }) => {
                if tree.asset_keys().contains(&key) {
                    renderer.invalidate_asset(&key);
                    assets.insert(key, data);
                } else {
                    continue;
                }
            }
            Err(error) => {
                eprintln!("ignored invalid host update: {error}");
                continue;
            }
        }
        headless_frame(
            &tree,
            &theme,
            &assets,
            &mut renderer,
            &mut states,
            &context,
            &mut output,
            true,
        )?;
    }
    Ok(())
}

fn run_ame_headless<R: BufRead, W: Write>(
    mut input: R,
    mut output: W,
    mut program: AmeRuntime,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut tree = program.view_tree()?;
    let mut theme = ame_ui::app::App::theme(&program);
    let context = StateContext::default();
    let mut states = context.view_state_store();
    let mut renderer = WidgetRenderer::new();
    let mut assets = AssetStore::default();
    emit_ready(&mut output, "ame_headless")?;
    headless_frame(
        &tree,
        &theme,
        &assets,
        &mut renderer,
        &mut states,
        &context,
        &mut output,
        false,
    )?;

    for line in (&mut input).lines() {
        let update = match read_program_update(&line?) {
            Ok(update) => update,
            Err(error) => {
                eprintln!("ignored invalid Ame host update: {error}");
                emit(
                    &mut output,
                    &serde_json::json!({"type":"error","message":error.to_string()}),
                )?;
                continue;
            }
        };
        match update {
            ProgramUpdate::Binding {
                name,
                value,
                json_value,
            } => {
                if let Err(error) = program.set_binding(&name, value) {
                    eprintln!("ignored invalid Ame binding update: {error}");
                    emit(
                        &mut output,
                        &serde_json::json!({"type":"error","binding":name,"message":error.to_string()}),
                    )?;
                    continue;
                }
                tree = program.view_tree()?;
                assets.retain(&tree.asset_keys());
                emit(
                    &mut output,
                    &serde_json::json!({
                        "type": "binding_updated", "name": name, "value": json_value
                    }),
                )?;
            }
            ProgramUpdate::Theme(next_theme) => theme = next_theme,
            ProgramUpdate::Asset { key, data } => {
                if tree.asset_keys().contains(&key) {
                    renderer.invalidate_asset(&key);
                    assets.insert(key, data);
                } else {
                    continue;
                }
            }
        }
        headless_frame(
            &tree,
            &theme,
            &assets,
            &mut renderer,
            &mut states,
            &context,
            &mut output,
            true,
        )?;
    }
    Ok(())
}

fn emit_ready<W: Write>(output: &mut W, mode: &str) -> Result<(), Box<dyn std::error::Error>> {
    Ok(emit(
        output,
        &serde_json::json!({
            "type": "ready",
            "protocol_version": ame_ui::event::HOST_PROTOCOL_VERSION,
            "tree_version": ViewTree::CURRENT_VERSION,
            "mode": mode
        }),
    )?)
}

fn run_ame_native(program: AmeRuntime) -> Result<(), Box<dyn std::error::Error>> {
    let window = program.window.clone();
    let initial_tree = program.view_tree()?;
    let initial_theme = ame_ui::app::App::theme(&program);
    let program = Arc::new(Mutex::new(program));
    emit_ready(&mut io::stdout().lock(), "ame")?;
    ame_ui::app::run_with(move |context| {
        let tree = context.state(initial_tree.clone());
        let theme = context.state(initial_theme);
        let assets = context.state(AssetStore::default());
        let input_program = Arc::clone(&program);
        let input_tree = tree.clone();
        let input_theme = theme.clone();
        let input_assets = assets.clone();
        thread::spawn(move || {
            let stdin = io::stdin();
            for line in stdin.lock().lines() {
                let line = match line {
                    Ok(line) => line,
                    Err(error) => {
                        eprintln!("Ame host input closed with error: {error}");
                        break;
                    }
                };
                let update = match read_program_update(&line) {
                    Ok(update) => update,
                    Err(error) => {
                        eprintln!("ignored invalid Ame host update: {error}");
                        let mut stdout = io::stdout().lock();
                        let _ = serde_json::to_writer(
                            &mut stdout,
                            &serde_json::json!({
                                "type":"error", "message":error.to_string()
                            }),
                        );
                        let _ = writeln!(stdout);
                        let _ = stdout.flush();
                        continue;
                    }
                };
                match update {
                    ProgramUpdate::Binding {
                        name,
                        value,
                        json_value,
                    } => {
                        let result = input_program
                            .lock()
                            .map_err(|_| "Ame program lock poisoned".to_owned())
                            .and_then(|mut program| {
                                program
                                    .set_binding(&name, value)
                                    .map_err(|error| error.to_string())?;
                                let tree =
                                    program.view_tree().map_err(|error| error.to_string())?;
                                Ok(tree)
                            });
                        match result {
                            Ok(tree) => {
                                let mut store = input_assets.get();
                                store.retain(&tree.asset_keys());
                                input_assets.set(store);
                                input_tree.set(tree);
                                let mut stdout = io::stdout().lock();
                                let _ = serde_json::to_writer(
                                    &mut stdout,
                                    &serde_json::json!({
                                        "type": "binding_updated", "name": name, "value": json_value
                                    }),
                                );
                                let _ = writeln!(stdout);
                                let _ = stdout.flush();
                            }
                            Err(error) => {
                                eprintln!("rejected Ame binding update: {error}");
                                let mut stdout = io::stdout().lock();
                                let _ = serde_json::to_writer(
                                    &mut stdout,
                                    &serde_json::json!({
                                        "type":"error", "binding":name, "message":error
                                    }),
                                );
                                let _ = writeln!(stdout);
                                let _ = stdout.flush();
                            }
                        }
                    }
                    ProgramUpdate::Theme(theme) => input_theme.set(theme),
                    ProgramUpdate::Asset { key, data } => {
                        if input_tree.get().asset_keys().contains(&key) {
                            let mut store = input_assets.get();
                            store.insert(key, data);
                            input_assets.set(store);
                        }
                    }
                }
            }
        });
        AmeProgramHost {
            program,
            tree,
            theme,
            assets,
            window,
        }
    })?;
    Ok(())
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let arguments: Vec<String> = std::env::args().skip(1).collect();
    if let Some(index) = arguments.iter().position(|argument| argument == "--ame") {
        let source_path = arguments
            .get(index + 1)
            .ok_or("--ame requires a .ame source path")?;
        let source_path = PathBuf::from(source_path);
        let source = std::fs::read_to_string(&source_path)?;
        let program = compile(source_path.display().to_string(), &source)?;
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
            serde_json::from_str(include_str!("../tests/fixtures/view-tree-v78.json")).unwrap();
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
            serde_json::from_str(include_str!("../schemas/ame-host-protocol-v4.schema.json"))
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
            serde_json::from_str(include_str!("../schemas/ame-host-protocol-v6.schema.json"))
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
