//! REQ-570 — dynamic tray icon/menu updates synced with declarative state, and
//! the `.ame` tray declaration model that feeds that state.
//!
//! A tray is a small piece of long-lived OS state: one status icon (with a
//! tooltip and visibility) plus an ordered menu whose items can be enabled,
//! disabled, checked and carry their own icon. A `.ame` app declares that state
//! once and then updates it as bindings change; the host must apply only the
//! differences to the live native tray and skip the OS call when nothing moved.
//!
//! This module is the pure, `std`-only decision core:
//!
//! * [`TrayItem`] — one menu item, keyed by a stable `id` with the four
//!   declarative properties (`label`, `enabled`, `checked`, `icon_id`).
//! * [`TraySpec`] — the declarative tray snapshot (icon id, tooltip, ordered
//!   items, visibility). This is the Rust shape a `.ame` `Tray { .. }`
//!   declaration lowers into.
//! * [`TrayDiff`] — the exact delta between two specs: `added`, `removed`,
//!   `changed` menu ids plus the three top-level change flags.
//! * [`TraySpec::diff`] / [`diff`] — compute that delta without mutating.
//! * [`TraySpec::sync`] / [`sync`] — apply `desired` to `current` in place and
//!   return the delta that was applied. Sync is **idempotent**: syncing an
//!   already-synced spec leaves it untouched and returns an empty diff, so a
//!   host can safely call it once per frame.
//!
//! Intended `.ame` declaration shape (lower into `TraySpec`, feed to `sync`):
//!
//! ```text
//! Tray(icon: "tray-idle", tooltip: "My App") {
//!     Item(id: "open",      label: "Open")
//!     Item(id: "autostart", label: "Launch at login", checked: true)
//!     Item(id: "pause",     label: "Pause", icon: "pause-icon", enabled: false)
//! }
//! ```
//!
//! HONEST SCOPE / RESIDUAL: this is a declaration + diff + sync model, not the
//! live OS integration. No real status-bar icon, native menu, `tray-icon` handle
//! or winit event loop is touched here; no `.ame` parser/lowering runs. Hosts
//! lower their declaration into a [`TraySpec`], call [`TraySpec::sync`], and
//! apply the returned [`TrayDiff`] to their own tray backend. Wiring the pure
//! diff into a real backend and the `.ame` compiler remains host/CI work. The
//! [`crate::window_lifecycle::TrayState`] snapshot is a separate, coarser
//! convenience view; this module owns its own finer-grained model so the two
//! can evolve independently.

use std::collections::{HashMap, HashSet};

// ---------------------------------------------------------------------------
// TrayItem
// ---------------------------------------------------------------------------

/// One declarative tray menu item.
///
/// `id` is the stable key a diff matches on; the remaining four fields are the
/// presentation state a native menu item exposes. An empty `icon_id` means
/// "no per-item icon override" (the host may inherit a default).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayItem {
    /// Stable identity, unique within a [`TraySpec`].
    pub id: String,
    /// Visible menu text.
    pub label: String,
    /// Whether the item can be activated.
    pub enabled: bool,
    /// Whether the checkmark is shown (checkable items).
    pub checked: bool,
    /// Icon resource id for this item; empty means no override.
    pub icon_id: String,
}

impl TrayItem {
    /// An enabled, unchecked item with no icon override.
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            enabled: true,
            checked: false,
            icon_id: String::new(),
        }
    }

    /// Builder: make the item non-activatable.
    pub fn disabled(mut self) -> Self {
        self.enabled = false;
        self
    }

    /// Builder: set the enabled flag explicitly.
    pub fn with_enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// Builder: set the checked flag explicitly.
    pub fn with_checked(mut self, checked: bool) -> Self {
        self.checked = checked;
        self
    }

    /// Builder: mark the item checked.
    pub fn checked(mut self) -> Self {
        self.checked = true;
        self
    }

    /// Builder: clear the item's checkmark.
    pub fn unchecked(mut self) -> Self {
        self.checked = false;
        self
    }

    /// Builder: set the per-item icon resource id.
    pub fn with_icon(mut self, icon_id: impl Into<String>) -> Self {
        self.icon_id = icon_id.into();
        self
    }

    /// Compare only the four presentation fields (identity is the map key).
    fn same_descriptor(&self, other: &Self) -> bool {
        self.label == other.label
            && self.enabled == other.enabled
            && self.checked == other.checked
            && self.icon_id == other.icon_id
    }
}

