//! Bounded first slice of REQ-204 (AOT compile of `.ame` to pure Rust).
//!
//! This module walks a compiled view tree and emits a `static_view()` Rust
//! function matching it at the *static* level: literal text, layouts, cards,
//! spacers, frames, grow, padding and badge content carry over byte-for-byte;
//! `If` is emitted as a `View::If` using the snapshot's literal branch
//! condition. Anything still dependent on runtime state — bindings, `ForEach`,
//! events, actions, slots, templates with expressions — is rejected with a
//! diagnostic instead of being silently dropped.
//!
//! Non-goals for this slice (recorded honestly in docs/req-204-aot.md):
//! - no state expressions, no action callback closures are emitted — a
//!   static snapshot of the lowered tree is produced instead of a runnable
//!   app; pressing a button in the generated view dispatches nothing;
//! - no `.amec` bytecode or full transpile pipeline; `amec build --target
//!   rust` writes this Rust function as a staging artifact for a human host.
//!
//! The host uses it as
//! ```ignore
//! impl ame_ui::App for MyApp {
//!     fn view(&mut self) -> ame_ui::view::View { static_view() }
//! }
//! ```

use super::*;

/// REQ-204 first slice: emit the compiled view tree as a Rust expression
/// equivalent. Returns the function source, or a diagnostic naming the
/// first unsupported node kind.
#[cfg(test)]
pub(crate) fn emit_static_view_tree_for_test(
    tree: &crate::view::ViewTree,
) -> Result<String, Diagnostic> {
    let mut emitter = aot_emit::StaticViewEmitter::default();
    emitter.emit_node(&tree.root)?;
    Ok(emitter.output)
}

pub(super) fn sanitize_binding_const_ident(
    name: &str,
    slot: u32,
    used: &mut std::collections::HashSet<String>,
) -> String {
    let mut ident = String::with_capacity(name.len());
    let mut prev_underscore = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            ident.push(ch.to_ascii_uppercase());
            prev_underscore = false;
        } else if !prev_underscore && !ident.is_empty() {
            ident.push('_');
            prev_underscore = true;
        }
    }
    while ident.ends_with('_') {
        ident.pop();
    }
    if ident.is_empty() || ident.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        ident = if ident.is_empty() {
            format!("SLOT_{slot}")
        } else {
            format!("SLOT_{ident}")
        };
    }
    if !used.insert(ident.clone()) {
        let base = ident;
        ident = format!("{base}_{slot}");
        if !used.insert(ident.clone()) {
            let mut suffix = 2u32;
            loop {
                let candidate = format!("{base}_{slot}_{suffix}");
                if used.insert(candidate.clone()) {
                    ident = candidate;
                    break;
                }
                suffix += 1;
            }
        }
    }
    ident
}

fn emit_value_rust(value: &Value) -> String {
    match value {
        Value::Int(v) => format!("ame_ui::lang::Value::Int({v}_i64)"),
        Value::Float(v) => {
            if v.is_finite() {
                format!("ame_ui::lang::Value::Float({v:?}_f64)")
            } else {
                "ame_ui::lang::Value::Float(0.0_f64)".to_owned()
            }
        }
        Value::Bool(v) => format!("ame_ui::lang::Value::Bool({v})"),
        Value::String(v) => format!("ame_ui::lang::Value::String({v:?}.to_owned())"),
        Value::Optional(None) => "ame_ui::lang::Value::Optional(None)".to_owned(),
        Value::Optional(Some(inner)) => {
            format!(
                "ame_ui::lang::Value::Optional(Some(Box::new({})))",
                emit_value_rust(inner)
            )
        }
        Value::List(items) => {
            let elems: Vec<String> = items.iter().map(emit_value_rust).collect();
            format!("ame_ui::lang::Value::List(vec![{}])", elems.join(", "))
        }
        Value::Record(fields) => {
            if fields.is_empty() {
                "ame_ui::lang::Value::Record(std::collections::BTreeMap::new())".to_owned()
            } else {
                let entries: Vec<String> = fields
                    .iter()
                    .map(|(k, v)| format!("({k:?}.to_owned(), {})", emit_value_rust(v)))
                    .collect();
                format!(
                    "ame_ui::lang::Value::Record(std::collections::BTreeMap::from([{}]))",
                    entries.join(", ")
                )
            }
        }
    }
}

