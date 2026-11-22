//! REQ-219〜230: pure host-contract / version-negotiation model.
//!
//! External hosts (JSON Lines clients and the wasm browser runner) and the
//! runtime must agree on a protocol version and on capability flags before
//! exchanging GUI messages. [`negotiate`] takes what a host *offers* and what
//! the application *requires*, returning a [`Negotiated`] agreement or a
//! [`ContractError`] with an explicit reason. Pure: no I/O, clock, OS, widgets
//! or views, so success / rejection / forward / backward compatibility are
//! pinned with cheap deterministic tests.
//!
//! Flags mirror the real schema steps (v3 baseline -> v10 docking).
//!
//! HONEST SCOPE / RESIDUAL: this is a contract model, not the live JSON Lines
//! handshake; the runtime still advertises `crate::event::HOST_PROTOCOL_VERSION`
//! and no host sends a [`HostContract`] before `ready` here. Wiring this into
//! the running process and OS-real host verification (tray, windows, drag &
//! drop, clipboard) remain follow-up work owned by centralized CI / platform
//! owners. This module only guarantees the pure decision is correct.

/// Oldest host protocol version this runtime can talk to.
pub const MIN_SUPPORTED_VERSION: u16 = 3;

/// Newest host protocol version this runtime understands. Hosts above this
/// ceiling are rejected with [`ContractError::VersionTooNew`] instead of being
/// guessed at, which is the forward-compatibility boundary.
pub const MAX_SUPPORTED_VERSION: u16 = 10;

/// Version this runtime emits by default. It sits inside the supported window;
/// a host speaking a newer version up to [`MAX_SUPPORTED_VERSION`] is still
/// understood and the agreement uses the host's version.
pub const NATIVE_VERSION: u16 = 9;

// --- Capabilities ---

const BIT_BINDINGS: u32 = 1 << 0;
const BIT_THEMES: u32 = 1 << 1;
const BIT_ASSETS: u32 = 1 << 2;
const BIT_STRUCTURED_ACTIONS: u32 = 1 << 3;
const BIT_FILE_DRAG_DROP: u32 = 1 << 4;
const BIT_TOUCH: u32 = 1 << 5;
const BIT_APP_LIFECYCLE: u32 = 1 << 6;
const BIT_GESTURES: u32 = 1 << 7;
const BIT_DOCKING: u32 = 1 << 8;

/// One negotiable host capability.
///
/// `ALL` is in ascending `since_version()` order, which makes every diagnostic
/// (missing lists, "introduced in vN" reasons) deterministic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Capability {
    /// `set_binding` / `binding_updated` (baseline).
    Bindings,
    /// `set_theme` (baseline).
    Themes,
    /// `asset_requested` / `asset_response` (baseline).
    Assets,
    /// Payload-carrying `action_invoked` records.
    StructuredActions,
    /// `file_drag_entered` / `file_drag_exited` / `file_dropped`.
    FileDragDrop,
    /// `touch` events.
    Touch,
    /// `app_suspended` / `app_resumed`.
    AppLifecycle,
    /// `pinch` / `pan` / `rotate` events.
    Gestures,
    /// Four-edge docking drop positions.
    Docking,
}

impl Capability {
    /// Every capability in canonical (introduction-version) order.
    pub const ALL: [Self; 9] = [
        Self::Bindings,
        Self::Themes,
        Self::Assets,
        Self::StructuredActions,
        Self::FileDragDrop,
        Self::Touch,
        Self::AppLifecycle,
        Self::Gestures,
        Self::Docking,
    ];

