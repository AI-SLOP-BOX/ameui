use super::*;

pub(crate) fn run_ame_native(program: AmeRuntime) -> Result<(), Box<dyn std::error::Error>> {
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