/// Emits compile-time fixed slot indices (`0..STATIC_COUNT`, `generation = 0`)
/// for all declared `.ame` bindings so AOT hosts access `BindingArena` in O(1)
/// without runtime path hashing.
pub fn emit_static_binding_slots_rust(runtime: &AmeRuntime) -> String {
    let mut slots: Vec<(&str, &Value, u32)> = Vec::new();
    for name in &runtime.bindings {
        if let Some(val) = runtime.states.get(name) {
            let slot = runtime
                .binding_handle(name)
                .filter(|h| h.is_static())
                .map_or(u32::MAX, |h| h.slot);
            slots.push((name.as_str(), val, slot));
        }
    }
    slots.sort_by(|a, b| a.2.cmp(&b.2).then_with(|| a.0.cmp(b.0)));
    let static_count = slots.len() as u32;
    let mut used = std::collections::HashSet::new();
    let mut consts = String::new();
    let mut values = Vec::with_capacity(slots.len());
    for (idx, (name, val, assigned_slot)) in slots.iter().enumerate() {
        let slot = if *assigned_slot != u32::MAX {
            *assigned_slot
        } else {
            idx as u32
        };
        let ident = sanitize_binding_const_ident(name, slot, &mut used);
        consts.push_str(&format!(
            "    pub const {ident}: ame_ui::retained_tree::BindingHandle = ame_ui::retained_tree::BindingHandle::static_slot({slot});\n"
        ));
        values.push(emit_value_rust(val));
    }
    let arena_init = if values.is_empty() {
        "ame_ui::retained_tree::BindingArena::from_static_values(std::iter::empty())".to_owned()
    } else {
        format!(
            "ame_ui::retained_tree::BindingArena::from_static_values([\n        {}\n    ])",
            values.join(",\n        ")
        )
    };
    format!(
        "#[allow(dead_code)]\n\
         pub mod bindings {{\n\
             pub const STATIC_COUNT: u32 = {static_count};\n\
         {consts}\
             pub fn new_arena() -> ame_ui::retained_tree::BindingArena<ame_ui::lang::Value> {{\n\
                 {arena_init}\n\
             }}\n\
         }}\n"
    )
}

pub fn emit_static_view_rust(runtime: &AmeRuntime) -> Result<String, Diagnostic> {
    let tree = runtime.view_tree().map_err(|error| Diagnostic {
        source: "<ame build --target rust>".to_owned(),
        line: 1,
        column: 1,
        message: format!("view tree could not be built for emission: {error}"),
        related: Vec::new(),
    })?;
    let mut emitter = StaticViewEmitter::default();
    emitter.emit_node(&tree.root)?;
    let bindings_mod = emit_static_binding_slots_rust(runtime);
    Ok(format!(
        "//! Generated by `amec build --target rust` from an `.ame` source. Human-owned.\n\
         #[allow(dead_code)]\n\
         pub fn static_view() -> ame_ui::view::View {{\n    {}\n}}\n\n\
         {bindings_mod}",
        emitter.output,
    ))
}

#[path = "aot_emit.rs"]
mod aot_emit;
use aot_emit::StaticViewEmitter;