    /// Stable wire-name used in error reasons and diagnostics.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Bindings => "bindings",
            Self::Themes => "themes",
            Self::Assets => "assets",
            Self::StructuredActions => "structured-actions",
            Self::FileDragDrop => "file-drag-drop",
            Self::Touch => "touch",
            Self::AppLifecycle => "app-lifecycle",
            Self::Gestures => "gestures",
            Self::Docking => "docking",
        }
    }

    /// First protocol version that defines this capability.
    pub const fn since_version(self) -> u16 {
        match self {
            Self::Bindings | Self::Themes | Self::Assets => 3,
            Self::StructuredActions => 4,
            Self::FileDragDrop => 5,
            Self::Touch | Self::AppLifecycle => 6,
            Self::Gestures => 7,
            Self::Docking => 10,
        }
    }

    /// Parse a wire name. Unknown names are rejected, never silently dropped.
    pub fn parse(value: &str) -> Option<Self> {
        let trimmed = value.trim();
        Self::ALL.into_iter().find(|cap| cap.as_str() == trimmed)
    }

    /// The single-bit flag for this capability.
    pub const fn flag(self) -> HostCapabilities {
        HostCapabilities(self.bit())
    }

    const fn bit(self) -> u32 {
        match self {
            Self::Bindings => BIT_BINDINGS,
            Self::Themes => BIT_THEMES,
            Self::Assets => BIT_ASSETS,
            Self::StructuredActions => BIT_STRUCTURED_ACTIONS,
            Self::FileDragDrop => BIT_FILE_DRAG_DROP,
            Self::Touch => BIT_TOUCH,
            Self::AppLifecycle => BIT_APP_LIFECYCLE,
            Self::Gestures => BIT_GESTURES,
            Self::Docking => BIT_DOCKING,
        }
    }
}

impl std::fmt::Display for Capability {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A compact, allocation-free set of [`Capability`] flags.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Hash)]
pub struct HostCapabilities(u32);

impl HostCapabilities {
    pub const BINDINGS: Self = Self(BIT_BINDINGS);
    pub const THEMES: Self = Self(BIT_THEMES);
    pub const ASSETS: Self = Self(BIT_ASSETS);
    pub const STRUCTURED_ACTIONS: Self = Self(BIT_STRUCTURED_ACTIONS);
    pub const FILE_DRAG_DROP: Self = Self(BIT_FILE_DRAG_DROP);
    pub const TOUCH: Self = Self(BIT_TOUCH);
    pub const APP_LIFECYCLE: Self = Self(BIT_APP_LIFECYCLE);
    pub const GESTURES: Self = Self(BIT_GESTURES);
    pub const DOCKING: Self = Self(BIT_DOCKING);

    /// Union of every currently defined flag.
    pub const ALL_BITS: u32 = BIT_BINDINGS
        | BIT_THEMES
        | BIT_ASSETS
        | BIT_STRUCTURED_ACTIONS
        | BIT_FILE_DRAG_DROP
        | BIT_TOUCH
        | BIT_APP_LIFECYCLE
        | BIT_GESTURES
        | BIT_DOCKING;

    /// No capabilities.
    pub const fn empty() -> Self {
        Self(0)
    }

    /// Every capability defined by this runtime.
    pub const fn all() -> Self {
        Self(Self::ALL_BITS)
    }

    /// The three v3 baseline capabilities.
    pub const fn baseline() -> Self {
        Self(BIT_BINDINGS | BIT_THEMES | BIT_ASSETS)
    }

    /// All capabilities introduced at or before `version`.
    ///
    /// This is the natural set for a host that simply "speaks protocol vN": it
    /// cannot legitimately advertise a flag from a newer version.
    pub fn through_version(version: u16) -> Self {
        Capability::ALL
            .into_iter()
            .filter(|cap| cap.since_version() <= version)
            .fold(Self::empty(), |set, cap| set.with(cap.flag()))
    }

    /// Build a set from a list of capabilities.
    pub fn from_flags(flags: &[Capability]) -> Self {
        flags
            .iter()
            .copied()
            .fold(Self::empty(), |set, cap| set.with(cap.flag()))
    }

    /// Decode a bitmask, rejecting unknown bits instead of ignoring them.
    pub const fn from_bits(bits: u32) -> Option<Self> {
        if bits & !Self::ALL_BITS == 0 {
            Some(Self(bits))
        } else {
            None
        }
    }

