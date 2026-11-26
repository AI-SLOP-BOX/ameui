//! REQ-556: unified OS feature-support scope, differences and safe fallbacks.
//!
//! OS backends expose overlapping but not identical features: a native menu
//! exists on macOS/Windows but not on a bare Linux desktop, a tray icon may or
//! may not be updatable at runtime, and custom-URL registration differs per
//! host. Callers should not have to discover that gap by hitting a panic or by
//! silently getting a no-op that looks like success.
//!
//! This module is the pure, allocation-light decision core:
//!
//! * [`OsKind`] / [`Capability`] — the host family and the OS-facing feature.
//! * [`FeatureMatrix`] — the per-OS support table ([`FeatureMatrix::canonical`]
//!   is the shipped one; hosts may override entries for their own build).
//! * [`support`] / [`fallback_for`] — one-shot queries against that table.
//! * [`diagnose_gaps`] — all missing required features in canonical order, each
//!   [`Gap`] carrying the stable feature name and the fallback to use.
//! * [`resolve_with_state`] — resolves one feature while returning an equal
//!   [`SessionState`] snapshot, so an unsupported OS path can never panic,
//!   clear pending work or release a host handle while falling back.
//!
//! HONEST SCOPE / RESIDUAL: this is a declaration + decision model, not the
//! live OS integration. No real menu, tray, URL-scheme registration,
//! clipboard or hotkey API is called here; hosts feed their OS identity and
//! state in and act on the returned [`Fallback`]. The protocol-level
//! [`crate::host_contract::Capability`] deliberately describes wire flags
//! (bindings v3 .. docking v10) and has no OS-feature variants, so this module
//! defines its own [`Capability`] in the same `ALL`/`as_str` style instead of
//! overloading protocol capabilities with meanings they do not have. Wiring
//! real OS verification and the running host remains platform/CI work.

use std::{fmt, sync::Arc};

/// Host family whose OS-feature support this matrix describes.
///
/// `Other` is deliberately a valid, fully-unsupported host: an unknown backend
/// must report gaps and fall back, never be assumed to support a feature.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum OsKind {
    MacOS,
    Windows,
    Linux,
    /// Browser/wasm host: no native menus, tray or URL-scheme registration.
    Web,
    Other,
}

impl OsKind {
    /// Every host family in canonical (matrix-index) order.
    pub const ALL: [Self; 5] = [
        Self::MacOS,
        Self::Windows,
        Self::Linux,
        Self::Web,
        Self::Other,
    ];

    /// Stable wire/diagnostic name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::MacOS => "macos",
            Self::Windows => "windows",
            Self::Linux => "linux",
            Self::Web => "web",
            Self::Other => "other",
        }
    }

    /// Index into a [`FeatureMatrix`] row.
    pub const fn index(self) -> usize {
        match self {
            Self::MacOS => 0,
            Self::Windows => 1,
            Self::Linux => 2,
            Self::Web => 3,
            Self::Other => 4,
        }
    }

    /// Parse a stable name. Unknown names are rejected, never guessed at.
    pub fn parse(value: &str) -> Option<Self> {
        let trimmed = value.trim().to_ascii_lowercase();
        Self::ALL.into_iter().find(|os| os.as_str() == trimmed)
    }
}

impl fmt::Display for OsKind {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// One OS-facing feature whose availability varies by host.
///
/// This is the OS-feature counterpart of [`crate::host_contract::Capability`]
/// (which only covers protocol flags). `ALL` is in a fixed order so every
/// diagnostic list is deterministic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Capability {
    /// Native application menu bar. Unsupported on Linux/Web: use an in-app
    /// menu instead of failing or showing an empty placeholder.
    NativeMenu,
    /// Tray icon/tooltip/items that can be updated while the app runs.
    DynamicTray,
    /// Custom URL-scheme registration + forwarding to the running instance.
    DeepLinks,
    /// Clipboard payload that carries HTML alongside plain text.
    ClipboardHtml,
    /// Process-wide hotkey registration.
    GlobalHotkey,
}

impl Capability {
    /// Every OS feature in canonical diagnostic order.
    pub const ALL: [Self; 5] = [
        Self::NativeMenu,
        Self::DynamicTray,
        Self::DeepLinks,
        Self::ClipboardHtml,
        Self::GlobalHotkey,
    ];