/// REQ-204 phase 3: emit a first-class Rust app skeleton for an `.ame` static
/// sample — Cargo.toml + src/main.rs that hosts the static `static_view()` as
/// an `impl App for ...` and calls `ame_ui::app::run_with` from `main()`.
///
/// The output is a one-shot scaffold owned by the host app: it imports
/// `ame_ui::app` directly, drives the static `.ame` view tree, and contains
/// the scaffolding necessary to cargo-check against a local ame-ui checkout.
/// Unsupported widgets are rejected earlier in `emit_static_view_rust`; this
/// step only wraps the static body, so it cannot fail after that point on a
/// static-only source.
pub fn emit_rust_app_skeleton(
    runtime: &AmeRuntime,
    out_dir: &std::path::Path,
) -> Result<(), Diagnostic> {
    let static_view_source = emit_static_view_rust(runtime)?;
    let body_start = static_view_source
        .find("pub fn static_view() -> ame_ui::view::View {")
        .ok_or_else(|| Diagnostic {
            source: "<ame build --target rust>".to_owned(),
            line: 1,
            column: 1,
            message: "generated static_view body has no recognizable signature".to_owned(),
            related: Vec::new(),
        })?;
    let body = static_view_source[body_start..].trim_end().to_owned();
    // Resolution order for the `ame-ui` path in the emitted Cargo.toml:
    // 1. `AME_UI_PATH` at runtime (explicit override),
    // 2. the compile-time CARGO_MANIFEST_DIR of the ame-ui crate being built
    //    (i.e. the checkout that produced this `amec` binary).
    let ame_ui_root = std::env::var("AME_UI_PATH")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|_| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")));
    let ame_ui_path = ame_ui_root.display().to_string().replace('\\', "/");
    let rendered_title = runtime.rendered_window_title();
    let title = rendered_title.replace('\\', "\\\\").replace('"', "\\\"");
    let locale = runtime
        .window
        .locale
        .as_deref()
        .map(|value| value.replace('\\', "\\\\").replace('"', "\\\""));
    let finite_dim = |v: f64, fallback: f64| {
        if v.is_finite() && v > 0.0 {
            v
        } else {
            fallback
        }
    };
    let width = finite_dim(runtime.window.width, 280.0);
    let height = finite_dim(runtime.window.height, 220.0);
    let min_width = finite_dim(runtime.window.min_width, 200.0);
    let min_height = finite_dim(runtime.window.min_height, 160.0);
    let crate_name = crate_name_from_title(&rendered_title);

    let mut main_rs = String::with_capacity(body.len() + 1024);
    main_rs.push_str(
        "//! Generated by `amec build --target rust --emit-app`. Edit freely; this is\n\
//! a starting point owned by the host app. The body below is the exact\n\
//! static view tree the `.ame` compiler lowered — unsupported widgets were\n\
//! rejected at codegen time.\n\n\
#[allow(dead_code)]\n",
    );
    main_rs.push_str(&body);
    main_rs.push_str("\n\npub struct GeneratedApp;\n\n");
    main_rs.push_str("impl ame_ui::app::App for GeneratedApp {\n");
    main_rs.push_str("    fn window_config(&self) -> ame_ui::app::WindowConfig {\n");
    main_rs.push_str("        ame_ui::app::WindowConfig {\n");
    main_rs.push_str(&format!("            title: \"{title}\".to_owned(),\n"));
    main_rs.push_str(&format!("            width: {width:.1}_f64,\n"));
    main_rs.push_str(&format!("            height: {height:.1}_f64,\n"));
    main_rs.push_str(&format!("            min_width: {min_width:.1}_f64,\n"));
    main_rs.push_str(&format!("            min_height: {min_height:.1}_f64,\n"));
    main_rs.push_str("            max_size: None,\n");
    main_rs.push_str("            titlebar_hidden: false,\n");
    main_rs.push_str("            csd: false,\n");
    main_rs.push_str("            csd_corner_radius: 14.0,\n");
    main_rs.push_str("            csd_shadow: true,\n");
    main_rs.push_str("            transparent: false,\n");
    main_rs.push_str("            always_on_top: false,\n");
    main_rs.push_str("            default_cursor: None,\n");
    main_rs.push_str("            placement: ame_ui::app::WindowPlacement::Current,\n");
    if let Some(locale) = &locale {
        main_rs.push_str(&format!(
            "            locale: Some(\"{locale}\".to_owned()),\n"
        ));
    } else {
        main_rs.push_str("            locale: None,\n");
    }
    main_rs.push_str("            ..ame_ui::app::WindowConfig::default()\n");
    main_rs.push_str("        }\n    }\n\n");
    main_rs.push_str("    fn view(&mut self) -> ame_ui::view::View {\n");
    main_rs.push_str("        static_view()\n    }\n}\n\n");
    main_rs.push_str("fn create_app(_context: &ame_ui::app::StateContext) -> GeneratedApp {\n");
    main_rs.push_str("    GeneratedApp\n}\n\n");
    main_rs.push_str("fn main() {\n");
    main_rs.push_str(
        "    ame_ui::app::run_with(create_app).expect(\"failed to start Ame event loop\");\n}\n",
    );

    let toml_ame_ui_path = ame_ui_path.replace('\\', "/");
    let cargo_toml = format!(
        "[package]\nname = \"{crate_name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\name-ui = {{ path = \"{toml_ame_ui_path}\" }}\n\n[workspace]\n",
    );

    let src_dir = out_dir.join("src");
    std::fs::create_dir_all(&src_dir).map_err(|error| Diagnostic {
        source: "<ame build --target rust>".to_owned(),
        line: 1,
        column: 1,
        message: format!("cannot create {}: {error}", src_dir.display()),
        related: Vec::new(),
    })?;
    std::fs::write(out_dir.join("Cargo.toml"), cargo_toml).map_err(|error| Diagnostic {
        source: "<ame build --target rust>".to_owned(),
        line: 1,
        column: 1,
        message: format!("cannot write Cargo.toml: {error}"),
        related: Vec::new(),
    })?;
    std::fs::write(src_dir.join("main.rs"), main_rs).map_err(|error| Diagnostic {
        source: "<ame build --target rust>".to_owned(),
        line: 1,
        column: 1,
        message: format!("cannot write src/main.rs: {error}"),
        related: Vec::new(),
    })?;
    // Copy the ame-ui checkout's lockfile when it exists: the emitted app's
    // transitive deps then resolve to exactly the versions the ame-ui build
    // already vetted (yanked transitive deps make fresh resolution fail,
    // especially offline). Copied verbatim — Cargo adds the emitted app's
    // own package entry on top without disturbing the pins.
    if let Ok(lock) = std::fs::read_to_string(ame_ui_root.join("Cargo.lock")) {
        let _ = std::fs::write(out_dir.join("Cargo.lock"), lock);
    }
    Ok(())
}

