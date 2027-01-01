use super::capabilities::{Capability, HostCapabilities};
use super::{MAX_SUPPORTED_VERSION, MIN_SUPPORTED_VERSION};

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
