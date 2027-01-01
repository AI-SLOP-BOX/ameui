use super::*;

pub const AMEP_MAGIC: &[u8; 4] = b"AMEP";
pub const AMEP_VERSION: u32 = 1;

/// Dynamic packed `.amec` bundle containing the entry `.ame` and all imported `.ame` modules.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PackedAmecBundle {
    pub entry_rel: String,
    pub files: Vec<(String, Vec<u8>)>,
}

fn collect_ame_imports(
    root_dir: &std::path::Path,
    file_path: &std::path::Path,
    visited: &mut std::collections::BTreeSet<std::path::PathBuf>,
    out: &mut Vec<(String, Vec<u8>)>,
) -> Result<(), String> {
    const MAX_PACK_IMPORT_DEPTH: usize = 32;
    const MAX_PACK_FILES: usize = 256;
    collect_ame_imports_at(
        root_dir,
        file_path,
        visited,
        out,
        0,
        MAX_PACK_IMPORT_DEPTH,
        MAX_PACK_FILES,
    )
}

fn collect_ame_imports_at(
    root_dir: &std::path::Path,
    file_path: &std::path::Path,
    visited: &mut std::collections::BTreeSet<std::path::PathBuf>,
    out: &mut Vec<(String, Vec<u8>)>,
    depth: usize,
    max_depth: usize,
    max_files: usize,
) -> Result<(), String> {
    if depth > max_depth {
        return Err(format!(
            "{}: import nesting exceeds {max_depth} files",
            file_path.display()
        ));
    }
    let canonical =
        std::fs::canonicalize(file_path).map_err(|e| format!("{}: {e}", file_path.display()))?;
    if !visited.insert(canonical.clone()) {
        return Ok(());
    }
    if visited.len() > max_files {
        return Err(format!(
            "import graph exceeds the {max_files}-file limit"
        ));
    }
    const MAX_PACK_FILE_BYTES: u64 = 16 * 1024 * 1024;
    if std::fs::metadata(&canonical)
        .map_err(|e| format!("{}: {e}", canonical.display()))?
        .len()
        > MAX_PACK_FILE_BYTES
    {
        return Err(format!(
            "{}: file exceeds 16 MiB limit",
            canonical.display()
        ));
    }
    let bytes = std::fs::read(&canonical).map_err(|e| format!("{}: {e}", canonical.display()))?;
    let rel = canonical
        .strip_prefix(root_dir)
        .map_err(|_| {
            format!(
                "import {} escapes bundle root {}",
                canonical.display(),
                root_dir.display()
            )
        })?
        .to_string_lossy()
        .replace('\\', "/");
    let text = String::from_utf8_lossy(&bytes);
    let parent = canonical.parent().unwrap_or(root_dir);
    for line in text.lines() {
        let Some(import_rel) = crate::lang::compile::parse_import_line(line.trim()) else {
            continue;
        };
        let target = parent.join(import_rel);
        if !target.is_file() {
            return Err(format!(
                "{}: imported module {import_rel} does not exist",
                canonical.display()
            ));
        }
        collect_ame_imports_at(
            root_dir,
            &target,
            visited,
            out,
            depth + 1,
            max_depth,
            max_files,
        )?;
    }
    out.push((rel, bytes));
    Ok(())
}

/// Pack an `.ame` app and its imported `.ame` modules into a dynamic `AMEP` `.amec` blob.
pub fn emit_packed_amec(entry_path: &std::path::Path) -> Result<Vec<u8>, String> {
    let canonical_entry =
        std::fs::canonicalize(entry_path).map_err(|e| format!("{}: {e}", entry_path.display()))?;
    let root_dir = canonical_entry
        .parent()
        .unwrap_or_else(|| std::path::Path::new("."))
        .to_path_buf();
    let mut visited = std::collections::BTreeSet::new();
    let mut files = Vec::new();
    collect_ame_imports(&root_dir, &canonical_entry, &mut visited, &mut files)?;
    let entry_rel = canonical_entry
        .strip_prefix(&root_dir)
        .unwrap_or(
            canonical_entry
                .file_name()
                .map(std::path::Path::new)
                .unwrap_or(&canonical_entry),
        )
        .to_string_lossy()
        .replace('\\', "/");

    let mut out = Vec::new();
    out.extend_from_slice(AMEP_MAGIC);
    out.extend_from_slice(&AMEP_VERSION.to_le_bytes());
    let entry_bytes = entry_rel.as_bytes();
    let entry_len =
        u32::try_from(entry_bytes.len()).map_err(|_| "AMEP entry path exceeds 4 GiB".to_owned())?;
    out.extend_from_slice(&entry_len.to_le_bytes());
    out.extend_from_slice(entry_bytes);
    let file_count =
        u32::try_from(files.len()).map_err(|_| "AMEP bundle has too many files".to_owned())?;
    out.extend_from_slice(&file_count.to_le_bytes());
    for (rel, data) in files {
        let rb = rel.as_bytes();
        let rb_len =
            u32::try_from(rb.len()).map_err(|_| "AMEP file path exceeds 4 GiB".to_owned())?;
        out.extend_from_slice(&rb_len.to_le_bytes());
        out.extend_from_slice(rb);
        let data_len =
            u32::try_from(data.len()).map_err(|_| "AMEP file data exceeds 4 GiB".to_owned())?;
        out.extend_from_slice(&data_len.to_le_bytes());
        out.extend_from_slice(&data);
    }
    Ok(out)
}