    /// Raw bitmask, useful for serialisation into a host contract record.
    pub const fn bits(self) -> u32 {
        self.0
    }

    /// Whether `flag` is present.
    pub const fn contains(self, flag: Self) -> bool {
        self.0 & flag.0 == flag.0
    }

    /// Add a capability (idempotent).
    pub const fn with(mut self, flag: Self) -> Self {
        self.0 |= flag.0;
        self
    }

    /// Remove a capability (idempotent).
    pub const fn without(mut self, flag: Self) -> Self {
        self.0 &= !flag.0;
        self
    }

    /// Capabilities in `self` that are absent from `other`, in canonical order.
    pub fn missing_from(self, other: Self) -> Vec<Capability> {
        Capability::ALL
            .into_iter()
            .filter(|cap| self.contains(cap.flag()) && !other.contains(cap.flag()))
            .collect()
    }

    /// First capability in `self` that cannot exist at `version`, if any.
    pub fn first_inconsistent_with(self, version: u16) -> Option<(Capability, u16)> {
        Capability::ALL.into_iter().find_map(|cap| {
            (self.contains(cap.flag()) && cap.since_version() > version)
                .then(|| (cap, cap.since_version()))
        })
    }

    /// Highest minimum version implied by the required capability set.
    ///
    /// Returns the effective floor and the capability that raised it, if any.
    /// A requirement of "v3 + gestures" therefore really means "v7 + gestures".
    pub fn effective_min_version(self, declared: u16) -> (u16, Option<Capability>) {
        let mut floor = declared;
        let mut raised_by = None;
        for cap in Capability::ALL {
            if self.contains(cap.flag()) && cap.since_version() > floor {
                floor = cap.since_version();
                raised_by = Some(cap);
            }
        }
        (floor, raised_by)
    }

    /// Capabilities as a canonical ordered slice.
    pub fn to_vec(self) -> Vec<Capability> {
        Capability::ALL
            .into_iter()
            .filter(|cap| self.contains(cap.flag()))
            .collect()
    }
}

// --- Contracts and negotiation ---

/// One side's view of the contract.
///
/// The same type is used for both halves of the handshake: as an *offer* from
/// the host (`version` is the version it speaks, `capabilities` are what it
/// supports) and as a *requirement* from the application (`version` is the
/// minimum acceptable version, `capabilities` are mandatory flags).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct HostContract {
    pub version: u16,
    pub capabilities: HostCapabilities,
}

impl HostContract {
    pub const fn new(version: u16, capabilities: HostCapabilities) -> Self {
        Self {
            version,
            capabilities,
        }
    }

    /// Contract advertised by a host.
    pub const fn offer(version: u16, capabilities: HostCapabilities) -> Self {
        Self::new(version, capabilities)
    }

    /// Contract demanded by the application.
    pub const fn require(version: u16, capabilities: HostCapabilities) -> Self {
        Self::new(version, capabilities)
    }

    /// A host speaking exactly `version` with all of its era's capabilities.
    pub fn host_at(version: u16) -> Self {
        Self::offer(version, HostCapabilities::through_version(version))
    }

    /// The default requirement: v3 and the baseline capabilities.
    pub fn baseline_requirement() -> Self {
        Self::require(MIN_SUPPORTED_VERSION, HostCapabilities::baseline())
    }
}

/// A successful agreement.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Negotiated {
    /// Protocol version both sides will use (the host's version, which is
    /// guaranteed to be at least the effective required floor).
    pub version: u16,
    /// Capabilities the host advertised and the runtime may use.
    pub available: HostCapabilities,
    /// Capabilities the application declared mandatory.
    pub required: HostCapabilities,
}

impl Negotiated {
    /// Whether the host can service `cap`.
    pub fn supports(&self, cap: Capability) -> bool {
        self.available.contains(cap.flag())
    }

    /// Whether the application demanded `cap`.
    pub fn requires(&self, cap: Capability) -> bool {
        self.required.contains(cap.flag())
    }

