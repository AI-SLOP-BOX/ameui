//! REQ-547 — pure core for reusable composite components with named slots.
//!
//! A component declares an ordered set of named [`SlotDef`]s; each slot is
//! either *required* (the caller must supply it) or *optional*. The caller
//! provides one [`SlotContent`] per slot through [`SlotBindings`]. Validation
//! (`ComponentDef::validate_bindings`) is the type-check step: a missing
//! required slot, an undeclared slot name or a duplicate supply is rejected
//! with a diagnostic before anything is resolved. [`resolve`] then produces a
//! [`ResolvedSlots`] view in *declaration order*, exposing the caller's content
//! and accessible (a11y) name verbatim — nothing is hidden opaquely inside the
//! component, so state/events/a11y stay connected to the caller's binding.
//!
//! This is the pure, deterministic slice only. It performs no parsing of
//! `.ame` source, owns no `View` subtree, renders nothing and registers no
//! events. A `.ame` front-end must lower a composite declaration into a
//! [`ComponentDef`] and slot uses into [`SlotBindings`] and feed them here.
//! See the residual note at the bottom of the file.

use std::fmt;

/// One declared slot of a composite component.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotDef {
    /// Slot name as the caller spells it (e.g. `"header"`, `"body"`).
    pub name: String,
    /// `true` when the caller must supply this slot for the component to resolve.
    pub required: bool,
}

impl SlotDef {
    /// Declare a slot that must be supplied by the caller.
    pub fn required(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            required: true,
        }
    }

    /// Declare a slot the caller may leave unsupplied.
    pub fn optional(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            required: false,
        }
    }

    /// `true` only for a required slot.
    pub const fn is_required(&self) -> bool {
        self.required
    }
}

/// Declaration of a reusable composite component: a name plus its ordered
/// named slots.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ComponentDef {
    /// Component name (diagnostic / completion label).
    pub name: String,
    /// Slots in the order the component exposes them to the caller/host.
    pub slots: Vec<SlotDef>,
}

impl ComponentDef {
    /// Start a declaration with no slots.
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            slots: Vec::new(),
        }
    }

    /// Append a slot declaration (builder style, preserves declaration order).
    pub fn with_slot(mut self, slot: SlotDef) -> Self {
        self.slots.push(slot);
        self
    }

    /// Look up a declared slot by exact name.
    pub fn slot(&self, name: &str) -> Option<&SlotDef> {
        self.slots.iter().find(|slot| slot.name == name)
    }

    /// Declared required slots, in declaration order.
    pub fn required_slots(&self) -> impl Iterator<Item = &SlotDef> + '_ {
        self.slots.iter().filter(|slot| slot.required)
    }

    /// Declared optional slots, in declaration order.
    pub fn optional_slots(&self) -> impl Iterator<Item = &SlotDef> + '_ {
        self.slots.iter().filter(|slot| !slot.required)
    }

    /// Check the declaration itself: names must be non-empty and unique.
    ///
    /// This is the declaration half of "type checking handles slot names";
    /// [`Self::validate_bindings`] is the use-site half.
    pub fn validate_declaration(&self) -> Result<(), Vec<SlotDiagnostic>> {
        let mut errors = Vec::new();
        for (i, slot) in self.slots.iter().enumerate() {
            if slot.name.is_empty() {
                errors.push(SlotDiagnostic::new(
                    "",
                    SlotDiagnosticKind::EmptySlotName,
                    i,
                ));
            }
            if self.slots[..i].iter().any(|prev| prev.name == slot.name) {
                errors.push(SlotDiagnostic::new(
                    &slot.name,
                    SlotDiagnosticKind::DuplicateSlot,
                    i,
                ));
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    /// Type-check caller-supplied bindings against this declaration.
    ///
    /// Returns all diagnostics in a stable order: declaration errors first,
    /// then unknown/duplicate supplies in supply order, then missing required
    /// slots in declaration order. An empty `Ok(())` means the component can be
    /// resolved.
    pub fn validate_bindings(&self, bindings: &SlotBindings) -> Result<(), Vec<SlotDiagnostic>> {
        let mut errors = match self.validate_declaration() {
            Ok(()) => Vec::new(),
            Err(errors) => errors,
        };

        for (i, (name, _)) in bindings.supplied.iter().enumerate() {
            if self.slot(name).is_none() {
                errors.push(SlotDiagnostic::new(
                    name,
                    SlotDiagnosticKind::UnknownSlot,
                    i,
                ));
            }
            if bindings.supplied[..i].iter().any(|(prev, _)| prev == name) {
                errors.push(SlotDiagnostic::new(
                    name,
                    SlotDiagnosticKind::DuplicateSupply,
                    i,
                ));
            }
        }

        for (i, slot) in self.slots.iter().enumerate() {
            if slot.required && bindings.get(&slot.name).is_none() {
                errors.push(SlotDiagnostic::new(
                    &slot.name,
                    SlotDiagnosticKind::MissingRequired,
                    i,
                ));
            }
        }

        if errors.is_empty() {
            Ok(())
        } else {
            Err(errors)
        }
    }

    /// Resolve supplied slots into a caller-facing view (declaration order).
    /// Delegates to [`resolve`] so both entry points share one implementation.
    pub fn resolve(&self, bindings: &SlotBindings) -> Result<ResolvedSlots, Vec<SlotDiagnostic>> {
        resolve(self, bindings)
    }
}

/// Content the caller supplies for one slot.
///
/// `content` is the supplied value (text, a child-view id, etc.); `a11y_name`
/// is the accessible name the caller wants exposed for that slot, and
/// `binding` is an optional caller-side state/event binding id. All three are
/// passed through unchanged by [`resolve`] — the component does not rewrite or
/// hide them.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotContent {
    /// Caller-supplied slot content, exposed verbatim to the caller.
    pub content: String,
    /// Accessible name exposed to the caller / host a11y tree.
    pub a11y_name: String,
    /// Caller-side binding (state/event link) carried through untouched.
    pub binding: Option<String>,
}

impl SlotContent {
    /// Build slot content with an accessible name and no caller binding.
    pub fn new(content: impl Into<String>, a11y_name: impl Into<String>) -> Self {
        Self {
            content: content.into(),
            a11y_name: a11y_name.into(),
            binding: None,
        }
    }

    /// Attach a caller-side state/event binding id.
    pub fn with_binding(mut self, binding: impl Into<String>) -> Self {
        self.binding = Some(binding.into());
        self
    }
}

/// Caller-supplied bindings, one [`SlotContent`] per named slot.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct SlotBindings {
    /// `(slot name, content)` pairs in supply order; duplicates are diagnosed.
    supplied: Vec<(String, SlotContent)>,
}