fn validate_packed_rel_path(rel: &str) -> Result<(), String> {
    if rel.is_empty() || rel.contains('\0') || rel.contains('\\') {
        return Err(format!("unsafe AMEP relative path: {rel:?}"));
    }
    let mut has_component = false;
    for comp in std::path::Path::new(rel).components() {
        if !matches!(comp, std::path::Component::Normal(_)) {
            return Err(format!("unsafe AMEP relative path: {rel:?}"));
        }
        has_component = true;
    }
    if !has_component {
        return Err(format!("unsafe AMEP relative path: {rel:?}"));
    }
    Ok(())
}

/// Decode a dynamic `AMEP` `.amec` blob.
pub fn decode_packed_amec(blob: &[u8]) -> Result<PackedAmecBundle, String> {
    if blob.len() < 12 || &blob[..4] != AMEP_MAGIC {
        return Err("not a dynamic AMEP .amec bundle".to_owned());
    }
    let version = u32::from_le_bytes(blob[4..8].try_into().map_err(|_| "bad version")?);
    if version != AMEP_VERSION {
        return Err(format!("unsupported AMEP version {version}"));
    }
    let mut pos = 8usize;
    let take_u32 = |pos: &mut usize| -> Result<u32, String> {
        let end = pos
            .checked_add(4)
            .ok_or_else(|| "truncated AMEP blob".to_owned())?;
        if end > blob.len() {
            return Err("truncated AMEP blob".to_owned());
        }
        let v = u32::from_le_bytes(blob[*pos..end].try_into().map_err(|_| "bad u32")?);
        *pos = end;
        Ok(v)
    };
    let take_bytes = |pos: &mut usize, len: usize| -> Result<Vec<u8>, String> {
        let end = pos
            .checked_add(len)
            .ok_or_else(|| "truncated AMEP entry".to_owned())?;
        if end > blob.len() {
            return Err("truncated AMEP entry".to_owned());
        }
        let slice = blob[*pos..end].to_vec();
        *pos = end;
        Ok(slice)
    };
    let entry_len = take_u32(&mut pos)? as usize;
    let entry_rel = String::from_utf8(take_bytes(&mut pos, entry_len)?)
        .map_err(|e| format!("invalid UTF-8 entry path: {e}"))?;
    validate_packed_rel_path(&entry_rel)?;
    let count = take_u32(&mut pos)? as usize;
    let max_possible = blob.len().saturating_sub(pos) / 8;
    if count > max_possible {
        return Err("truncated AMEP entry list".to_owned());
    }
    let mut files = Vec::with_capacity(count.min(4096));
    let mut seen_paths = std::collections::HashSet::with_capacity(count.min(4096));
    for _ in 0..count {
        let p_len = take_u32(&mut pos)? as usize;
        let path = String::from_utf8(take_bytes(&mut pos, p_len)?)
            .map_err(|e| format!("invalid UTF-8 file path: {e}"))?;
        validate_packed_rel_path(&path)?;
        if !seen_paths.insert(path.clone()) {
            return Err(format!("duplicate AMEP file path: {path}"));
        }
        let d_len = take_u32(&mut pos)? as usize;
        let data = take_bytes(&mut pos, d_len)?;
        files.push((path, data));
    }
    if pos != blob.len() {
        return Err("unexpected trailing bytes in AMEP bundle".to_owned());
    }
    if !seen_paths.contains(&entry_rel) {
        return Err(format!(
            "AMEP entry path is missing from files: {entry_rel}"
        ));
    }
    Ok(PackedAmecBundle { entry_rel, files })
}

