//! REQ-508: pure, side-effect-free build-profile resolution for `amec build`.
//!
//! `--minimal` selects a size-optimised profile: `opt-level = "z"`, fat LTO,
//! symbol stripping, unused-asset exclusion and a `wasm-opt -Oz` post-pass.
//! The post-pass is *configured* for every minimal profile (the manifest always
//! records `-Oz`) but is only *enabled* when the build targets wasm32 — native
//! release artifacts have no wasm to post-process.
//!
//! This module deliberately touches no filesystem, environment, cargo or
//! `wasm-opt`: the CLI records the resolved settings in the emitted build
//! manifest, and the real toolchain wiring remains a host-side concern. Keeping
//! the resolver pure makes the discriminating pins cheap and deterministic.

use serde::Serialize;

/// Distribution platform a profile is resolved for.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Platform {
    Native,
    Wasm32,
}

impl Platform {
    pub fn label(self) -> &'static str {
        match self {
            Self::Native => "native",
            Self::Wasm32 => "wasm32",
        }
    }

    fn runs_wasm_opt(self) -> bool {
        matches!(self, Self::Wasm32)
    }
}

/// Fully resolved build-profile settings. Every field is plain data so this
/// can be serialised straight into `amec build --manifest` output.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct BuildProfile {
    /// `"minimal"` or `"release"` (the ordinary release defaults).
    pub profile: &'static str,
    pub minimal: bool,
    pub platform: Platform,
    pub opt_level: &'static str,
    pub lto: bool,
    pub strip: bool,
    pub exclude_unused_assets: bool,
    /// True only when the wasm-opt post-pass actually runs (wasm32 + minimal).
    pub wasm_opt: bool,
    /// Configured wasm-opt level; `Some("Oz")` for every minimal profile.
    pub wasm_opt_level: Option<&'static str>,
    /// Configured wasm-opt invocation; `["-Oz"]` for every minimal profile.
    pub wasm_opt_args: Vec<String>,
    /// Cargo `[profile.release]` lines representing the optimisation settings.
    pub cargo_profile_flags: Vec<String>,
    /// Equivalent `RUSTFLAGS` entries, for hosts that do not use a Cargo profile.
    pub rustflags: Vec<String>,
}

impl BuildProfile {
    /// Render the profile as the JSON document written by `--manifest`.
    pub fn manifest(&self, app_name: &str, build_target: &str) -> serde_json::Value {
        serde_json::json!({
            "request": "REQ-508",
            "app_name": app_name,
            "build_target": build_target,
            "profile": self.profile,
            "minimal": self.minimal,
            "platform": self.platform.label(),
            "opt_level": self.opt_level,
            "lto": self.lto,
            "strip": self.strip,
            "exclude_unused_assets": self.exclude_unused_assets,
            "wasm_opt": self.wasm_opt,
            "wasm_opt_level": self.wasm_opt_level,
            "wasm_opt_args": self.wasm_opt_args,
            "cargo_profile_flags": self.cargo_profile_flags,
            "rustflags": self.rustflags,
        })
    }
}

/// Resolve the profile for a build invocation. Pure and total: the same
/// arguments always yield the same profile, so pins can compare values directly.
pub fn resolve(minimal: bool, platform: Platform) -> BuildProfile {
    if minimal {
        BuildProfile {
            profile: "minimal",
            minimal: true,
            platform,
            opt_level: "z",
            lto: true,
            strip: true,
            exclude_unused_assets: true,
            wasm_opt: platform.runs_wasm_opt(),
            wasm_opt_level: Some("Oz"),
            wasm_opt_args: vec!["-Oz".to_owned()],
            cargo_profile_flags: vec![
                "opt-level = \"z\"".to_owned(),
                "lto = true".to_owned(),
                "strip = true".to_owned(),
                "codegen-units = 1".to_owned(),
                "panic = \"abort\"".to_owned(),
            ],
            rustflags: vec![
                "-C opt-level=z".to_owned(),
                "-C lto=fat".to_owned(),
                "-C strip=symbols".to_owned(),
            ],
        }
    } else {
        // Ordinary Cargo release defaults; deliberately *not* size-tuned so
        // the pin can tell a minimal build apart from a plain release build.
        BuildProfile {
            profile: "release",
            minimal: false,
            platform,
            opt_level: "3",
            lto: false,
            strip: false,
            exclude_unused_assets: false,
            wasm_opt: false,
            wasm_opt_level: None,
            wasm_opt_args: Vec::new(),
            cargo_profile_flags: vec!["opt-level = 3".to_owned()],
            rustflags: Vec::new(),
        }
    }
}