// ---------------------------------------------------------------------------
// TraySpec
// ---------------------------------------------------------------------------

/// A complete declarative tray snapshot — the Rust shape of a `.ame` tray.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TraySpec {
    /// Status-icon resource id (the tray icon itself).
    pub icon_id: String,
    /// Tooltip shown on hover.
    pub tooltip: String,
    /// Menu items in the order they appear in the native menu.
    pub items: Vec<TrayItem>,
    /// Whether the tray icon is present at all.
    pub visible: bool,
}

impl TraySpec {
    /// A visible tray with no menu items.
    pub fn new(icon_id: impl Into<String>, tooltip: impl Into<String>) -> Self {
        Self {
            icon_id: icon_id.into(),
            tooltip: tooltip.into(),
            items: Vec::new(),
            visible: true,
        }
    }

    /// Builder: set the ordered menu items.
    pub fn with_items(mut self, items: impl Into<Vec<TrayItem>>) -> Self {
        self.items = items.into();
        self
    }

    /// Builder: hide the tray icon.
    pub fn hidden(mut self) -> Self {
        self.visible = false;
        self
    }

    /// Look up an item by its stable id (first occurrence when duplicated).
    pub fn item(&self, id: &str) -> Option<&TrayItem> {
        self.items.iter().find(|item| item.id == id)
    }

    /// Compute the exact delta from `current` to `desired` without mutating.
    ///
    /// The result is empty if and only if the two specs are equal. Menu changes
    /// are matched by stable id (so a relabel is a `changed`, never a
    /// `removed` + `added`), and the relative order of items present in both is
    /// significant for a menu.
    pub fn diff(current: &Self, desired: &Self) -> TrayDiff {
        if current == desired {
            return TrayDiff::default();
        }

        let current_by_id: HashMap<&str, &TrayItem> = unique_items(&current.items)
            .into_iter()
            .map(|item| (item.id.as_str(), item))
            .collect();
        let desired_by_id: HashMap<&str, &TrayItem> = unique_items(&desired.items)
            .into_iter()
            .map(|item| (item.id.as_str(), item))
            .collect();

        let mut added: Vec<String> = Vec::new();
        let mut removed: Vec<String> = Vec::new();
        let mut changed_ids: HashSet<&str> = HashSet::new();

        // Added / changed, reported in desired-menu order.
        for item in unique_items(&desired.items) {
            match current_by_id.get(item.id.as_str()) {
                None => added.push(item.id.clone()),
                Some(old) if !old.same_descriptor(item) => {
                    changed_ids.insert(item.id.as_str());
                }
                Some(_) => {}
            }
        }

        // Removed, reported in current-menu order.
        for item in unique_items(&current.items) {
            if !desired_by_id.contains_key(item.id.as_str()) {
                removed.push(item.id.clone());
            }
        }

        // Menu order is part of the declaration: when the common ids are in a
        // different relative order, mark the items that moved as changed.
        let common_current: Vec<&str> = unique_items(&current.items)
            .into_iter()
            .map(|item| item.id.as_str())
            .filter(|id| desired_by_id.contains_key(*id))
            .collect();
        let common_desired: Vec<&str> = unique_items(&desired.items)
            .into_iter()
            .map(|item| item.id.as_str())
            .filter(|id| current_by_id.contains_key(*id))
            .collect();
        if common_current != common_desired {
            for (index, id) in common_desired.iter().enumerate() {
                if common_current.get(index) != Some(id) {
                    changed_ids.insert(*id);
                }
            }
        }

        // Keys are expected unique. If duplicate ids (or any other unkeyed
        // representation difference) are the only mismatch, still report a
        // change so the "empty diff <=> equal specs" contract stays total.
        if added.is_empty()
            && removed.is_empty()
            && changed_ids.is_empty()
            && current.items != desired.items
        {
            if let Some(item) = desired.items.first() {
                changed_ids.insert(item.id.as_str());
            }
        }

        let changed: Vec<String> = unique_items(&desired.items)
            .into_iter()
            .filter(|item| changed_ids.contains(item.id.as_str()))
            .map(|item| item.id.clone())
            .collect();

        TrayDiff {
            added,
            removed,
            changed,
            icon_changed: current.icon_id != desired.icon_id,
            tooltip_changed: current.tooltip != desired.tooltip,
            visibility_changed: current.visible != desired.visible,
        }
    }

