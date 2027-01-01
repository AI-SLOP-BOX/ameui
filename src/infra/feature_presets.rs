//! REQ-505: pure modular Cargo-feature resolver + dependency-delta estimate.
//!
//! The crate ships one minimal core (`aot-runtime`) and seven opt-in capability
//! flags (`compiler`, `watch`, `svg`, `clipboard`, `tray`, `ffi`, `motion-fx`).
//! Three named presets expand to those flags so a host can pick a whole
//! configuration at project creation (`amec new --preset ...`) or switch one
//! later:
//!
//! * `minimal` — core only (`--no-default-features --features aot-runtime`).
//! * `desktop` — core + compiler, svg, clipboard, tray, ffi.
//! * `studio`  — every flag (the historical full configuration).
//!
//! This module is deliberately **pure**: no filesystem, environment, cargo or
//! clock access. It models which dependency crates each flag *would* drop, and
//! pins the Cargo.toml `[features]` declarations with a compile-time
//! `include_str!` test at the bottom of the file. That keeps the discriminating
//! pins cheap, offline and deterministic.
//!
//! HONEST SCOPE / RESIDUAL: `Cargo.toml` already marks `toml_edit`, `notify`,
//! `resvg`, `arboard`, `muda`, and `tray-icon` as `optional` and wires them to
//! `compiler`, `watch`, `svg`, `clipboard`, and `tray` (with `motion-fx`
//! forwarding to `ameui-motion/morph-fx`). `muda` is declared only for
//! macOS/Windows targets; on Linux the `tray` flag reaches `tray-icon`'s ksni
//! backend. `aot-runtime` gates the AOT bytecode/runtime module (`src/lang/aot`) and `ffi`
//! gates the C ABI module (`src/lang/ffi`); neither activates a dependency.
//! `wasm32-unknown-unknown` release `.wasm` sizes are now measured and recorded
//! in `docs/performance-baselines.md` (`minimal`: 13,648,897 B raw / 5,379,700 B
//! gzip; `desktop`: 16,143,902 B raw / 6,212,956 B gzip; `studio`: 16,121,544 B
//! raw / 6,211,495 B gzip; delta -15.3% raw / -13.4% gzip). Full module-level
//! `#[cfg(feature = ...)]` gating, shrinking `image` decoders, switching
//! `crate-type`, and native release binary measurements remain follow-up work
//! owned by the centralized Linux CI. The delta API below remains a dependency
//! count estimate.

use std::collections::BTreeSet;
use std::str::FromStr;

/// Individually selectable Cargo feature flags modelled by the resolver.
///
/// Enum order is the canonical display order used by presets and by the
/// generated `--features` argument; the BTree-derived `Ord` matches it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum Feature {
    AotRuntime,
    Compiler,
    Watch,
    Svg,
    Clipboard,
    Tray,
    Ffi,
    MotionFx,
}

/// All opt-in flags in canonical order (the core flag included).
pub const ALL_FEATURES: [Feature; 8] = [
    Feature::AotRuntime,
    Feature::Compiler,
    Feature::Watch,
    Feature::Svg,
    Feature::Clipboard,
    Feature::Tray,
    Feature::Ffi,
    Feature::MotionFx,
];

impl Feature {
    /// The exact Cargo feature name, as declared in `Cargo.toml`.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::AotRuntime => "aot-runtime",
            Self::Compiler => "compiler",
            Self::Watch => "watch",
            Self::Svg => "svg",
            Self::Clipboard => "clipboard",
            Self::Tray => "tray",
            Self::Ffi => "ffi",
            Self::MotionFx => "motion-fx",
        }
    }

    /// Parse a Cargo feature name. Unknown names are rejected instead of being
    /// silently dropped, so a typo in `--features` cannot yield a false pin.
    pub fn parse(value: &str) -> Result<Self, String> {
        let trimmed = value.trim();
        ALL_FEATURES
            .iter()
            .copied()
            .find(|feature| feature.as_str() == trimmed)
            .ok_or_else(|| format!("unknown AmeUI feature `{trimmed}`"))
    }

    /// Dependency crates this flag adds on top of the minimal core.
    ///
    /// These are *crate names*, sorted, not transitive dependency counts: the
    /// goal is a stable, auditable estimate of what a configuration pulls in.
    pub const fn dependencies(self) -> &'static [&'static str] {
        match self {
            // The core contributes CORE_DEPENDENCIES and nothing else.
            Self::AotRuntime => &[],
            // `.ame` manifest parsing (as opposed to the JSON runtime core).
            Self::Compiler => &["toml_edit"],
            // File watching / hot reload.
            Self::Watch => &["notify"],
            // Vector rasterisation.
            Self::Svg => &["resvg"],
            // Desktop clipboard integration.
            Self::Clipboard => &["arboard"],
            // OS tray and native menus.
            Self::Tray => &["muda", "tray-icon"],
            // Host bindings: raw handles, wasm bindgen stack and wasm RNG.
            Self::Ffi => &[
                "getrandom",
                "js-sys",
                "raw-window-handle",
                "wasm-bindgen",
                "wasm-bindgen-futures",
                "web-sys",
            ],
            // Encoded image decoders / advanced visual effects. A minimal core
            // takes raw textures and drops the whole `image` stack.
            Self::MotionFx => &["image"],
        }
    }
}