/// Parse the CLI's `--platform` value. Unknown values are rejected rather than
/// silently falling back to native, so a typo cannot produce a misleading
/// manifest.
pub fn parse_platform(value: &str) -> Result<Platform, String> {
    match value.trim().to_ascii_lowercase().as_str() {
        "native" => Ok(Platform::Native),
        "wasm32" | "wasm" => Ok(Platform::Wasm32),
        other => Err(format!(
            "unsupported platform `{other}`; use `--platform native|wasm32`"
        )),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimal_resolver_selects_every_size_setting() {
        let profile = resolve(true, Platform::Native);
        assert_eq!(profile.profile, "minimal");
        assert!(profile.minimal);
        assert_eq!(profile.opt_level, "z");
        assert!(profile.lto);
        assert!(profile.strip);
        assert!(profile.exclude_unused_assets);
        assert_eq!(profile.wasm_opt_level, Some("Oz"));
        assert_eq!(profile.wasm_opt_args, vec!["-Oz"]);
        assert!(
            profile
                .cargo_profile_flags
                .contains(&"lto = true".to_owned())
        );
        assert!(
            profile
                .cargo_profile_flags
                .contains(&"strip = true".to_owned())
        );
        assert!(
            profile
                .cargo_profile_flags
                .contains(&"opt-level = \"z\"".to_owned())
        );
        assert!(
            profile
                .rustflags
                .iter()
                .any(|flag| flag.contains("opt-level=z"))
        );
    }

    #[test]
    fn default_resolver_keeps_ordinary_release_settings() {
        let profile = resolve(false, Platform::Native);
        assert_eq!(profile.profile, "release");
        assert!(!profile.minimal);
        assert_eq!(profile.opt_level, "3");
        assert!(!profile.lto);
        assert!(!profile.strip);
        assert!(!profile.exclude_unused_assets);
        assert_eq!(profile.wasm_opt_level, None);
        assert!(profile.wasm_opt_args.is_empty());
        assert!(profile.rustflags.is_empty());
    }

    #[test]
    fn wasm_opt_only_runs_for_minimal_wasm32_builds() {
        let wasm = resolve(true, Platform::Wasm32);
        assert!(wasm.wasm_opt, "wasm32 minimal must enable the post-pass");
        assert_eq!(wasm.wasm_opt_level, Some("Oz"));
        assert_eq!(wasm.wasm_opt_args, vec!["-Oz"]);

        let native = resolve(true, Platform::Native);
        assert!(!native.wasm_opt, "native builds have no wasm to optimise");
        // The post-pass is still *configured* so the manifest can show it.
        assert_eq!(native.wasm_opt_args, vec!["-Oz"]);

        let plain_wasm = resolve(false, Platform::Wasm32);
        assert!(!plain_wasm.wasm_opt);
        assert!(plain_wasm.wasm_opt_args.is_empty());
    }

    #[test]
    fn manifest_json_records_the_resolved_profile() {
        let manifest = resolve(true, Platform::Wasm32).manifest("Demo", "rust");
        assert_eq!(manifest["profile"], "minimal");
        assert_eq!(manifest["opt_level"], "z");
        assert_eq!(manifest["lto"], true);
        assert_eq!(manifest["strip"], true);
        assert_eq!(manifest["exclude_unused_assets"], true);
        assert_eq!(manifest["wasm_opt"], true);
        assert_eq!(manifest["wasm_opt_args"][0], "-Oz");
        assert_eq!(manifest["platform"], "wasm32");

        let plain = resolve(false, Platform::Native).manifest("Demo", "rust");
        assert_eq!(plain["profile"], "release");
        assert_eq!(plain["opt_level"], "3");
        assert_eq!(plain["lto"], false);
        assert_eq!(plain["strip"], false);
        assert_eq!(plain["exclude_unused_assets"], false);
        assert!(plain["wasm_opt_args"].as_array().unwrap().is_empty());
    }

    #[test]
    fn resolver_is_deterministic_and_validates_platform() {
        assert_eq!(
            resolve(true, Platform::Native),
            resolve(true, Platform::Native)
        );
        assert_eq!(parse_platform("native"), Ok(Platform::Native));
        assert_eq!(parse_platform("wasm32"), Ok(Platform::Wasm32));
        assert!(parse_platform("esp32").is_err());
    }

    #[test]
    fn parse_platform_is_case_insensitive_and_trims_whitespace() {
        assert_eq!(parse_platform("  NATIVE "), Ok(Platform::Native));
        assert_eq!(parse_platform("Wasm32"), Ok(Platform::Wasm32));
        assert_eq!(parse_platform(" WASM "), Ok(Platform::Wasm32));
    }
}