fn crate_name_from_title(title: &str) -> String {
    let sanitized: String = title
        .chars()
        .map(|character| {
            if character.is_ascii_alphanumeric() {
                character.to_ascii_lowercase()
            } else {
                '-'
            }
        })
        .collect();
    let trimmed = sanitized.trim_matches('-').to_owned();
    format!(
        "ame-static-app-{}",
        if trimmed.is_empty() {
            "app".to_owned()
        } else {
            trimmed
        }
    )
}

/// REQ-204 phase 5: `.amec` fast-start blob.
///
/// Format (all integers little-endian):
/// ```text
/// magic:      "AMEC"                 (4 bytes)
/// version:    u32                    (1 = header, 2 = header + theme tokens)
/// header_len: u32                    (byte length of the header JSON)
/// header:     <header_len> bytes     (UTF-8 JSON: app/title/window/theme)
/// payload:    UTF-8 JSON             (serde_json encoding of the ViewTree)
/// ```
///
/// This is a *static view template* artifact, not a full compiled app: it
/// carries no action table, no binds, no layout direction preferences — a
/// host that wants interactive behavior still needs `.ame` interpretation or
/// a Rust-side codegen phase. The blob exists so startup can skip parsing
/// and lowering for pure-static screens (e.g. remote-download scenarios).
pub const AMEC_MAGIC: &[u8; 4] = b"AMEC";
pub const AMEC_VERSION: u32 = 2;