    /// Stable wire/diagnostic name (the "missing feature name" in a gap).
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::NativeMenu => "native-menu",
            Self::DynamicTray => "dynamic-tray",
            Self::DeepLinks => "deep-links",
            Self::ClipboardHtml => "clipboard-html",
            Self::GlobalHotkey => "global-hotkey",
        }
    }

    /// The single-bit set for this feature.
    pub const fn flag(self) -> CapabilitySet {
        CapabilitySet(self.bit())
    }

    const fn bit(self) -> u16 {
        match self {
            Self::NativeMenu => 1 << 0,
            Self::DynamicTray => 1 << 1,
            Self::DeepLinks => 1 << 2,
            Self::ClipboardHtml => 1 << 3,
            Self::GlobalHotkey => 1 << 4,
        }
    }
}

impl fmt::Display for Capability {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

const ALL_CAPABILITY_BITS: u16 = Capability::NativeMenu.bit()
    | Capability::DynamicTray.bit()
    | Capability::DeepLinks.bit()
    | Capability::ClipboardHtml.bit()
    | Capability::GlobalHotkey.bit();
const OS_COUNT: usize = 5;

/// Allocation-free set of OS-feature capabilities.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct CapabilitySet(u16);

impl CapabilitySet {
    /// No features.
    pub const fn empty() -> Self {
        Self(0)
    }

    /// Every feature defined by this runtime.
    pub const fn all() -> Self {
        Self(ALL_CAPABILITY_BITS)
    }

    /// Build a set from a list of features (duplicates collapse).
    pub fn from_flags(flags: &[Capability]) -> Self {
        flags
            .iter()
            .copied()
            .fold(Self::empty(), |set, cap| set.with(cap.flag()))
    }

    /// Raw bitmask, for serialisation into a host capability record.
    pub const fn bits(self) -> u16 {
        self.0
    }

    /// Whether every bit of `flag` is present.
    pub const fn contains(self, flag: Self) -> bool {
        self.0 & flag.0 == flag.0
    }

    /// Whether one feature is present.
    pub const fn contains_cap(self, cap: Capability) -> bool {
        self.contains(cap.flag())
    }

    /// Add a feature (idempotent).
    pub const fn with(mut self, flag: Self) -> Self {
        self.0 |= flag.0;
        self
    }

    /// Remove a feature (idempotent).
    pub const fn without(mut self, flag: Self) -> Self {
        self.0 &= !flag.0;
        self
    }

    /// Features in canonical order.
    pub fn to_vec(self) -> Vec<Capability> {
        Capability::ALL
            .into_iter()
            .filter(|cap| self.contains_cap(*cap))
            .collect()
    }
}

/// The per-OS support table. One [`CapabilitySet`] row per [`OsKind`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FeatureMatrix {
    by_os: [CapabilitySet; OS_COUNT],
}

impl Default for FeatureMatrix {
    fn default() -> Self {
        Self::canonical()
    }
}

impl FeatureMatrix {
    /// Shipped support table.
    ///
    /// * macOS / Windows: all desktop features.
    /// * Linux: dynamic tray (status-notifier), deep links, HTML clipboard and
    ///   hotkeys, but **no native menu** — a desktop-environment gap that must
    ///   be diagnosed and served by an in-app menu.
    /// * Web: HTML clipboard only; no native shell features.
    /// * Other: nothing is assumed to work.
    pub const fn canonical() -> Self {
        Self {
            by_os: [
                CapabilitySet::all(),
                CapabilitySet::all(),
                CapabilitySet(
                    Capability::DynamicTray.bit()
                        | Capability::DeepLinks.bit()
                        | Capability::ClipboardHtml.bit()
                        | Capability::GlobalHotkey.bit(),
                ),
                CapabilitySet(Capability::ClipboardHtml.bit()),
                CapabilitySet::empty(),
            ],
        }
    }

    /// Features supported on `os`.
    pub const fn supported(self, os: OsKind) -> CapabilitySet {
        self.by_os[os.index()]
    }

    /// Whether `os` supports `capability`.
    pub const fn supports(self, os: OsKind, capability: Capability) -> bool {
        self.supported(os).contains_cap(capability)
    }

    /// Override: declare one extra supported feature for `os`.
    pub fn with(mut self, os: OsKind, capability: Capability) -> Self {
        let index = os.index();
        self.by_os[index] = self.by_os[index].with(capability.flag());
        self
    }

    /// Override: declare one feature unsupported on `os`.
    pub fn without(mut self, os: OsKind, capability: Capability) -> Self {
        let index = os.index();
        self.by_os[index] = self.by_os[index].without(capability.flag());
        self
    }
}