impl std::fmt::Display for Feature {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Feature {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

/// Dependency crates retained by the `aot-runtime` core alone.
pub const CORE_DEPENDENCIES: &[&str] = &[
    "accesskit",
    "accesskit_winit",
    "parley",
    "pollster",
    "serde",
    "serde_json",
    "swash",
    "taffy",
    "unicode-bidi",
    "unicode-script",
    "unicode-segmentation",
    "unicode-width",
    "vello",
    "winit",
];

/// Named whole-configuration presets. `studio` is a strict superset of
/// `desktop`, which is a strict superset of `minimal`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Preset {
    Minimal,
    Desktop,
    Studio,
}

/// All presets in increasing size order.
pub const ALL_PRESETS: [Preset; 3] = [Preset::Minimal, Preset::Desktop, Preset::Studio];

impl Preset {
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Minimal => "minimal",
            Self::Desktop => "desktop",
            Self::Studio => "studio",
        }
    }

    pub fn parse(value: &str) -> Result<Self, String> {
        let trimmed = value.trim();
        ALL_PRESETS
            .iter()
            .copied()
            .find(|preset| preset.as_str() == trimmed)
            .ok_or_else(|| format!("unknown AmeUI preset `{trimmed}`"))
    }

    /// Flattened feature set of the preset. Kept flat (rather than
    /// `studio = [desktop, ...]`) so the Cargo.toml pin is a direct equality
    /// check and `amec new --preset` can emit one explicit `--features` list.
    pub fn features(self) -> Vec<Feature> {
        match self {
            Self::Minimal => vec![Feature::AotRuntime],
            Self::Desktop => vec![
                Feature::AotRuntime,
                Feature::Compiler,
                Feature::Svg,
                Feature::Clipboard,
                Feature::Tray,
                Feature::Ffi,
            ],
            Self::Studio => ALL_FEATURES.to_vec(),
        }
    }
}

impl std::fmt::Display for Preset {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

impl FromStr for Preset {
    type Err = String;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

/// A fully resolved, side-effect-free build configuration.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolvedConfig {
    /// Preset name, or `"custom"` for an explicit feature list.
    pub name: String,
    /// The preset this came from, if any.
    pub preset: Option<Preset>,
    /// Selected flags, deduplicated and in canonical order.
    pub features: BTreeSet<Feature>,
    /// Offline Cargo arguments that select exactly this configuration.
    pub cargo_args: Vec<String>,
    /// Estimated direct dependency crates, sorted.
    pub dependencies: Vec<String>,
    /// False when the core flag is missing: such a configuration is not a
    /// valid AmeUI build and no dependency set is reported for it.
    pub buildable: bool,
}

impl ResolvedConfig {
    pub fn has(&self, feature: Feature) -> bool {
        self.features.contains(&feature)
    }

    pub fn dependency_count(&self) -> usize {
        self.dependencies.len()
    }

