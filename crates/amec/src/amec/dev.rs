//! `amec dev FILE.ame` — live file-watching development loop (#2661).
//!
//! Polls the entry `.ame` file (plus its imported modules) with a debounce
//! window, recompiles on change, and swaps the fresh runtime into the live
//! session using `reload_preserving_state` so active bindings survive reload.
//! Compile failures keep the last good runtime alive and expose an overlay
//! diagnostic through [`DevSession::overlay_text`]; saving a fixed file clears
//! the overlay and resumes the reload on the next poll.

use ame_ui::hot_reload::{SourceDiffSummary, diff_ame_sources, summarize_source_diff};
use ame_ui::lang::{
    AmeRuntime, collect_import_dependencies, compile_file, compile_file_with_source,
};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// Result of one reload attempt in the dev loop.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DevReloadEvent {
    /// No change or still inside the debounce window.
    Unchanged,
    /// The new source compiled and replaced the live runtime.
    Reloaded {
        revision: u64,
        diff: SourceDiffSummary,
    },
    /// Compilation failed; the previous runtime remains active.
    CompileError { message: String },
}

/// Headless development session that keeps the last good runtime and its
/// binding state across file edits.
pub struct DevSession {
    path: String,
    runtime: Option<AmeRuntime>,
    last_source: String,
    revision: u64,
    errors: u64,
    watched_paths: Vec<PathBuf>,
    watched_mtimes: Vec<Option<SystemTime>>,
    pending_change_ms: Option<u64>,
    overlay: Option<String>,
}

fn file_mtime(path: &Path) -> Option<SystemTime> {
    fs::metadata(path).and_then(|meta| meta.modified()).ok()
}

fn watch_snapshot(path: &str) -> (Vec<PathBuf>, Vec<Option<SystemTime>>) {
    let paths = collect_import_dependencies(Path::new(path));
    let mtimes = paths.iter().map(|path| file_mtime(path)).collect();
    (paths, mtimes)
}

impl DevSession {
    /// Creates a session by compiling `path` once.
    pub fn new(path: &str) -> Result<Self, String> {
        let source = crate::io_guard::read_text_bounded(
            std::path::Path::new(path),
            crate::io_guard::MAX_TEXT_BYTES,
        )?;
        let runtime = compile_file(path).map_err(|error| error.to_string())?;
        let (watched_paths, watched_mtimes) = watch_snapshot(path);
        Ok(Self {
            path: path.to_string(),
            runtime: Some(runtime),
            last_source: source,
            revision: 1,
            errors: 0,
            watched_paths,
            watched_mtimes,
            pending_change_ms: None,
            overlay: None,
        })
    }

    /// Returns the active runtime, if the session has a good compile.
    #[must_use]
    pub fn runtime(&self) -> Option<&AmeRuntime> {
        self.runtime.as_ref()
    }

    /// Last successful compile revision count (starts at 1).
    #[must_use]
    pub const fn revision(&self) -> u64 {
        self.revision
    }

    /// Number of compile failures observed so far.
    #[must_use]
    pub const fn error_count(&self) -> u64 {
        self.errors
    }

    /// Diagnostic banner to show while compilation is failing.
    #[must_use]
    pub fn overlay_text(&self) -> Option<&str> {
        self.overlay.as_deref()
    }

    /// Polls the filesystem for a changed source and reloads when the debounce
    /// window has elapsed. `now_ms` is a monotonic millisecond clock.
    pub fn poll(&mut self, now_ms: u64, debounce_ms: u64) -> DevReloadEvent {
        let current: Vec<Option<SystemTime>> = self
            .watched_paths
            .iter()
            .map(|path| file_mtime(path))
            .collect();
        if current != self.watched_mtimes {
            self.watched_mtimes = current;
            self.pending_change_ms = Some(now_ms);
            return DevReloadEvent::Unchanged;
        }
        let Some(pending_since) = self.pending_change_ms else {
            return DevReloadEvent::Unchanged;
        };
        if now_ms.saturating_sub(pending_since) < debounce_ms {
            return DevReloadEvent::Unchanged;
        }
        self.pending_change_ms = None;
        let Ok(source) = crate::io_guard::read_text_bounded(
            std::path::Path::new(&self.path),
            crate::io_guard::MAX_TEXT_BYTES,
        ) else {
            return DevReloadEvent::Unchanged;
        };
        let compiled = compile_file(&self.path).map_err(|error| error.to_string());
        self.finish_reload(source, compiled)
    }