struct TempDirGuard(std::path::PathBuf);

impl Drop for TempDirGuard {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

fn create_amec_temp_dir() -> Result<TempDirGuard, String> {
    crate::atomic_file::create_private_temp_dir(&std::env::temp_dir(), "ame_rt_")
        .map(TempDirGuard)
        .map_err(|e| format!("failed to create temporary amec directory: {e}"))
}

/// Run either a dynamic `AMEP` `.amec` bundle or a static `AMEC` `.amec` blob.
pub fn run_amec_blob(blob: &[u8]) -> Result<(), String> {
    if blob.starts_with(AMEP_MAGIC) {
        let bundle = decode_packed_amec(blob)?;
        let temp_guard = create_amec_temp_dir()?;
        let temp_root = &temp_guard.0;
        let result = (|| -> Result<(), String> {
            for (rel, data) in &bundle.files {
                validate_packed_rel_path(rel)?;
                let dest = temp_root.join(rel);
                if let Some(parent) = dest.parent() {
                    std::fs::create_dir_all(parent)
                        .map_err(|e| format!("{}: {e}", parent.display()))?;
                }
                crate::atomic_file::write_file_atomic(&dest, data)
                    .map_err(|e| format!("{}: {e}", dest.display()))?;
            }
            let entry = temp_root.join(&bundle.entry_rel);
            let options = super::CompileOptions {
                sandbox_root: Some(temp_root.clone()),
            };
            let runtime =
                super::compile_file_with_options(&entry, &options).map_err(|e| e.to_string())?;
            runtime
                .run()
                .map_err(|e| format!("failed to run .amec: {e}"))
        })();
        return result;
    }
    if blob.starts_with(AMEC_MAGIC) {
        struct StaticAmecApp {
            doc: AmecDocument,
            theme: crate::theme::Theme,
            system_dark: Option<bool>,
            cfg: crate::app::WindowConfig,
        }
        impl crate::app::App for StaticAmecApp {
            fn window_title(&self) -> Option<String> {
                Some(self.doc.header.title.clone())
            }
            fn window_config(&self) -> crate::app::WindowConfig {
                self.cfg.clone()
            }
            fn theme(&self) -> crate::theme::Theme {
                if self.system_dark == Some(true) && self.doc.header.theme == "light" {
                    return self.theme.adapt_light_to_dark();
                }
                self.theme
            }
            fn on_event(&mut self, event: &crate::event::AmeEvent) {
                if let crate::event::AmeEvent::SystemThemeChanged { dark } = event {
                    self.system_dark = Some(*dark);
                }
            }
            fn shared_view_tree(&mut self) -> Option<crate::view::ViewTree> {
                Some(self.doc.tree.clone())
            }
        }

        let doc = decode_bytecode_amec(blob).map_err(|e| e.to_string())?;
        let theme = doc.header.theme_tokens.unwrap_or_else(|| {
            if doc.header.theme == "dark" {
                crate::theme::Theme::dark()
            } else {
                crate::theme::Theme::light()
            }
        });
        let cfg = crate::app::WindowConfig {
            title: doc.header.title.clone(),
            width: doc.header.width,
            height: doc.header.height,
            min_width: doc.header.min_width,
            min_height: doc.header.min_height,
            ..Default::default()
        };
        return crate::app::run(StaticAmecApp {
            doc,
            theme,
            system_dark: None,
            cfg,
        })
        .map_err(|e| format!("failed to run static .amec: {e}"));
    }
    Err("unrecognized .amec format (expected AMEP or AMEC header)".to_owned())
}

pub(super) fn diag(message: &str) -> Diagnostic {
    Diagnostic {
        source: "<ame build --target rust>".to_owned(),
        line: 1,
        column: 1,
        message: message.to_owned(),
        related: Vec::new(),
    }
}

pub(super) fn opt_u32(value: Option<u32>) -> String {
    match value {
        Some(v) => format!("Some({v})"),
        None => "None".to_owned(),
    }
}

pub(super) fn opt_f32(value: Option<f32>) -> String {
    match value {
        Some(v) => format!("Some({v:?})"),
        None => "None".to_owned(),
    }
}

pub(super) fn opt_bool(value: Option<bool>) -> String {
    match value {
        Some(v) => format!("Some({v})"),
        None => "None".to_owned(),
    }
}

pub(super) fn opt_string(value: Option<&str>) -> String {
    match value {
        Some(v) => format!("Some({v:?}.to_owned())"),
        None => "None".to_owned(),
    }
}

pub(super) fn opt_text_decoration(value: Option<&crate::view::TextDecoration>) -> String {
    match value {
        Some(dec) => format!("Some(ame_ui::view::TextDecoration::{dec:?})"),
        None => "None".to_owned(),
    }
}

#[cfg(test)]
mod pack_tests {
    use super::*;