    /// Render the configuration as a copy-pasteable cargo command.
    pub fn cargo_command(&self) -> String {
        if self.cargo_args.is_empty() {
            "cargo build".to_owned()
        } else {
            format!("cargo build {}", self.cargo_args.join(" "))
        }
    }
}

/// Resolve a named preset to its dependency set and cargo invocation.
pub fn resolve_preset(preset: Preset) -> ResolvedConfig {
    resolve_named(Some(preset), &preset.features())
}

/// Resolve an arbitrary feature list. Missing the core flag yields an
/// unbuildable configuration (pins can assert this rather than silently
/// getting a "minimal" build by accident).
pub fn resolve_features(features: &[Feature]) -> ResolvedConfig {
    resolve_named(None, features)
}

fn resolve_named(preset: Option<Preset>, features: &[Feature]) -> ResolvedConfig {
    let selected: BTreeSet<Feature> = features.iter().copied().collect();
    let buildable = selected.contains(&Feature::AotRuntime);
    let name = preset.map_or_else(|| "custom".to_owned(), |p| p.as_str().to_owned());

    if !buildable {
        return ResolvedConfig {
            name,
            preset,
            features: selected,
            cargo_args: Vec::new(),
            dependencies: Vec::new(),
            buildable: false,
        };
    }

    let mut dependencies: BTreeSet<String> = CORE_DEPENDENCIES
        .iter()
        .map(|crate_name| (*crate_name).to_owned())
        .collect();
    for feature in &selected {
        for crate_name in feature.dependencies() {
            dependencies.insert((*crate_name).to_owned());
        }
    }

    let feature_list = selected
        .iter()
        .map(|feature| feature.as_str())
        .collect::<Vec<_>>()
        .join(",");
    ResolvedConfig {
        name,
        preset,
        features: selected,
        cargo_args: vec![
            "--no-default-features".to_owned(),
            "--features".to_owned(),
            feature_list,
        ],
        dependencies: dependencies.into_iter().collect(),
        buildable: true,
    }
}

/// Parse the feature-relevant part of a cargo invocation. Only
/// `--no-default-features`, `--features a,b` and `--features=a,b` are
/// understood; anything else is rejected so a pin cannot pass on a typo.
pub fn parse_cargo_args(args: &[&str]) -> Result<(bool, BTreeSet<Feature>), String> {
    let mut no_default_features = false;
    let mut features = BTreeSet::new();
    let mut index = 0;
    while index < args.len() {
        let argument = args[index];
        match argument {
            "--no-default-features" => {
                no_default_features = true;
                index += 1;
            }
            "--features" => {
                let value = args
                    .get(index + 1)
                    .ok_or("--features requires a comma-separated value")?;
                add_feature_list(&mut features, value)?;
                index += 2;
            }
            _ if argument.starts_with("--features=") => {
                add_feature_list(&mut features, &argument["--features=".len()..])?;
                index += 1;
            }
            other => return Err(format!("unsupported cargo argument `{other}`")),
        }
    }
    Ok((no_default_features, features))
}

fn add_feature_list(target: &mut BTreeSet<Feature>, value: &str) -> Result<(), String> {
    let names: Vec<&str> = value
        .split(',')
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .collect();
    if names.is_empty() {
        return Err("--features must name at least one feature".to_owned());
    }
    for name in names {
        target.insert(Feature::parse(name)?);
    }
    Ok(())
}

/// Resolve a parsed cargo invocation into a configuration. The
/// `--no-default-features` flag is required: leaving defaults on would select
/// the `studio` preset and defeat the minimal comparison.
pub fn resolve_cargo_args(args: &[&str]) -> Result<ResolvedConfig, String> {
    let (no_default_features, features) = parse_cargo_args(args)?;
    if !no_default_features {
        return Err("minimal configurations require --no-default-features".to_owned());
    }
    let list: Vec<Feature> = features.into_iter().collect();
    Ok(resolve_named(None, &list))
}

/// Estimated change in direct dependencies between the full (`studio`) and
/// minimal (`aot-runtime` only) configurations.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DependencyDelta {
    pub full_count: usize,
    pub minimal_count: usize,
    /// Crates present in full but absent in minimal, sorted.
    pub dropped: Vec<String>,
    /// Crates present in both, sorted.
    pub retained: Vec<String>,
}

impl DependencyDelta {
    pub fn dropped_count(&self) -> usize {
        self.dropped.len()
    }

    /// Integer percentage of the full dependency set that the minimal config
    /// avoids (0..=100). Integer arithmetic keeps the pin deterministic.
    pub fn reduction_percent(&self) -> usize {
        (100 * self.dropped_count())
            .checked_div(self.full_count)
            .unwrap_or(0)
    }
}