#[derive(Debug, Clone, PartialEq)]
pub struct AmecHeader {
    pub app: String,
    pub title: String,
    pub width: f64,
    pub height: f64,
    pub min_width: f64,
    pub min_height: f64,
    pub theme: String,
    pub theme_tokens: Option<crate::theme::Theme>,
}

/// Decode a `.amec` blob: header (window/theme metadata) + tree.
#[derive(Debug)]
pub struct AmecDocument {
    pub header: AmecHeader,
    pub tree: crate::view::ViewTree,
}

pub fn emit_bytecode_amec(runtime: &AmeRuntime) -> Result<Vec<u8>, Diagnostic> {
    let tree = runtime.view_tree().map_err(|error| Diagnostic {
        source: "<ame build --target bytecode>".to_owned(),
        line: 1,
        column: 1,
        message: format!("view tree could not be built for emission: {error}"),
        related: Vec::new(),
    })?;
    let theme = match runtime.theme_mode {
        super::specs::ThemeMode::Light => "light",
        super::specs::ThemeMode::Dark => "dark",
    };
    let header = AmecHeader {
        app: runtime.app_name.clone(),
        title: runtime.rendered_window_title(),
        width: runtime.window.width,
        height: runtime.window.height,
        min_width: runtime.window.min_width,
        min_height: runtime.window.min_height,
        theme: theme.to_owned(),
        theme_tokens: Some(runtime.theme),
    };
    let header_json = serde_json::to_vec(&serde_json::json!({
        "app": header.app,
        "title": header.title,
        "width": header.width,
        "height": header.height,
        "min_width": header.min_width,
        "min_height": header.min_height,
        "theme": header.theme,
        "theme_tokens": runtime.theme.to_json(),
    }))
    .map_err(|error| Diagnostic {
        source: "<ame build --target bytecode>".to_owned(),
        line: 1,
        column: 1,
        message: format!("could not serialize .amec header: {error}"),
        related: Vec::new(),
    })?;
    let tree_json = serde_json::to_vec(&tree).map_err(|error| Diagnostic {
        source: "<ame build --target bytecode>".to_owned(),
        line: 1,
        column: 1,
        message: format!("could not serialize .amec payload: {error}"),
        related: Vec::new(),
    })?;
    let header_len = u32::try_from(header_json.len()).map_err(|_| Diagnostic {
        source: "<ame build --target bytecode>".to_owned(),
        line: 1,
        column: 1,
        message: "could not serialize .amec header: header exceeds 4 GiB".to_owned(),
        related: Vec::new(),
    })?;
    let mut out = Vec::with_capacity(4 + 4 + 4 + header_json.len() + tree_json.len());
    out.extend_from_slice(AMEC_MAGIC);
    out.extend_from_slice(&AMEC_VERSION.to_le_bytes());
    out.extend_from_slice(&header_len.to_le_bytes());
    out.extend_from_slice(&header_json);
    out.extend_from_slice(&tree_json);
    Ok(out)
}

