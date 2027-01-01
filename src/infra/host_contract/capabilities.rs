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