    /// Apply `desired` to `current` in place, returning the applied [`TrayDiff`].
    ///
    /// Idempotent: when `current` already equals `desired`, no write occurs and
    /// the returned diff is empty. Otherwise every field (icon, tooltip, menu,
    /// visibility) is replaced, so a follow-up `sync` is always a no-op.
    pub fn sync(current: &mut Self, desired: &Self) -> TrayDiff {
        let diff = Self::diff(current, desired);
        if *current != *desired {
            *current = desired.clone();
        }
        diff
    }
}

/// Items with duplicate ids collapsed to their first occurrence, preserving
/// declaration order.
fn unique_items(items: &[TrayItem]) -> Vec<&TrayItem> {
    let mut seen: HashSet<&str> = HashSet::new();
    items
        .iter()
        .filter(|item| seen.insert(item.id.as_str()))
        .collect()
}

// ---------------------------------------------------------------------------
// TrayDiff
// ---------------------------------------------------------------------------

/// The exact delta between a current and a desired [`TraySpec`].
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TrayDiff {
    /// Ids present in `desired` but not `current` (desired-menu order).
    pub added: Vec<String>,
    /// Ids present in `current` but not `desired` (current-menu order).
    pub removed: Vec<String>,
    /// Ids whose descriptor or relative order changed (desired-menu order).
    pub changed: Vec<String>,
    /// The status-icon resource id changed.
    pub icon_changed: bool,
    /// The tooltip changed.
    pub tooltip_changed: bool,
    /// The tray visibility changed.
    pub visibility_changed: bool,
}

impl TrayDiff {
    /// True when no tray state changed at all.
    pub fn is_empty(&self) -> bool {
        self.added.is_empty()
            && self.removed.is_empty()
            && self.changed.is_empty()
            && !self.icon_changed
            && !self.tooltip_changed
            && !self.visibility_changed
    }

    /// True when at least one menu item was added, removed or changed.
    pub fn has_item_changes(&self) -> bool {
        !(self.added.is_empty() && self.removed.is_empty() && self.changed.is_empty())
    }

    /// Total number of reported changes (menu ids plus top-level flags).
    pub fn change_count(&self) -> usize {
        self.added.len()
            + self.removed.len()
            + self.changed.len()
            + usize::from(self.icon_changed)
            + usize::from(self.tooltip_changed)
            + usize::from(self.visibility_changed)
    }
}

/// Free-function form of [`TraySpec::diff`].
pub fn diff(current: &TraySpec, desired: &TraySpec) -> TrayDiff {
    TraySpec::diff(current, desired)
}

/// Free-function form of [`TraySpec::sync`].
pub fn sync(current: &mut TraySpec, desired: &TraySpec) -> TrayDiff {
    TraySpec::sync(current, desired)
}