impl SlotBindings {
    /// Empty bindings.
    pub fn new() -> Self {
        Self::default()
    }

    /// Bind content to a named slot (builder style).
    pub fn supply(mut self, name: impl Into<String>, content: SlotContent) -> Self {
        self.supplied.push((name.into(), content));
        self
    }

    /// Content bound to `name`, if any.
    pub fn get(&self, name: &str) -> Option<&SlotContent> {
        self.supplied
            .iter()
            .find(|(slot_name, _)| slot_name == name)
            .map(|(_, content)| content)
    }

    /// Number of supplied bindings (including unknown/duplicate ones).
    pub fn len(&self) -> usize {
        self.supplied.len()
    }

    /// `true` when nothing was supplied.
    pub fn is_empty(&self) -> bool {
        self.supplied.is_empty()
    }

    /// Supplied slot names in supply order.
    pub fn names(&self) -> impl Iterator<Item = &str> + '_ {
        self.supplied.iter().map(|(name, _)| name.as_str())
    }
}

/// Kind of slot-check diagnostic, used by both declaration and use-site checks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlotDiagnosticKind {
    /// A required slot was declared but never supplied.
    MissingRequired,
    /// Content was supplied for a slot the component does not declare.
    UnknownSlot,
    /// The same slot was supplied more than once.
    DuplicateSupply,
    /// Two declared slots share a name.
    DuplicateSlot,
    /// A declared slot has an empty name.
    EmptySlotName,
}

/// A single slot diagnostic with the slot name and a 1-based-ish position:
/// the declaration index for declaration/missing-required errors, or the
/// supply index for unknown/duplicate supplies. A front-end can map this onto
/// a source span for check-time messages and completion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SlotDiagnostic {
    /// Slot the diagnostic refers to (empty for [`SlotDiagnosticKind::EmptySlotName`]).
    pub slot: String,
    /// What went wrong.
    pub kind: SlotDiagnosticKind,
    /// Declaration or supply index where the problem was observed.
    pub position: usize,
}

impl SlotDiagnostic {
    /// Build a diagnostic.
    pub fn new(slot: impl Into<String>, kind: SlotDiagnosticKind, position: usize) -> Self {
        Self {
            slot: slot.into(),
            kind,
            position,
        }
    }
}