/// The behaviour used when a feature is unavailable.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fallback {
    /// Render the menu inside the app instead of the native menu bar.
    InAppMenu,
    /// Show the tray state as an in-app status badge / notification.
    InAppStatus,
    /// Carry the deep link as a URL parameter on the launched document.
    UrlParameter,
    /// Offer plain-text clipboard instead of an empty/silent HTML success.
    PlainTextClipboard,
    /// Use an in-app accelerator while the process-wide hotkey is missing.
    InAppAccelerator,
}

impl Fallback {
    /// Stable diagnostic name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::InAppMenu => "in-app-menu",
            Self::InAppStatus => "in-app-status",
            Self::UrlParameter => "url-parameter",
            Self::PlainTextClipboard => "plain-text-clipboard",
            Self::InAppAccelerator => "in-app-accelerator",
        }
    }
}

impl fmt::Display for Fallback {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Whether the shipped matrix supports `capability` on `os`.
pub fn support(os: OsKind, capability: Capability) -> bool {
    FeatureMatrix::canonical().supports(os, capability)
}

/// The fallback a host should use for `capability` on `os`.
///
/// Returns `None` when the feature is natively supported: a fallback must
/// never be reported as "in use" for a working path.
pub fn fallback_for(os: OsKind, capability: Capability) -> Option<Fallback> {
    if support(os, capability) {
        None
    } else {
        Some(fallback_for_unsupported(capability))
    }
}

/// The substitute to use when a feature is unavailable. Total over all
/// capabilities, so a diagnostic path never has to panic to obtain one.
fn fallback_for_unsupported(capability: Capability) -> Fallback {
    match capability {
        Capability::NativeMenu => Fallback::InAppMenu,
        Capability::DynamicTray => Fallback::InAppStatus,
        Capability::DeepLinks => Fallback::UrlParameter,
        Capability::ClipboardHtml => Fallback::PlainTextClipboard,
        Capability::GlobalHotkey => Fallback::InAppAccelerator,
    }
}

/// One required-but-unsupported feature, with the name to report and the
/// fallback to apply.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gap {
    pub os: OsKind,
    pub capability: Capability,
    pub fallback: Fallback,
}

impl Gap {
    /// The missing feature's stable name (e.g. `native-menu`).
    pub fn feature(&self) -> &'static str {
        self.capability.as_str()
    }

    /// Actionable diagnostic naming the host, the missing feature and the
    /// fallback that will serve it.
    pub fn message(&self) -> String {
        format!(
            "{}: capability `{}` is unsupported; fallback: {}",
            self.os,
            self.feature(),
            self.fallback
        )
    }
}

impl fmt::Display for Gap {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.message())
    }
}

/// All gaps for `required` on `os`, in canonical [`Capability::ALL`] order.
///
/// Duplicates in `required` collapse; supported features produce no gap.
pub fn diagnose_gaps<R: AsRef<[Capability]>>(required: R, os: OsKind) -> Vec<Gap> {
    let required = required.as_ref();
    Capability::ALL
        .into_iter()
        .filter(|cap| required.contains(cap) && !support(os, *cap))
        .map(|cap| Gap {
            os,
            capability: cap,
            fallback: fallback_for_unsupported(cap),
        })
        .collect()
}

/// Minimal host state a fallback must preserve.
///
/// `token` stands in for an opaque host handle; its strong count proves a
/// fallback did not silently release state the app still owns.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SessionState {
    /// Current route / window identity (e.g. the deep-link target).
    pub route: String,
    /// Pending payloads that must survive an unsupported-OS fallback.
    pub pending: Vec<String>,
    token: Arc<()>,
}

impl SessionState {
    pub fn new(route: impl Into<String>, pending: impl Into<Vec<String>>) -> Self {
        Self {
            route: route.into(),
            pending: pending.into(),
            token: Arc::new(()),
        }
    }

    /// Attach a shared handle token, so tests/hosts can observe liveness.
    pub fn with_token(mut self, token: Arc<()>) -> Self {
        self.token = token;
        self
    }

    /// How many owners currently hold the host handle.
    pub fn token_strong_count(&self) -> usize {
        Arc::strong_count(&self.token)
    }
}

/// Outcome of resolving one feature on one host.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Resolution {
    pub os: OsKind,
    pub capability: Capability,
    pub supported: bool,
    pub fallback: Option<Fallback>,
    /// Snapshot equal to the input state; never cleared by a fallback.
    pub state: SessionState,
}