// ---------------------------------------------------------------------------
// Pins (REQ-570 completion condition): diff detection + state sync
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn base() -> TraySpec {
        TraySpec::new("tray-idle", "My App").with_items(vec![
            TrayItem::new("open", "Open"),
            TrayItem::new("pause", "Pause").with_icon("pause-icon"),
            TrayItem::new("quit", "Quit"),
        ])
    }

    fn modify(spec: &TraySpec, id: &str, change: impl FnOnce(TrayItem) -> TrayItem) -> TraySpec {
        let mut out = spec.clone();
        for item in &mut out.items {
            if item.id == id {
                *item = change(item.clone());
                break;
            }
        }
        out
    }

    /// PIN 1: an unchanged declaration yields a completely empty diff. A
    /// diff that reports spurious changes here would make hosts issue redundant
    /// native tray calls every frame.
    #[test]
    fn identical_specs_yield_an_empty_diff() {
        let spec = base();
        let d = TraySpec::diff(&spec, &spec);
        assert!(d.is_empty(), "{d:?}");
        assert_eq!(d, TrayDiff::default());
        assert_eq!(d.change_count(), 0);
        assert!(!d.has_item_changes());
    }

    /// PIN 2: a new menu id is reported as `added` in desired order, never as a
    /// change to an existing row. Inserting at the front and at the end catches
    /// implementations that only scan a suffix or assume append-only menus.
    #[test]
    fn added_items_are_detected_in_desired_order() {
        let current = base();
        let mut desired = current.clone();
        desired.items.insert(0, TrayItem::new("top", "Top"));
        desired.items.push(TrayItem::new("bottom", "Bottom"));

        let d = TraySpec::diff(&current, &desired);
        assert_eq!(d.added, vec!["top".to_owned(), "bottom".to_owned()]);
        assert!(d.removed.is_empty(), "{d:?}");
        assert!(d.changed.is_empty(), "{d:?}");
        assert_eq!(d.change_count(), 2);
    }

    /// PIN 3: a removed menu id is reported as `removed` in current order.
    #[test]
    fn removed_items_are_detected_in_current_order() {
        let current = base();
        let desired = modify(&current, "pause", |item| item);
        let mut desired = desired;
        desired.items.retain(|item| item.id != "pause");

        let d = TraySpec::diff(&current, &desired);
        assert_eq!(d.removed, vec!["pause".to_owned()]);
        assert!(d.added.is_empty(), "{d:?}");
        assert!(d.changed.is_empty(), "{d:?}");
    }

    /// PIN 4: each of the four item properties is independently significant.
    /// Implementations that compare only labels — or forget `checked` or the
    /// per-item `icon_id` — fail one of these cases. Matching is by `id`, so a
    /// relabel must stay a `changed` (not remove + add).
    #[test]
    fn every_item_field_change_is_detected_as_changed() {
        let current = base();
        let cases: [(&str, &str, TraySpec); 4] = [
            (
                "label",
                "open",
                modify(&current, "open", |mut i| {
                    i.label = "Open file".into();
                    i
                }),
            ),
            (
                "enabled",
                "pause",
                modify(&current, "pause", |i| i.disabled()),
            ),
            (
                "checked",
                "pause",
                modify(&current, "pause", |i| i.with_checked(true)),
            ),
            (
                "icon_id",
                "pause",
                modify(&current, "pause", |i| i.with_icon("pause-2x")),
            ),
        ];

        for (field, id, desired) in cases {
            let d = TraySpec::diff(&current, &desired);
            assert_eq!(d.changed, vec![id.to_owned()], "field: {field}");
            assert!(d.added.is_empty(), "field: {field}, {d:?}");
            assert!(d.removed.is_empty(), "field: {field}, {d:?}");
            assert!(!d.is_empty(), "field: {field}");
        }
    }

    /// PIN 5: menu order is part of the declaration. Swapping two unchanged
    /// items must still produce a change so the host rebuilds the menu in the
    /// new order.
    #[test]
    fn reordering_common_items_is_detected() {
        let current = base();
        let mut desired = current.clone();
        desired.items.swap(0, 1);

        let d = TraySpec::diff(&current, &desired);
        assert!(d.has_item_changes(), "{d:?}");
        assert!(!d.changed.is_empty(), "reordered items must be reported");
        assert!(d.added.is_empty(), "{d:?}");
        assert!(d.removed.is_empty(), "{d:?}");
    }

    /// PIN 6: the status icon, tooltip and visibility are tracked separately
    /// from the menu, so a pure icon swap is not mistaken for "no change".
    #[test]
    fn top_level_icon_tooltip_and_visibility_changes_are_detected() {
        let current = base();

        let icon = TraySpec {
            icon_id: "tray-busy".into(),
            ..current.clone()
        };
        let d = TraySpec::diff(&current, &icon);
        assert!(d.icon_changed);
        assert!(!d.tooltip_changed);
        assert!(!d.visibility_changed);
        assert!(!d.has_item_changes());
        assert_eq!(d.change_count(), 1);

        let tooltip = TraySpec {
            tooltip: "Working...".into(),
            ..current.clone()
        };
        let d = TraySpec::diff(&current, &tooltip);
        assert!(d.tooltip_changed);
        assert_eq!(d.change_count(), 1);

        let hidden = current.clone().hidden();
        let d = TraySpec::diff(&current, &hidden);
        assert!(d.visibility_changed);
        assert_eq!(d.change_count(), 1);
    }

    /// PIN 7: a combined delta reports all three categories exactly once, with
    /// each list in its documented order. This discriminates a diff that double
    /// counts a moved item or loses the ordering guarantee.
    #[test]
    fn combined_diff_reports_added_removed_and_changed_exactly() {
        let current = base();
        let mut desired = current.clone();
        desired.items.retain(|item| item.id != "quit");
        desired.items[0].label = "Launch".into();
        desired.items.push(TrayItem::new("settings", "Settings"));

        let d = diff(&current, &desired);
        assert_eq!(d.added, vec!["settings".to_owned()]);
        assert_eq!(d.removed, vec!["quit".to_owned()]);
        assert_eq!(d.changed, vec!["open".to_owned()]);
        assert_eq!(d.change_count(), 3);
        assert_eq!(d, TraySpec::diff(&current, &desired));
    }

    /// PIN 8: sync is idempotent and complete. After one sync the mirror equals
    /// the declaration in every field; a second and third sync write nothing
    /// and report an empty diff. A sync that skips a field, or that reports a
    /// change on an already-synced state, fails here.
    #[test]
    fn sync_is_idempotent_and_covers_every_field() {
        let mut current = base();
        let desired = TraySpec {
            icon_id: "tray-busy".into(),
            tooltip: "Working...".into(),
            visible: false,
            items: vec![
                TrayItem::new("open", "Open file").disabled(),
                TrayItem::new("pause", "Pause").with_checked(true),
                TrayItem::new("settings", "Settings").with_icon("gear"),
            ],
        };

        let first = sync(&mut current, &desired);
        assert_eq!(first, TraySpec::diff(&base(), &desired));
        assert!(!first.is_empty());
        assert_eq!(current, desired, "sync left a field stale");

        let second = sync(&mut current, &desired);
        assert!(second.is_empty(), "second sync was not a no-op: {second:?}");
        assert_eq!(current, desired);
        let third = TraySpec::sync(&mut current, &desired);
        assert!(third.is_empty());
        assert_eq!(current, desired);
    }

    /// PIN 9: syncing an already-equal spec must not even allocate a clone —
    /// observable through the item vector's pointer staying identical.
    #[test]
    fn sync_does_not_rewrite_an_equal_state() {
        let mut current = base();
        let desired = current.clone();
        let before = current.items.as_ptr();
        let d = TraySpec::sync(&mut current, &desired);
        assert!(d.is_empty());
        assert_eq!(current.items.as_ptr(), before, "equal state was cloned");
    }

    /// PIN 10: builder defaults and the empty-diff-iff-equal invariant hold
    /// even for unusual (duplicate-id) declarations.
    #[test]
    fn defaults_and_diff_equality_invariant_hold() {
        let item = TrayItem::new("open", "Open");
        assert!(item.enabled);
        assert!(!item.checked);
        assert!(item.icon_id.is_empty());
        assert_eq!(
            item,
            TrayItem::new("open", "Open").unchecked().with_enabled(true)
        );
        assert_eq!(
            item.clone().checked().disabled().with_icon("x"),
            TrayItem {
                id: "open".into(),
                label: "Open".into(),
                enabled: false,
                checked: true,
                icon_id: "x".into(),
            }
        );

        let empty = TraySpec::new("tray", "tip");
        assert!(empty.items.is_empty());
        assert!(empty.visible);
        assert!(TraySpec::diff(&empty, &empty.clone()).is_empty());

        let odd = TraySpec::new("tray", "tip")
            .with_items(vec![TrayItem::new("dup", "A"), TrayItem::new("dup", "B")]);
        assert!(TraySpec::diff(&odd, &odd.clone()).is_empty());
        let mut changed = odd.clone();
        changed.items[1].label = "C".into();
        assert!(!TraySpec::diff(&odd, &changed).is_empty());
        let mut mirror = odd.clone();
        let d = TraySpec::sync(&mut mirror, &changed);
        assert_eq!(d, TraySpec::diff(&odd, &changed));
        assert_eq!(mirror, changed);
        assert!(TraySpec::sync(&mut mirror, &changed).is_empty());
    }
}