impl fmt::Display for SlotDiagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.kind {
            SlotDiagnosticKind::MissingRequired => {
                write!(
                    f,
                    "required slot '{}' was not supplied (index {})",
                    self.slot, self.position
                )
            }
            SlotDiagnosticKind::UnknownSlot => {
                write!(f, "unknown slot '{}' (supply {})", self.slot, self.position)
            }
            SlotDiagnosticKind::DuplicateSupply => {
                write!(
                    f,
                    "slot '{}' supplied twice (supply {})",
                    self.slot, self.position
                )
            }
            SlotDiagnosticKind::DuplicateSlot => {
                write!(
                    f,
                    "duplicate slot declaration '{}' (index {})",
                    self.slot, self.position
                )
            }
            SlotDiagnosticKind::EmptySlotName => {
                write!(f, "empty slot name (index {})", self.position)
            }
        }
    }
}

impl std::error::Error for SlotDiagnostic {}

/// One resolved slot as exposed to the caller / host.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ExposedSlot {
    /// Declared slot name.
    pub name: String,
    /// Whether the declaration marked this slot required.
    pub required: bool,
    /// Caller-supplied content, verbatim.
    pub content: String,
    /// Caller-supplied accessible name, verbatim.
    pub a11y_name: String,
    /// Caller-side state/event binding, verbatim.
    pub binding: Option<String>,
}

/// Result of a successful [`resolve`]: the supplied slots in declaration order.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct ResolvedSlots {
    entries: Vec<ExposedSlot>,
}

impl ResolvedSlots {
    /// All resolved slots, in component declaration order.
    pub fn entries(&self) -> &[ExposedSlot] {
        &self.entries
    }

    /// The resolved slot named `name`, if it was supplied.
    pub fn get(&self, name: &str) -> Option<&ExposedSlot> {
        self.entries.iter().find(|slot| slot.name == name)
    }

    /// Supplied content for `name`, verbatim.
    pub fn content(&self, name: &str) -> Option<&str> {
        self.get(name).map(|slot| slot.content.as_str())
    }

    /// Accessible name for `name`, verbatim.
    pub fn a11y_name(&self, name: &str) -> Option<&str> {
        self.get(name).map(|slot| slot.a11y_name.as_str())
    }

    /// Caller-side binding for `name` (the outer `Option` is slot presence).
    pub fn binding(&self, name: &str) -> Option<Option<&str>> {
        self.get(name).map(|slot| slot.binding.as_deref())
    }

    /// Accessible names in declaration order — handy for building the host a11y
    /// tree without reaching back into the caller's private bindings.
    pub fn a11y_names(&self) -> impl Iterator<Item = &str> + '_ {
        self.entries.iter().map(|slot| slot.a11y_name.as_str())
    }

    /// Number of resolved (supplied) slots.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// `true` when no slots were supplied.
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

/// Type-check `bindings` against `def`, then expose the supplied slot content
/// and a11y names in declaration order. Invalid bindings are rejected *before*
/// any content is produced.
pub fn resolve(
    def: &ComponentDef,
    bindings: &SlotBindings,
) -> Result<ResolvedSlots, Vec<SlotDiagnostic>> {
    def.validate_bindings(bindings)?;

    let mut entries = Vec::with_capacity(def.slots.len());
    for slot in &def.slots {
        // `validate_bindings` guarantees every required slot is present, so a
        // missing content here can only be an unsupplied optional slot.
        if let Some(content) = bindings.get(&slot.name) {
            entries.push(ExposedSlot {
                name: slot.name.clone(),
                required: slot.required,
                content: content.content.clone(),
                a11y_name: content.a11y_name.clone(),
                binding: content.binding.clone(),
            });
        }
    }
    Ok(ResolvedSlots { entries })
}

#[cfg(test)]
mod tests;

// ---------------------------------------------------------------------------
// Residual (REQ-547): this module deliberately stops at the pure declaration,
// binding, validation and resolution model. It does NOT wire a `.ame` parser:
// there is no composite-component declaration syntax, no `slot:` use syntax,
// no lowering from parsed AST into `ComponentDef`/`SlotBindings`, no check-time
// source-span mapping, no hot-reload/completion integration, and no `View`,
// event-dispatch or paint/renderer connection. Hosts must lower their own
// source and feed the pure APIs here; the two pins above cover the completion
// condition at the model level only.