    #[test]
    fn packed_amec_round_trips_entry_and_imports() {
        let dir = std::env::temp_dir().join(format!("amep_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("parts")).unwrap();
        std::fs::write(
            dir.join("parts/sub.ame"),
            "component Sub() { Text(\"ok\") }",
        )
        .unwrap();
        std::fs::write(
            dir.join("main.ame"),
            "app Main {\n  window { title: \"M\" size: 300, 200 min_size: 200, 120 }\n  import \"parts/sub.ame\";\n  view { Sub() }\n}\n",
        )
        .unwrap();
        let blob = emit_packed_amec(&dir.join("main.ame")).expect("packs");
        let decoded = decode_packed_amec(&blob).expect("decodes");
        assert_eq!(decoded.entry_rel, "main.ame");
        assert_eq!(decoded.files.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn packed_amec_errors_on_missing_import() {
        let dir = std::env::temp_dir().join(format!("amep_missing_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("main.ame"),
            "app Main {\n  import \"missing.ame\";\n  view { }\n}\n",
        )
        .unwrap();
        let err = emit_packed_amec(&dir.join("main.ame")).expect_err("missing import fails");
        assert!(err.contains("missing.ame"), "{err}");
        assert!(err.contains("does not exist"), "{err}");

        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn packed_amec_bounds_deep_import_nesting() {
        let dir = std::env::temp_dir().join(format!("amep_deep_test_{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for index in 0..40 {
            let next = if index == 39 {
                "component Leaf() { Text(\"ok\") }\n".to_owned()
            } else {
                format!("import \"m{}.ame\";\n", index + 1)
            };
            std::fs::write(dir.join(format!("m{index}.ame")), next).unwrap();
        }
        let err = emit_packed_amec(&dir.join("m0.ame")).expect_err("deep import chain fails");
        assert!(err.contains("import nesting exceeds 32 files"), "{err}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn run_amec_blob_rejects_import_escaping_unpacked_bundle() {
        let content = "app Main {\n  window { title: \"M\" size: 300, 200 min_size: 200, 120 }\n  import \"../secret.ame\";\n  view { }\n}\n";
        let mut blob = Vec::new();
        blob.extend_from_slice(AMEP_MAGIC);
        blob.extend_from_slice(&AMEP_VERSION.to_le_bytes());
        let entry = b"main.ame";
        blob.extend_from_slice(&(entry.len() as u32).to_le_bytes());
        blob.extend_from_slice(entry);
        blob.extend_from_slice(&1u32.to_le_bytes());
        blob.extend_from_slice(&(entry.len() as u32).to_le_bytes());
        blob.extend_from_slice(entry);
        blob.extend_from_slice(&(content.len() as u32).to_le_bytes());
        blob.extend_from_slice(content.as_bytes());
        let err = run_amec_blob(&blob).expect_err("escaping import must be rejected");
        assert!(err.contains("escapes the sandbox root"), "{err}");
    }

    #[test]
    fn amec_temp_dir_is_private_and_cleaned_up_on_drop() {
        let a = create_amec_temp_dir().expect("creates temp dir");
        let b = create_amec_temp_dir().expect("creates temp dir");
        assert_ne!(a.0, b.0);
        assert!(a.0.is_dir());
        assert!(b.0.is_dir());
        assert!(
            a.0.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("ame_rt_"))
        );
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = std::fs::metadata(&a.0).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o700);
        }

        let a_path = a.0.clone();
        drop(a);
        assert!(!a_path.exists());

        let panicked_path = b.0.clone();
        let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            let _guard = b;
            panic!("simulated unwind");
        }));
        assert!(!panicked_path.exists());
    }
}