impl Resolution {
    /// The diagnostic gap if this resolution is a fallback path.
    pub fn gap(&self) -> Option<Gap> {
        if self.supported {
            None
        } else {
            Some(Gap {
                os: self.os,
                capability: self.capability,
                fallback: fallback_for_unsupported(self.capability),
            })
        }
    }
}

/// Resolve a feature for `os` without consuming or mutating host state.
///
/// The returned snapshot equals the input, so pending deep links, menu
/// selections and host handles all survive an unsupported-OS path unchanged.
pub fn resolve_with_state(os: OsKind, capability: Capability, state: &SessionState) -> Resolution {
    let supported = support(os, capability);
    Resolution {
        os,
        capability,
        supported,
        fallback: fallback_for(os, capability),
        state: state.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn linux_native_menu_gap_names_the_missing_feature() {
        assert!(!support(OsKind::Linux, Capability::NativeMenu));
        assert_eq!(support(OsKind::MacOS, Capability::NativeMenu), true);
        assert_eq!(support(OsKind::Windows, Capability::NativeMenu), true);

        // Dynamic tray IS supported on Linux, so it must not appear as a gap.
        let gaps = diagnose_gaps(
            &[Capability::DynamicTray, Capability::NativeMenu],
            OsKind::Linux,
        );
        assert_eq!(gaps.len(), 1, "{gaps:?}");
        let gap = &gaps[0];
        assert_eq!(gap.os, OsKind::Linux);
        assert_eq!(gap.capability, Capability::NativeMenu);
        assert_eq!(gap.feature(), "native-menu");
        assert_eq!(gap.fallback, Fallback::InAppMenu);
        let message = gap.message();
        assert!(message.contains("native-menu"), "{message}");
        assert!(message.contains("linux"), "{message}");
        assert!(message.contains("in-app-menu"), "{message}");
        assert_eq!(gap.to_string(), message);
    }

    #[test]
    fn dynamic_tray_support_is_declared_per_os_and_falls_back_on_web() {
        for os in [OsKind::MacOS, OsKind::Windows, OsKind::Linux] {
            assert!(support(os, Capability::DynamicTray), "{os}");
            assert_eq!(fallback_for(os, Capability::DynamicTray), None, "{os}");
            // A supported feature must never be diagnosed as a gap.
            assert!(
                diagnose_gaps(&[Capability::DynamicTray], os).is_empty(),
                "{os}"
            );
        }
        assert!(!support(OsKind::Web, Capability::DynamicTray));
        let gaps = diagnose_gaps(&[Capability::DynamicTray], OsKind::Web);
        assert_eq!(gaps.len(), 1);
        assert_eq!(gaps[0].fallback, Fallback::InAppStatus);
        assert!(gaps[0].message().contains("dynamic-tray"));
    }

    #[test]
    fn deep_link_fallback_preserves_state_and_never_panics() {
        for os in [OsKind::MacOS, OsKind::Windows, OsKind::Linux] {
            assert!(support(os, Capability::DeepLinks), "{os}");
        }
        assert!(!support(OsKind::Web, Capability::DeepLinks));
        assert_eq!(
            fallback_for(OsKind::Web, Capability::DeepLinks),
            Some(Fallback::UrlParameter)
        );
        let gaps = diagnose_gaps(&[Capability::DeepLinks], OsKind::Web);
        assert_eq!(gaps.len(), 1);
        assert!(gaps[0].message().contains("deep-links"));

        // A host handle and pending payload must survive the fallback path.
        let handle = Arc::new(());
        let state = SessionState::new("account", vec!["oauth-token".to_owned()])
            .with_token(Arc::clone(&handle));
        assert_eq!(state.token_strong_count(), 2);

        let resolution = resolve_with_state(OsKind::Web, Capability::DeepLinks, &state);
        assert!(!resolution.supported);
        assert_eq!(resolution.fallback, Some(Fallback::UrlParameter));
        assert_eq!(resolution.state, state);
        assert_eq!(resolution.state.route, "account");
        assert_eq!(resolution.state.pending, vec!["oauth-token".to_owned()]);
        assert_eq!(resolution.state.token_strong_count(), 3);
        let gap = resolution.gap().expect("unsupported path reports a gap");
        assert_eq!(gap.feature(), "deep-links");
        assert!(gap.message().contains("url-parameter"));

        drop(resolution);
        assert_eq!(state.token_strong_count(), 2);
        drop(state);
        assert_eq!(
            Arc::strong_count(&handle),
            1,
            "fallback dropped a host handle"
        );
    }

    #[test]
    fn every_os_capability_pair_resolves_without_panicking_or_losing_state() {
        let state = SessionState::new("root", vec!["a".to_owned(), "b".to_owned()]);
        for os in OsKind::ALL {
            for capability in Capability::ALL {
                let resolution = resolve_with_state(os, capability, &state);
                assert_eq!(
                    resolution.supported,
                    support(os, capability),
                    "{os}/{capability}"
                );
                assert_eq!(
                    resolution.fallback.is_some(),
                    !resolution.supported,
                    "{os}/{capability}"
                );
                assert_eq!(resolution.state, state, "{os}/{capability}");
                assert_eq!(resolution.gap().is_some(), !resolution.supported);
            }
        }
    }

    #[test]
    fn feature_matrix_overrides_are_local_to_one_os() {
        let matrix = FeatureMatrix::canonical().without(OsKind::Linux, Capability::DynamicTray);
        assert!(!matrix.supports(OsKind::Linux, Capability::DynamicTray));
        // The shipped table is untouched by an override.
        assert!(support(OsKind::Linux, Capability::DynamicTray));
        assert!(matrix.supports(OsKind::Windows, Capability::DynamicTray));

        let restored = matrix.with(OsKind::Linux, Capability::DynamicTray);
        assert!(restored.supports(OsKind::Linux, Capability::DynamicTray));
        assert!(!matrix.supports(OsKind::Linux, Capability::DynamicTray));

        let unusual = matrix.with(OsKind::Linux, Capability::NativeMenu);
        assert!(unusual.supports(OsKind::Linux, Capability::NativeMenu));
        assert!(!matrix.supports(OsKind::Linux, Capability::NativeMenu));
        assert_eq!(FeatureMatrix::default(), FeatureMatrix::canonical());
    }

    #[test]
    fn diagnose_gaps_is_deterministic_deduplicated_and_canonical_ordered() {
        assert!(diagnose_gaps(&[], OsKind::Other).is_empty());
        assert!(diagnose_gaps(&[Capability::NativeMenu], OsKind::Windows).is_empty());

        let required = [
            Capability::GlobalHotkey,
            Capability::NativeMenu,
            Capability::DeepLinks,
            Capability::NativeMenu,
        ];
        let gaps = diagnose_gaps(&required, OsKind::Other);
        assert_eq!(
            gaps.iter().map(|gap| gap.capability).collect::<Vec<_>>(),
            vec![
                Capability::NativeMenu,
                Capability::DeepLinks,
                Capability::GlobalHotkey,
            ]
        );
        assert_eq!(gaps, diagnose_gaps(&required, OsKind::Other));
        for gap in &gaps {
            assert_eq!(gap.fallback, fallback_for(gap.os, gap.capability).unwrap());
            assert!(gap.message().contains(gap.feature()));
        }
    }

    #[test]
    fn capability_sets_and_stable_names_roundtrip() {
        assert_eq!(CapabilitySet::empty().to_vec(), Vec::new());
        assert_eq!(CapabilitySet::all().to_vec(), Capability::ALL.to_vec());
        let set = CapabilitySet::from_flags(&[
            Capability::NativeMenu,
            Capability::NativeMenu,
            Capability::DeepLinks,
        ]);
        assert_eq!(
            set.to_vec(),
            vec![Capability::NativeMenu, Capability::DeepLinks]
        );
        assert!(set.contains_cap(Capability::NativeMenu));
        assert!(!set.contains_cap(Capability::DynamicTray));
        assert_eq!(
            set.without(Capability::NativeMenu.flag()).to_vec(),
            vec![Capability::DeepLinks]
        );

        for capability in Capability::ALL {
            assert_eq!(capability.flag().bits().count_ones(), 1);
            assert_eq!(capability.to_string(), capability.as_str());
            for os in OsKind::ALL {
                assert_eq!(os.to_string(), os.as_str());
                assert_eq!(OsKind::parse(os.as_str()), Some(os));
            }
        }
        assert!(OsKind::parse(" LINUX ").is_some());
        assert!(OsKind::parse("solaris").is_none());
        for fallback in [
            Fallback::InAppMenu,
            Fallback::InAppStatus,
            Fallback::UrlParameter,
            Fallback::PlainTextClipboard,
            Fallback::InAppAccelerator,
        ] {
            assert!(!fallback.as_str().is_empty());
            assert_eq!(fallback.to_string(), fallback.as_str());
        }
    }
}