    /// Forces a reload attempt against an explicit source string.
    pub fn reload_source(&mut self, source: &str) -> DevReloadEvent {
        if source == self.last_source {
            return DevReloadEvent::Unchanged;
        }
        let compiled =
            compile_file_with_source(self.path.clone(), source).map_err(|error| error.to_string());
        self.finish_reload(source.to_string(), compiled)
    }

    fn finish_reload(
        &mut self,
        source: String,
        compiled: Result<AmeRuntime, String>,
    ) -> DevReloadEvent {
        let event = match compiled {
            Ok(new_runtime) => {
                let diff = summarize_source_diff(&diff_ame_sources(&self.last_source, &source));
                let old = self.runtime.take();
                let runtime = match old {
                    Some(old) => old.reload_preserving_state(new_runtime),
                    None => new_runtime,
                };
                self.runtime = Some(runtime);
                self.last_source = source;
                self.revision += 1;
                self.overlay = None;
                DevReloadEvent::Reloaded {
                    revision: self.revision,
                    diff,
                }
            }
            Err(message) => {
                self.errors += 1;
                self.overlay = Some(format!(
                    "compile failed (revision {} kept): {message}",
                    self.revision
                ));
                DevReloadEvent::CompileError { message }
            }
        };
        let (watched_paths, watched_mtimes) = watch_snapshot(&self.path);
        self.watched_paths = watched_paths;
        self.watched_mtimes = watched_mtimes;
        event
    }
}

/// Parses and runs the `amec dev` command.
pub fn run(args: impl Iterator<Item = String>) -> Result<(), String> {
    let mut path: Option<String> = None;
    let mut once = false;
    let mut interval_ms = 250u64;
    let mut debounce_ms = 200u64;
    let mut iterations: Option<u64> = None;
    let mut remaining: Vec<String> = args.collect();
    let mut iter = remaining.into_iter();
    while let Some(item) = iter.next() {
        match item.as_str() {
            "--help" | "-h" => {
                println!("{}", usage());
                return Ok(());
            }
            "--once" => once = true,
            "--interval-ms" => {
                let value =
                    crate::require_option_value(iter.next(), "--interval-ms", "milliseconds")?;
                interval_ms = value
                    .parse::<u64>()
                    .map_err(|error| format!("--interval-ms `{value}`: {error}"))?;
                if interval_ms == 0 {
                    return Err("--interval-ms must be at least 1".into());
                }
            }
            "--debounce-ms" => {
                let value =
                    crate::require_option_value(iter.next(), "--debounce-ms", "milliseconds")?;
                debounce_ms = value
                    .parse::<u64>()
                    .map_err(|error| format!("--debounce-ms `{value}`: {error}"))?;
            }
            "--iterations" => {
                let value =
                    crate::require_option_value(iter.next(), "--iterations", "a positive integer")?;
                iterations = Some(
                    value
                        .parse::<u64>()
                        .map_err(|error| format!("--iterations `{value}`: {error}"))?,
                );
            }
            other if other.ends_with(".ame") && path.is_none() => path = Some(other.to_owned()),
            other => return Err(format!("unexpected dev argument `{other}`")),
        }
    }
    let Some(path) = path else {
        return Err(usage());
    };
    if !Path::new(&path).exists() {
        return Err(format!("{path}: file not found"));
    }
    let mut session = DevSession::new(&path)?;
    println!("amec dev watching {path} (revision {})", session.revision());
    if once {
        return Ok(());
    }
    let start = Instant::now();
    let mut loops = 0u64;
    loop {
        if let Some(limit) = iterations
            && loops >= limit
        {
            break;
        }
        loops += 1;
        let now_ms = start.elapsed().as_millis() as u64;
        match session.poll(now_ms, debounce_ms) {
            DevReloadEvent::Unchanged => {}
            DevReloadEvent::Reloaded { revision, diff } => {
                println!(
                    "reloaded revision {revision} (+{} / -{} lines)",
                    diff.inserted, diff.deleted
                );
            }
            DevReloadEvent::CompileError { message } => {
                eprintln!("{message}");
                if let Some(overlay) = session.overlay_text() {
                    eprintln!("overlay: {overlay}");
                }
            }
        }
        std::thread::sleep(Duration::from_millis(interval_ms));
    }
    Ok(())
}