    /// Short deterministic summary for logs and diagnostics.
    pub fn summary(&self) -> String {
        format!(
            "protocol v{} ({} available / {} required capabilities)",
            self.version,
            self.available.to_vec().len(),
            self.required.to_vec().len()
        )
    }
}

/// Why a negotiation failed. Every variant carries the values needed for an
/// actionable message; [`ContractError::reason`] renders them consistently.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ContractError {
    /// The host speaks a version older than this runtime supports at all.
    BelowRuntimeFloor { host: u16, min: u16 },
    /// The host is older than the application's (possibly capability-raised)
    /// minimum.
    VersionTooOld {
        host: u16,
        required_min: u16,
        raised_by: Option<Capability>,
    },
    /// The host speaks a version newer than this runtime understands.
    VersionTooNew { host: u16, max: u16 },
    /// The application demanded an impossible minimum version.
    RequirementOutOfRange { min: u16 },
    /// The host lacks one or more mandatory capabilities, in canonical order.
    MissingCapabilities { missing: Vec<Capability> },
    /// The host advertises a capability that did not exist at its version.
    HostAdvertisesFutureCapability {
        capability: Capability,
        host_version: u16,
        since: u16,
    },
}

impl ContractError {
    /// Stable human-readable reason, including the relevant versions/names.
    pub fn reason(&self) -> String {
        match self {
            Self::BelowRuntimeFloor { host, min } => {
                format!("host protocol v{host} is below the runtime-supported minimum v{min}")
            }
            Self::VersionTooOld {
                host,
                required_min,
                raised_by,
            } => {
                let base = format!(
                    "host protocol v{host} is older than the required minimum v{required_min}"
                );
                match raised_by {
                    Some(cap) => format!("{base} (raised by capability `{cap}`)"),
                    None => base,
                }
            }
            Self::VersionTooNew { host, max } => {
                format!("host protocol v{host} is newer than the runtime-supported maximum v{max}")
            }
            Self::RequirementOutOfRange { min } => format!(
                "required minimum protocol v{min} is outside the supported window v{MIN_SUPPORTED_VERSION}..={MAX_SUPPORTED_VERSION}"
            ),
            Self::MissingCapabilities { missing } => {
                let names: Vec<&str> = missing.iter().map(|cap| cap.as_str()).collect();
                format!(
                    "host is missing required capabilities: {}",
                    names.join(", ")
                )
            }
            Self::HostAdvertisesFutureCapability {
                capability,
                host_version,
                since,
            } => format!(
                "host protocol v{host_version} cannot advertise `{capability}` (introduced in v{since})"
            ),
        }
    }
}

impl std::fmt::Display for ContractError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.reason())
    }
}

impl std::error::Error for ContractError {}