/// Compare the full preset with the completion-condition minimal config.
pub fn estimate_dependency_delta() -> DependencyDelta {
    let full = resolve_preset(Preset::Studio);
    let minimal = resolve_preset(Preset::Minimal);
    let full_set: BTreeSet<String> = full.dependencies.iter().cloned().collect();
    let minimal_set: BTreeSet<String> = minimal.dependencies.iter().cloned().collect();
    DependencyDelta {
        full_count: full.dependency_count(),
        minimal_count: minimal.dependency_count(),
        dropped: full_set.difference(&minimal_set).cloned().collect(),
        retained: full_set.intersection(&minimal_set).cloned().collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Compile-time include keeps the pin offline and independent of the cwd.
    #[cfg(feature = "compiler")]
    const MANIFEST: &str = include_str!("../../Cargo.toml");

    #[cfg(feature = "compiler")]
    fn declared_features() -> std::collections::BTreeMap<String, Vec<String>> {
        let document: toml_edit::DocumentMut = MANIFEST.parse().expect("Cargo.toml must parse");
        let table = document
            .get("features")
            .and_then(toml_edit::Item::as_table)
            .expect("Cargo.toml must declare [features]");
        table
            .iter()
            .map(|(name, item)| {
                let values = item
                    .as_array()
                    .unwrap_or_else(|| panic!("feature `{name}` must be an array"))
                    .iter()
                    .map(|value| {
                        value
                            .as_str()
                            .unwrap_or_else(|| panic!("feature `{name}` has a non-string member"))
                            .to_owned()
                    })
                    .collect();
                (name.to_owned(), values)
            })
            .collect()
    }

    #[cfg(feature = "compiler")]
    #[test]
    fn manifest_declares_every_flag_preset_and_activations() {
        let declared = declared_features();
        let expected_activations = |feature: Feature| -> Vec<String> {
            match feature {
                Feature::Compiler => vec!["dep:toml_edit".to_owned()],
                Feature::Watch => vec!["dep:notify".to_owned()],
                Feature::Svg => vec!["dep:resvg".to_owned()],
                Feature::Clipboard => vec!["dep:arboard".to_owned()],
                Feature::Tray => vec!["dep:muda".to_owned(), "dep:tray-icon".to_owned()],
                Feature::MotionFx => vec!["ameui-motion/morph-fx".to_owned()],
                Feature::AotRuntime | Feature::Ffi => Vec::new(),
            }
        };
        for feature in ALL_FEATURES {
            assert_eq!(
                declared.get(feature.as_str()),
                Some(&expected_activations(feature)),
                "feature {feature}"
            );
        }
        for preset in ALL_PRESETS {
            assert!(
                declared.contains_key(preset.as_str()),
                "missing preset {preset}"
            );
        }
        assert_eq!(declared.get("default"), Some(&vec!["studio".to_owned()]));
    }

    #[cfg(feature = "compiler")]
    #[test]
    fn manifest_preset_membership_matches_resolver_expansion() {
        let declared = declared_features();
        for preset in ALL_PRESETS {
            let expected: Vec<String> = preset
                .features()
                .iter()
                .map(|feature| feature.as_str().to_owned())
                .collect();
            let actual: Option<Vec<String>> = declared.get(preset.as_str()).cloned();
            assert_eq!(actual.as_ref(), Some(&expected), "preset {preset}");
        }
    }

    #[test]
    fn completion_condition_args_resolve_to_the_minimal_core() {
        let config = resolve_cargo_args(&["--no-default-features", "--features", "aot-runtime"])
            .expect("the completion-condition invocation must resolve");
        assert!(config.buildable);
        assert_eq!(config.name, "custom");
        assert_eq!(config.features, [Feature::AotRuntime].into_iter().collect());
        assert_eq!(
            config.cargo_command(),
            "cargo build --no-default-features --features aot-runtime"
        );
        assert_eq!(config.dependencies, CORE_DEPENDENCIES);
        assert!(!config.has(Feature::Compiler));
        assert!(!config.has(Feature::Watch));
        assert!(!config.has(Feature::Svg));
        assert!(!config.has(Feature::Clipboard));
        assert!(!config.has(Feature::Tray));
        assert!(!config.has(Feature::Ffi));
        assert!(!config.has(Feature::MotionFx));
    }

    #[test]
    fn full_and_minimal_configs_both_compile_and_are_strictly_nested() {
        let minimal = resolve_preset(Preset::Minimal);
        let full = resolve_preset(Preset::Studio);
        assert!(
            minimal.buildable && full.buildable,
            "both configs must be buildable"
        );
        assert!(minimal.features.is_subset(&full.features));
        assert!(minimal.features != full.features);
        assert!(minimal.dependency_count() < full.dependency_count());
        assert!(
            minimal
                .dependencies
                .iter()
                .all(|dep| full.dependencies.contains(dep))
        );
    }

    #[test]
    fn presets_are_strictly_monotonic_in_features_and_dependencies() {
        let small = resolve_preset(Preset::Minimal);
        let medium = resolve_preset(Preset::Desktop);
        let large = resolve_preset(Preset::Studio);
        assert!(small.features.is_subset(&medium.features));
        assert!(medium.features.is_subset(&large.features));
        assert!(small.dependency_count() < medium.dependency_count());
        assert!(medium.dependency_count() < large.dependency_count());
        assert_eq!(medium.features.len(), 6);
        assert_eq!(large.features.len(), ALL_FEATURES.len());
    }

    #[test]
    fn dependency_delta_is_exact_and_discriminating() {
        let delta = estimate_dependency_delta();
        assert_eq!(delta.minimal_count, CORE_DEPENDENCIES.len());
        assert_eq!(delta.full_count, 27);
        assert_eq!(delta.dropped_count(), 13);
        assert_eq!(delta.retained.len(), delta.minimal_count);
        assert_eq!(
            delta.dropped,
            vec![
                "arboard",
                "getrandom",
                "image",
                "js-sys",
                "muda",
                "notify",
                "raw-window-handle",
                "resvg",
                "toml_edit",
                "tray-icon",
                "wasm-bindgen",
                "wasm-bindgen-futures",
                "web-sys",
            ]
        );
        assert!(
            delta.reduction_percent() > 40,
            "minimal must cut a meaningful share"
        );
        assert_eq!(delta, estimate_dependency_delta());
    }

    #[test]
    fn every_feature_contributes_a_distinct_dependency_or_is_the_core() {
        let mut seen = std::collections::BTreeSet::new();
        for feature in ALL_FEATURES {
            for crate_name in feature.dependencies() {
                assert!(
                    !CORE_DEPENDENCIES.contains(crate_name),
                    "{crate_name} is not opt-in"
                );
                assert!(
                    seen.insert(*crate_name),
                    "dependency `{crate_name}` mapped twice"
                );
            }
        }
        assert!(Feature::AotRuntime.dependencies().is_empty());
    }

    #[test]
    fn unknown_and_coreless_configurations_are_rejected() {
        assert!(Feature::parse("compilerx").is_err());
        assert!(Preset::parse("ultra").is_err());
        assert!(
            !resolve_cargo_args(&["--no-default-features", "--features", "watch"])
                .unwrap()
                .buildable
        );
        assert!(!resolve_features(&[Feature::Watch, Feature::Svg]).buildable);
        assert!(
            resolve_features(&[Feature::Watch, Feature::Svg])
                .dependencies
                .is_empty()
        );
        assert!(parse_cargo_args(&["--features", "svg"]).is_ok());
        assert!(resolve_cargo_args(&["--features", "svg"]).is_err());
        assert!(parse_cargo_args(&["--bogus"]).is_err());
        assert!(parse_cargo_args(&["--features", "bogus"]).is_err());
        assert!(parse_cargo_args(&["--features="]).is_err());
    }

    #[test]
    fn comma_and_equals_feature_forms_and_order_are_normalised() {
        let (no_default, features) = parse_cargo_args(&[
            "--features=svg,compiler",
            "--no-default-features",
            "--features",
            "aot-runtime,svg",
        ])
        .unwrap();
        assert!(no_default);
        let expected: BTreeSet<Feature> = [Feature::AotRuntime, Feature::Compiler, Feature::Svg]
            .into_iter()
            .collect();
        assert_eq!(expected, features);
        let config = resolve_cargo_args(&[
            "--no-default-features",
            "--features",
            "motion-fx,aot-runtime,svg",
        ])
        .unwrap();
        assert_eq!(
            config.cargo_args[2], "aot-runtime,svg,motion-fx",
            "features are emitted in canonical enum order"
        );
    }

    #[test]
    fn host_facing_names_round_trip() {
        for feature in ALL_FEATURES {
            assert_eq!(Feature::parse(feature.as_str()), Ok(feature));
            assert_eq!(feature.as_str().parse::<Feature>(), Ok(feature));
            assert_eq!(feature.to_string(), feature.as_str());
        }
        for preset in ALL_PRESETS {
            assert_eq!(Preset::parse(preset.as_str()), Ok(preset));
            assert_eq!(preset.as_str().parse::<Preset>(), Ok(preset));
            assert_eq!(preset.to_string(), preset.as_str());
        }
    }
}