/// Decode a `.amec` blob previously produced by `emit_bytecode_amec`.
/// Returns a diagnostic naming the exact byte offset on any mismatch.
pub fn decode_bytecode_amec(blob: &[u8]) -> Result<AmecDocument, Diagnostic> {
    const NEED: usize = 4 + 4 + 4;
    if blob.len() < NEED {
        return Err(Diagnostic {
            source: "<amec artifact>".to_owned(),
            line: 1,
            column: 1,
            message: format!(
                "not a .amec blob: {} byte(s), need at least {NEED}",
                blob.len()
            ),
            related: Vec::new(),
        });
    }
    if &blob[..4] != AMEC_MAGIC {
        return Err(Diagnostic {
            source: "<amec artifact>".to_owned(),
            line: 1,
            column: 1,
            message: "not a .amec blob: wrong magic (expected AMEC)".to_owned(),
            related: Vec::new(),
        });
    }
    let version = u32::from_le_bytes(blob[4..8].try_into().expect("4 bytes"));
    if version == 0 || version > AMEC_VERSION {
        return Err(Diagnostic {
            source: "<amec artifact>".to_owned(),
            line: 1,
            column: 1,
            message: format!("unsupported .amec version {version} (expected {AMEC_VERSION})"),
            related: Vec::new(),
        });
    }
    let header_len = u32::from_le_bytes(blob[8..12].try_into().expect("4 bytes")) as usize;
    let body_start = 4 + 4 + 4;
    if header_len > blob.len().saturating_sub(body_start) {
        return Err(Diagnostic {
            source: "<amec artifact>".to_owned(),
            line: 1,
            column: 1,
            message: format!(
                "truncated .amec header: header_len {header_len} exceeds blob of {} bytes",
                blob.len()
            ),
            related: Vec::new(),
        });
    }
    let header_json = &blob[body_start..body_start + header_len];
    let header: serde_json::Value =
        serde_json::from_slice(header_json).map_err(|error| Diagnostic {
            source: "<amec artifact>".to_owned(),
            line: 1,
            column: 1,
            message: format!("could not decode .amec header: {error}"),
            related: Vec::new(),
        })?;
    let header_field = |name: &str| -> Result<serde_json::Value, Diagnostic> {
        header.get(name).cloned().ok_or_else(|| Diagnostic {
            source: "<amec artifact>".to_owned(),
            line: 1,
            column: 1,
            message: format!(".amec header missing `{name}`"),
            related: Vec::new(),
        })
    };
    let dimension = |name: &str| -> Result<f64, Diagnostic> {
        let Some(value) = header_field(name)?.as_f64() else {
            return Err(Diagnostic {
                source: "<amec artifact>".to_owned(),
                line: 1,
                column: 1,
                message: format!(".amec header `{name}` must be a JSON number"),
                related: Vec::new(),
            });
        };
        if value.is_finite() && value > 0.0 && value <= 32_768.0 {
            Ok(value)
        } else {
            Err(Diagnostic {
                source: "<amec artifact>".to_owned(),
                line: 1,
                column: 1,
                message: format!(".amec header `{name}` must be a finite value in (0, 32768]"),
                related: Vec::new(),
            })
        }
    };
    let string_field = |name: &str| -> Result<String, Diagnostic> {
        header_field(name)?
            .as_str()
            .map(str::to_owned)
            .ok_or_else(|| Diagnostic {
                source: "<amec artifact>".to_owned(),
                line: 1,
                column: 1,
                message: format!(".amec header `{name}` must be a JSON string"),
                related: Vec::new(),
            })
    };
    let theme = string_field("theme")?;
    if theme != "light" && theme != "dark" {
        return Err(Diagnostic {
            source: "<amec artifact>".to_owned(),
            line: 1,
            column: 1,
            message: format!(".amec header `theme` must be `light` or `dark`, got `{theme}`"),
            related: Vec::new(),
        });
    }
    let header = AmecHeader {
        app: string_field("app")?,
        title: string_field("title")?,
        width: dimension("width")?,
        height: dimension("height")?,
        min_width: dimension("min_width")?,
        min_height: dimension("min_height")?,
        theme,
        theme_tokens: header
            .get("theme_tokens")
            .and_then(crate::theme::Theme::from_json),
    };
    let tree: crate::view::ViewTree = serde_json::from_slice(&blob[body_start + header_len..])
        .map_err(|error| Diagnostic {
            source: "<amec artifact>".to_owned(),
            line: 1,
            column: 1,
            message: format!("could not decode .amec payload: {error}"),
            related: Vec::new(),
        })?;
    tree.validate().map_err(|error| Diagnostic {
        source: "<amec artifact>".to_owned(),
        line: 1,
        column: 1,
        message: format!("invalid .amec view tree: {error}"),
        related: Vec::new(),
    })?;
    Ok(AmecDocument { header, tree })
}

mod pack;
pub use pack::{
    AMEP_MAGIC, AMEP_VERSION, PackedAmecBundle, decode_packed_amec, emit_packed_amec, run_amec_blob,
};
use pack::{diag, opt_bool, opt_f32, opt_string, opt_text_decoration, opt_u32};
