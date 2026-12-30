use super::*;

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

    fn set_layout_viewport(&mut self, viewport: Viewport) {
        if let Ok(mut program) = self.program.lock() {
            ame_ui::app::App::set_layout_viewport(&mut *program, viewport);
        }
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
            AmeEvent::CloseRequested
                | AmeEvent::AssetRequested { .. }
                | AmeEvent::FileDropped { .. }
                | AmeEvent::Scroll { .. }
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

pub(crate) fn read_tree(line: &str) -> Result<ViewTree, Box<dyn std::error::Error>> {
    let tree: ViewTree = serde_json::from_str(line)?;
    tree.validate()
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    Ok(tree)
}

pub(crate) fn read_update(line: &str) -> Result<HostUpdate, Box<dyn std::error::Error>> {
    let value: serde_json::Value = serde_json::from_str(line)?;
    if value.get("type").and_then(serde_json::Value::as_str) == Some("set_theme") {
        let object = value.as_object().ok_or("set_theme must be an object")?;
        if object
            .keys()
            .any(|key| !["type", "theme", "accent"].contains(&key.as_str()))
        {
            return Err("set_theme accepts only type, theme, and accent".into());
        }
        let name = value
            .get("theme")
            .and_then(serde_json::Value::as_str)
            .ok_or("set_theme requires a string theme")?;
        let mut theme = match name {
            "light" => Theme::light(),
            "dark" => Theme::dark(),
            "cinema" => {
                let mut t = Theme::dark();
                t.background = vello::peniko::Color::TRANSPARENT;
                t.accent = vello::peniko::Color::from_rgb8(244, 244, 245);
                t.accent_hover = vello::peniko::Color::from_rgb8(255, 255, 255);
                t.accent_pressed = vello::peniko::Color::from_rgb8(212, 212, 216);
                t.accent_text = vello::peniko::Color::from_rgb8(17, 17, 20);
                t.selection = vello::peniko::Color::from_rgba8(255, 255, 255, 42);
                t
            }
            _ => return Err(format!("unsupported theme: {name}").into()),
        };
        // Protocol v10: a host with its own brand palette can pin the accent
        // without shipping a whole theme. `with_accent` derives the hover /
        // pressed / selection / text ramp so the runtime stays consistent.
        if let Some(raw) = object.get("accent") {
            let hex = raw
                .as_str()
                .ok_or("set_theme accent must be a #RRGGBB string")?;
            if !hex.starts_with('#') {
                return Err(format!("set_theme accent must be #RRGGBB, got {hex}").into());
            }
            let rgb = ame_ui::view::hex_to_rgb(hex)
                .ok_or_else(|| format!("set_theme accent must be #RRGGBB, got {hex}"))?;
            theme = theme.with_accent(vello::peniko::Color::from_rgb8(rgb[0], rgb[1], rgb[2]));
        }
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

pub(crate) fn read_program_update(line: &str) -> Result<ProgramUpdate, Box<dyn std::error::Error>> {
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
        if !ame_identifier(name) || name.len() > 128 {
            return Err("set_binding name must be an Ame identifier up to 128 characters".into());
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

pub(crate) fn decode_binding_value(
    value: &serde_json::Value,
) -> Result<Value, Box<dyn std::error::Error>> {
    Ok(match value {
        serde_json::Value::Bool(value) => Value::Bool(*value),
        serde_json::Value::Number(value) => {
            if let Some(integer) = value.as_i64() {
                if integer.unsigned_abs() > 9_007_199_254_740_991 {
                    return Err("binding integer exceeds the cross-language safe range".into());
                }
                Value::Int(integer)
            } else if value.is_u64() {
                return Err("binding integer exceeds the cross-language safe range".into());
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

pub(crate) fn ame_identifier(name: &str) -> bool {
    let mut characters = name.chars();
    let Some(first) = characters.next() else {
        return false;
    };
    (first == '_' || first.is_ascii_alphabetic())
        && characters.all(|character| character == '_' || character.is_ascii_alphanumeric())
}

pub(crate) fn validate_stream<R: BufRead, W: Write>(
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

pub(crate) fn validate_update_stream<R: BufRead, W: Write>(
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

pub(crate) fn emit<W: Write>(writer: &mut W, value: &impl serde::Serialize) -> io::Result<()> {
    serde_json::to_writer(&mut *writer, value)?;
    writeln!(writer)?;
    writer.flush()
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn headless_frame<W: Write>(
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

pub(crate) fn run_headless<R: BufRead, W: Write>(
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

pub(crate) fn run_ame_headless<R: BufRead, W: Write>(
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

pub(crate) fn emit_ready<W: Write>(
    output: &mut W,
    mode: &str,
) -> Result<(), Box<dyn std::error::Error>> {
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