/// Negotiate an agreement between what a host offers and what the app needs.
///
/// Checks run in a fixed order so a malformed or incompatible host always gets
/// the same, most specific reason:
///
/// 1. the requirement itself must be inside the supported version window;
/// 2. the host version must be at least the runtime floor;
/// 3. the host version must not exceed the runtime ceiling (forward boundary);
/// 4. the host must not advertise capabilities from a future version;
/// 5. the host version must reach the effective required floor, which is
///    raised by any mandatory capability (backward-compatibility guard);
/// 6. every mandatory capability must actually be advertised.
///
/// On success the agreement uses the host's version: an older requirement can
/// be served by a newer host, while a newer requirement rejects an older host.
pub fn negotiate(
    host: &HostContract,
    required: &HostContract,
) -> Result<Negotiated, ContractError> {
    if required.version < MIN_SUPPORTED_VERSION || required.version > MAX_SUPPORTED_VERSION {
        return Err(ContractError::RequirementOutOfRange {
            min: required.version,
        });
    }
    if host.version < MIN_SUPPORTED_VERSION {
        return Err(ContractError::BelowRuntimeFloor {
            host: host.version,
            min: MIN_SUPPORTED_VERSION,
        });
    }
    if host.version > MAX_SUPPORTED_VERSION {
        return Err(ContractError::VersionTooNew {
            host: host.version,
            max: MAX_SUPPORTED_VERSION,
        });
    }
    if let Some((capability, since)) = host.capabilities.first_inconsistent_with(host.version) {
        return Err(ContractError::HostAdvertisesFutureCapability {
            capability,
            host_version: host.version,
            since,
        });
    }
    let (required_min, raised_by) = required
        .capabilities
        .effective_min_version(required.version);
    if host.version < required_min {
        return Err(ContractError::VersionTooOld {
            host: host.version,
            required_min,
            raised_by,
        });
    }
    let missing = required.capabilities.missing_from(host.capabilities);
    if !missing.is_empty() {
        return Err(ContractError::MissingCapabilities { missing });
    }
    Ok(Negotiated {
        version: host.version,
        available: host.capabilities,
        required: required.capabilities,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn empty_requirement() -> HostContract {
        HostContract::require(MIN_SUPPORTED_VERSION, HostCapabilities::empty())
    }

    // --- success pins -------------------------------------------------------

    #[test]
    fn negotiate_accepts_a_baseline_v3_host_with_the_minimal_requirement() {
        let result = negotiate(
            &HostContract::host_at(MIN_SUPPORTED_VERSION),
            &HostContract::baseline_requirement(),
        )
        .expect("a v3 host with baseline capabilities must negotiate");
        assert_eq!(result.version, 3);
        assert_eq!(result.available, HostCapabilities::baseline());
        assert_eq!(result.required, HostCapabilities::baseline());
        assert!(result.supports(Capability::Bindings));
        assert!(result.requires(Capability::Bindings));
        assert!(!result.supports(Capability::Docking));
        assert!(!result.requires(Capability::Docking));
        assert_eq!(
            result.summary(),
            "protocol v3 (3 available / 3 required capabilities)"
        );
    }

    #[test]
    fn negotiate_accepts_every_version_in_the_supported_window() {
        for version in MIN_SUPPORTED_VERSION..=MAX_SUPPORTED_VERSION {
            let result = negotiate(
                &HostContract::host_at(version),
                &HostContract::baseline_requirement(),
            );
            assert!(result.is_ok(), "v{version} was rejected: {result:?}");
            assert_eq!(result.expect("checked above").version, version);
        }
    }

    #[test]
    fn negotiate_accepts_an_empty_requirement_from_any_supported_host() {
        // A host may speak a version without the application needing any flag.
        let result = negotiate(&HostContract::host_at(10), &empty_requirement())
            .expect("no required capability must always succeed");
        assert_eq!(result.version, 10);
        assert_eq!(result.required, HostCapabilities::empty());
        assert!(result.summary().contains("0 required"));
    }

    // --- backward compatibility (older requirement, newer host) ------------

    #[test]
    fn backward_compat_a_v10_host_serves_a_v3_requirement() {
        let result = negotiate(
            &HostContract::host_at(MAX_SUPPORTED_VERSION),
            &HostContract::baseline_requirement(),
        )
        .expect("a newer host must satisfy an older requirement");
        assert_eq!(result.version, 10);
        assert!(result.supports(Capability::Docking));
        assert!(!result.requires(Capability::Docking));
    }

    #[test]
    fn backward_compat_a_capability_raises_the_minimum_version() {
        let requirement = HostContract::require(
            MIN_SUPPORTED_VERSION,
            HostCapabilities::from_flags(&[Capability::Bindings, Capability::Gestures]),
        );
        // v6 host satisfies the declared floor but gestures arrived in v7.
        let too_old = negotiate(&HostContract::host_at(6), &requirement).unwrap_err();
        match &too_old {
            ContractError::VersionTooOld {
                host,
                required_min,
                raised_by,
            } => {
                assert_eq!(*host, 6);
                assert_eq!(*required_min, 7);
                assert_eq!(*raised_by, Some(Capability::Gestures));
            }
            other => panic!("unexpected error: {other:?}"),
        }
        assert!(too_old.reason().contains("gestures"));
        let ok = negotiate(&HostContract::host_at(7), &requirement)
            .expect("v7 introduced gestures and must satisfy the raised floor");
        assert_eq!(ok.version, 7);
        assert!(ok.requires(Capability::Gestures));
    }

    // --- forward compatibility (newer host, runtime ceiling) ----------------

    #[test]
    fn forward_compat_the_newest_supported_host_is_accepted() {
        let result = negotiate(
            &HostContract::host_at(MAX_SUPPORTED_VERSION),
            &HostContract::require(
                MAX_SUPPORTED_VERSION,
                HostCapabilities::from_flags(&[Capability::Docking]),
            ),
        )
        .expect("v10 is the advertised ceiling and must be accepted");
        assert_eq!(result.version, MAX_SUPPORTED_VERSION);
        assert!(result.supports(Capability::Docking));
    }

    #[test]
    fn forward_compat_a_host_beyond_the_ceiling_is_rejected_with_a_clear_reason() {
        let host_version = MAX_SUPPORTED_VERSION + 1;
        let err = negotiate(
            &HostContract::host_at(host_version),
            &HostContract::baseline_requirement(),
        )
        .expect_err("a host beyond the supported ceiling must be rejected");
        match &err {
            ContractError::VersionTooNew { host, max } => {
                assert_eq!(*host, host_version);
                assert_eq!(*max, MAX_SUPPORTED_VERSION);
            }
            other => panic!("unexpected error: {other:?}"),
        }
        assert!(err.reason().contains("11"));
        assert!(err.reason().contains("10"));
    }

    // --- rejection pins -----------------------------------------------------

    #[test]
    fn negotiate_rejects_a_host_below_the_runtime_floor() {
        let err = negotiate(
            &HostContract::host_at(MIN_SUPPORTED_VERSION - 1),
            &empty_requirement(),
        )
        .expect_err("a pre-v3 host must be rejected before any capability check");
        assert!(matches!(
            err,
            ContractError::BelowRuntimeFloor { host: 2, min: 3 }
        ));
    }

    #[test]
    fn negotiate_rejects_an_impossible_requirement_window() {
        let err = negotiate(
            &HostContract::host_at(MAX_SUPPORTED_VERSION),
            &HostContract::require(MAX_SUPPORTED_VERSION + 1, HostCapabilities::empty()),
        )
        .expect_err("a requirement above the ceiling cannot be satisfied");
        assert!(matches!(err, ContractError::RequirementOutOfRange { .. }));
        assert!(err.reason().contains("supported window"));
    }

    #[test]
    fn negotiate_rejects_missing_capabilities_in_canonical_order() {
        let host_caps = HostCapabilities::all()
            .without(Capability::FileDragDrop.flag())
            .without(Capability::Gestures.flag());
        let host = HostContract::offer(MAX_SUPPORTED_VERSION, host_caps);
        let requirement = HostContract::require(
            MIN_SUPPORTED_VERSION,
            HostCapabilities::from_flags(&[
                Capability::Gestures,
                Capability::Bindings,
                Capability::FileDragDrop,
            ]),
        );
        let err = negotiate(&host, &requirement)
            .expect_err("a host missing mandatory flags must be rejected");
        match &err {
            ContractError::MissingCapabilities { missing } => {
                assert_eq!(
                    *missing,
                    vec![Capability::FileDragDrop, Capability::Gestures]
                );
            }
            other => panic!("unexpected error: {other:?}"),
        }
        let reason = err.reason();
        assert!(reason.contains("file-drag-drop"), "{reason}");
        assert!(reason.contains("gestures"), "{reason}");
        assert!(
            reason.find("file-drag-drop").unwrap() < reason.find("gestures").unwrap(),
            "diagnostics must be deterministic: {reason}"
        );
    }

    #[test]
    fn negotiate_rejects_a_host_advertising_a_future_capability() {
        // v9 host carrying the v10 docking flag is a malformed contract, not a
        // version-negotiation success: reject it with the introducing version.
        let host = HostContract::offer(9, HostCapabilities::all());
        let err = negotiate(&host, &HostContract::baseline_requirement())
            .expect_err("a future capability at v9 must be rejected");
        match &err {
            ContractError::HostAdvertisesFutureCapability {
                capability,
                host_version,
                since,
            } => {
                assert_eq!(*capability, Capability::Docking);
                assert_eq!(*host_version, 9);
                assert_eq!(*since, 10);
            }
            other => panic!("unexpected error: {other:?}"),
        }
        assert!(err.reason().contains("introduced in v10"));
    }

    // --- flag helpers -------------------------------------------------------

    #[test]
    fn capability_flags_roundtrip_and_use_stable_names() {
        for cap in Capability::ALL {
            assert_eq!(cap.flag().bits().count_ones(), 1, "{cap}");
            assert_eq!(HostCapabilities::from_flags(&[cap]), cap.flag());
            assert_eq!(Capability::parse(cap.as_str()), Some(cap));
            assert_eq!(cap.to_string(), cap.as_str());
            assert!(cap.since_version() >= MIN_SUPPORTED_VERSION);
            assert!(cap.since_version() <= MAX_SUPPORTED_VERSION);
        }
        assert_eq!(
            HostCapabilities::from_flags(&Capability::ALL),
            HostCapabilities::all()
        );
        assert!(Capability::parse("not-a-capability").is_none());
    }

    #[test]
    fn capability_sets_reject_unknown_bits_and_are_idempotent() {
        assert!(HostCapabilities::from_bits(HostCapabilities::ALL_BITS).is_some());
        assert!(HostCapabilities::from_bits(HostCapabilities::ALL_BITS | (1 << 31)).is_none());
        let none = HostCapabilities::empty();
        let set = none
            .with(Capability::Bindings.flag())
            .with(Capability::Bindings.flag());
        assert_eq!(set, HostCapabilities::BINDINGS);
        assert_eq!(set.without(Capability::Bindings.flag()), none);
        assert_eq!(set.missing_from(none), vec![Capability::Bindings]);
        assert!(set.missing_from(HostCapabilities::all()).is_empty());
    }

    #[test]
    fn through_version_never_advertises_a_future_capability() {
        for version in 0..=u16::MAX {
            let set = HostCapabilities::through_version(version);
            assert!(
                set.first_inconsistent_with(version).is_none(),
                "v{version} advertised a future capability"
            );
        }
        assert_eq!(
            HostCapabilities::through_version(2),
            HostCapabilities::empty()
        );
        assert_eq!(
            HostCapabilities::through_version(3),
            HostCapabilities::baseline()
        );
        assert_eq!(
            HostCapabilities::through_version(10),
            HostCapabilities::all()
        );
    }

    // --- constants and diagnostics -----------------------------------------

    #[test]
    fn protocol_constants_form_a_valid_window() {
        assert!(MIN_SUPPORTED_VERSION <= NATIVE_VERSION);
        assert!(NATIVE_VERSION <= MAX_SUPPORTED_VERSION);
        assert_eq!(MIN_SUPPORTED_VERSION, 3);
        assert_eq!(MAX_SUPPORTED_VERSION, 10);
    }

    #[test]
    fn every_contract_error_has_a_nonempty_stable_reason() {
        let errors = vec![
            ContractError::BelowRuntimeFloor { host: 2, min: 3 },
            ContractError::VersionTooOld {
                host: 5,
                required_min: 7,
                raised_by: Some(Capability::Gestures),
            },
            ContractError::VersionTooNew { host: 11, max: 10 },
            ContractError::RequirementOutOfRange { min: 99 },
            ContractError::MissingCapabilities {
                missing: vec![Capability::Themes],
            },
            ContractError::HostAdvertisesFutureCapability {
                capability: Capability::Docking,
                host_version: 9,
                since: 10,
            },
        ];
        for err in errors {
            let reason = err.reason();
            assert!(!reason.is_empty());
            assert_eq!(err.to_string(), reason);
        }
    }
}