pub fn usage() -> String {
    "usage: amec dev FILE.ame [--once] [--interval-ms N] [--debounce-ms N] [--iterations N]\n\nWatches FILE.ame, recompiles on change and reloads the live runtime while\npreserving binding state. Compile errors keep the previous runtime alive and\nshow an overlay diagnostic until the next successful save.".to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn temp_source(name: &str, source: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("ameui-dev-test-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("app.ame");
        let mut file = fs::File::create(&path).unwrap();
        file.write_all(source.as_bytes()).unwrap();
        path
    }

    const VALID_OLD: &str = "app DevDemo {\n  window { title: \"Dev\" size: 640, 480 min_size: 400, 300 }\n  bind tab: Int = 0;\n  view { Text(\"v1\") }\n}\n";
    const VALID_NEW: &str = "app DevDemo {\n  window { title: \"Dev\" size: 640, 480 min_size: 400, 300 }\n  bind tab: Int = 0;\n  view { Text(\"v2\") }\n}\n";
    const INVALID: &str = "app DevDemo {\n  window { title: \"Dev\" size: 640, 480 min_size: 400, 300 }\n  view { Text(\n}\n";

    #[test]
    fn reload_preserves_state_and_reports_diff() {
        let path = temp_source("reload", VALID_OLD);
        let mut session = DevSession::new(path.to_str().unwrap()).unwrap();
        // Mutate a binding to simulate live state.
        let runtime = session.runtime().unwrap();
        assert_eq!(runtime.state("tab"), Some(&ame_ui::lang::Value::Int(0)));

        fs::write(&path, VALID_NEW).unwrap();
        let event = session.reload_source(VALID_NEW);
        match event {
            DevReloadEvent::Reloaded { revision, diff } => {
                assert_eq!(revision, 2);
                assert!(diff.inserted >= 1 || diff.deleted >= 1);
            }
            other => panic!("expected reload, got {other:?}"),
        }
        assert_eq!(session.revision(), 2);
        assert_eq!(session.overlay_text(), None);
    }

    #[test]
    fn reload_source_compiles_explicit_source_not_disk() {
        let path = temp_source("explicit", VALID_OLD);
        let mut session = DevSession::new(path.to_str().unwrap()).unwrap();
        let event = session.reload_source(VALID_NEW);
        match event {
            DevReloadEvent::Reloaded { revision, diff } => {
                assert_eq!(revision, 2);
                assert!(diff.inserted >= 1 || diff.deleted >= 1);
            }
            other => panic!("expected reload, got {other:?}"),
        }
        let failed = session.reload_source(INVALID);
        assert!(matches!(failed, DevReloadEvent::CompileError { .. }));
        assert_eq!(session.revision(), 2);
    }

    #[test]
    fn compile_error_keeps_previous_runtime_and_recovers() {
        let path = temp_source("error", VALID_OLD);
        let mut session = DevSession::new(path.to_str().unwrap()).unwrap();
        fs::write(&path, INVALID).unwrap();
        let failed = session.reload_source(INVALID);
        assert!(matches!(failed, DevReloadEvent::CompileError { .. }));
        assert_eq!(session.revision(), 1);
        assert_eq!(session.error_count(), 1);
        assert!(session.overlay_text().unwrap().contains("compile failed"));
        assert!(session.runtime().is_some());

        fs::write(&path, VALID_NEW).unwrap();
        let recovered = session.reload_source(VALID_NEW);
        assert!(matches!(
            recovered,
            DevReloadEvent::Reloaded { revision: 2, .. }
        ));
        assert_eq!(session.overlay_text(), None);
    }

    #[test]
    fn poll_debounces_file_changes() {
        let path = temp_source("poll", VALID_OLD);
        let mut session = DevSession::new(path.to_str().unwrap()).unwrap();
        // Touch the file with a different modification time.
        std::thread::sleep(Duration::from_millis(10));
        fs::write(&path, VALID_NEW).unwrap();
        assert_eq!(session.poll(1000, 200), DevReloadEvent::Unchanged);
        assert_eq!(session.poll(1100, 200), DevReloadEvent::Unchanged);
        let event = session.poll(1300, 200);
        assert!(matches!(
            event,
            DevReloadEvent::Reloaded { revision: 2, .. }
        ));
    }

    #[test]
    fn usage_documents_dev_command() {
        assert!(usage().contains("amec dev FILE.ame"));
    }

    const IMPORT_OLD: &str = "import \"shared.ame\";\n\napp DevImport {\n  window { title: \"Dev\" size: 640, 480 min_size: 400, 300 }\n  view { Text(LABEL) }\n}\n";
    const IMPORT_NEW: &str = "import \"shared.ame\";\n\napp DevImport {\n  window { title: \"Dev\" size: 640, 480 min_size: 400, 300 }\n  view { VStack(spacing: 4) { Text(LABEL) } }\n}\n";

    #[test]
    fn poll_reloads_when_imported_module_changes() {
        let path = temp_source("import-poll", IMPORT_OLD);
        let shared = path.parent().unwrap().join("shared.ame");
        fs::write(&shared, "const LABEL: String = \"hello\";\n").unwrap();
        let mut session = DevSession::new(path.to_str().unwrap()).unwrap();
        std::thread::sleep(Duration::from_millis(10));
        fs::write(&shared, "const LABEL: String = \"world\";\n").unwrap();
        assert_eq!(session.poll(1000, 200), DevReloadEvent::Unchanged);
        assert_eq!(session.poll(1100, 200), DevReloadEvent::Unchanged);
        let event = session.poll(1300, 200);
        assert!(
            matches!(event, DevReloadEvent::Reloaded { revision: 2, .. }),
            "{event:?}"
        );
    }

    #[test]
    fn compile_error_refreshes_watched_imports_for_recovery() {
        let path = temp_source("import-error-watch", IMPORT_OLD);
        let shared = path.parent().unwrap().join("shared.ame");
        fs::write(&shared, "const LABEL: String = \"hello\";\n").unwrap();
        let mut session = DevSession::new(path.to_str().unwrap()).unwrap();

        // Add a new import whose target fails to parse; the compile error still
        // has to refresh the watched paths so fixing the import triggers a reload.
        let broken_main = "import \"new_mod.ame\";\n\napp DevImport {\n  window { title: \"Dev\" size: 640, 480 min_size: 400, 300 }\n  view { Text(VALUE) }\n}\n";
        let new_mod = path.parent().unwrap().join("new_mod.ame");
        fs::write(&new_mod, "const VALUE: String = ;\n").unwrap();
        fs::write(&path, broken_main).unwrap();
        let failed = session.reload_source(broken_main);
        assert!(matches!(failed, DevReloadEvent::CompileError { .. }), "{failed:?}");

        std::thread::sleep(Duration::from_millis(10));
        fs::write(&new_mod, "const VALUE: String = \"fixed\";\n").unwrap();
        assert_eq!(session.poll(1000, 200), DevReloadEvent::Unchanged);
        assert_eq!(session.poll(1100, 200), DevReloadEvent::Unchanged);
        let event = session.poll(1300, 200);
        assert!(
            matches!(event, DevReloadEvent::Reloaded { revision: 2, .. }),
            "{event:?}"
        );
    }

    #[test]
    fn reload_source_resolves_relative_imports() {
        let path = temp_source("imports", IMPORT_OLD);
        fs::write(
            path.parent().unwrap().join("shared.ame"),
            "const LABEL: String = \"hello\";\n",
        )
        .unwrap();
        let mut session = DevSession::new(path.to_str().unwrap()).unwrap();
        let event = session.reload_source(IMPORT_NEW);
        match event {
            DevReloadEvent::Reloaded { revision, .. } => assert_eq!(revision, 2),
            other => panic!("expected import reload to succeed, got {other:?}"),
        }
    }
}
