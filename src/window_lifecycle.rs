//! REQ-548: OS window / notification lifecycle (pure core).
//!
//! Models the host-facing state around OS windows, notifications and the tray
//! without performing any of it:
//!
//! * [`WindowManager`] owns [`WindowHandle`]s with stable, never-reused
//!   [`WindowId`]s; closing re-parents children to the closed window's parent
//!   and moves focus there. [`WindowManager::reparent`] rejects self-parenting
//!   and cycles without mutating state.
//! * [`NotificationAction`] maps to a [`TypedEvent`] — the typed app event hosts
//!   re-dispatch into the framework; the mapping is total and keeps payloads.
//! * [`NotificationPermission`] chooses the visible route. Granted OS delivery
//!   and denied in-app fallback carry the **same** typed event, so denial can
//!   neither drop the action nor panic.
//! * [`TrayState`] is a declarative icon/tooltip/menu snapshot;
//!   [`TrayState::sync`] reports which fields changed so hosts skip redundant
//!   OS calls.
//!
//! HONEST SCOPE / RESIDUAL: no real winit window, OS notification API, tray
//! handle or permission prompt. A host adapter must create real windows, present
//! [`NotificationDelivery`], feed real permission results in and push tray
//! diffs. This module performs no I/O, spawns no threads and reads no clock.

use std::collections::BTreeMap;

use crate::notification::ToastTone;

// ---------------------------------------------------------------------------
// Windows: stable ids, parent/child scope, focus and cleanup on close
// ---------------------------------------------------------------------------

/// Opaque window id; ids are never reused after close.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct WindowId(u64);

impl WindowId {
    /// Numeric value, for host diagnostics and menu item ids.
    pub fn get(self) -> u64 {
        self.0
    }
}

/// A live window; `parent` is owner/modal scope (`None` = root).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct WindowHandle {
    pub id: WindowId,
    pub parent: Option<WindowId>,
}

impl WindowHandle {
    pub fn new(id: WindowId, parent: Option<WindowId>) -> Self {
        Self { id, parent }
    }

    pub fn is_root(&self) -> bool {
        self.parent.is_none()
    }

    pub fn is_child_of(&self, parent: WindowId) -> bool {
        self.parent == Some(parent)
    }
}

/// Failure reasons for window operations (failed ops never mutate state).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowError {
    /// The window id is not live.
    UnknownWindow,
    /// The requested parent id is not live.
    UnknownParent,
    /// A window cannot be its own parent or an ancestor's child.
    Cycle,
}

impl std::fmt::Display for WindowError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let msg = match self {
            Self::UnknownWindow => "unknown window",
            Self::UnknownParent => "unknown parent window",
            Self::Cycle => "window parent cycle",
        };
        f.write_str(msg)
    }
}

impl std::error::Error for WindowError {}

/// What happened when a window closed: which surviving children were re-parented
/// and whether focus had to move.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct CloseReport {
    /// Children of the closed window, in ascending id order. Each now points at
    /// the closed window's parent (or is a root).
    pub reparented: Vec<WindowId>,
    /// True when the closed window owned focus; focus moved to its parent if that
    /// survived, otherwise it was cleared.
    pub focus_moved: bool,
}

/// Pure registry of live windows, their parent links and the focused window.
#[derive(Debug, Clone)]
pub struct WindowManager {
    windows: BTreeMap<WindowId, WindowHandle>,
    next_id: u64,
    focused: Option<WindowId>,
}

impl Default for WindowManager {
    fn default() -> Self {
        Self {
            windows: BTreeMap::new(),
            next_id: 1,
            focused: None,
        }
    }
}

impl WindowManager {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn len(&self) -> usize {
        self.windows.len()
    }

    pub fn is_empty(&self) -> bool {
        self.windows.is_empty()
    }

    pub fn contains(&self, id: WindowId) -> bool {
        self.windows.contains_key(&id)
    }

    pub fn get(&self, id: WindowId) -> Option<&WindowHandle> {
        self.windows.get(&id)
    }

    /// Live ids in ascending creation order.
    pub fn ids(&self) -> impl Iterator<Item = WindowId> + '_ {
        self.windows.keys().copied()
    }

    pub fn focused(&self) -> Option<WindowId> {
        self.focused
    }

    /// Live children of `parent`, in ascending id order.
    pub fn children_of(&self, parent: WindowId) -> Vec<WindowId> {
        self.windows
            .values()
            .filter(|h| h.is_child_of(parent))
            .map(|h| h.id)
            .collect()
    }

    /// Create a window under `parent` (a root when `None`). Returns
    /// [`WindowError::UnknownParent`] without consuming an id when the parent is
    /// not live.
    pub fn create(&mut self, parent: Option<WindowId>) -> Result<WindowId, WindowError> {
        if let Some(p) = parent {
            if !self.contains(p) {
                return Err(WindowError::UnknownParent);
            }
        }
        let id = WindowId(self.next_id);
        self.next_id += 1;
        self.windows.insert(id, WindowHandle::new(id, parent));
        Ok(id)
    }

    /// Close a window. Surviving children are re-parented to its parent, focus
    /// moves to that parent (or clears), and the id is never reused. Returns
    /// `None` for an unknown id without changing anything.
    pub fn close(&mut self, id: WindowId) -> Option<CloseReport> {
        let (parent, children) = {
            let handle = self.windows.get(&id)?;
            (handle.parent, self.children_of(id))
        };

        for child in &children {
            if let Some(handle) = self.windows.get_mut(child) {
                handle.parent = parent;
            }
        }
        self.windows.remove(&id);

        let focus_moved = self.focused == Some(id);
        if focus_moved {
            self.focused = parent.filter(|p| self.contains(*p));
        }
        Some(CloseReport {
            reparented: children,
            focus_moved,
        })
    }

    /// Re-parent `id` under `new_parent`. Rejects unknown ids, self-parenting
    /// and cycles (moving an ancestor under its own descendant) without any
    /// mutation. Re-applying the current parent is a successful no-op.
    pub fn reparent(
        &mut self,
        id: WindowId,
        new_parent: Option<WindowId>,
    ) -> Result<(), WindowError> {
        if !self.contains(id) {
            return Err(WindowError::UnknownWindow);
        }
        if let Some(p) = new_parent {
            if !self.contains(p) {
                return Err(WindowError::UnknownParent);
            }
            if p == id || self.is_descendant_of(id, p) {
                return Err(WindowError::Cycle);
            }
        }
        if let Some(handle) = self.windows.get_mut(&id) {
            handle.parent = new_parent;
        }
        Ok(())
    }

    /// Move focus to a live window. Focusing a closed/unknown id is rejected and
    /// leaves the current focus untouched.
    pub fn focus(&mut self, id: WindowId) -> Result<(), WindowError> {
        if !self.contains(id) {
            return Err(WindowError::UnknownWindow);
        }
        self.focused = Some(id);
        Ok(())
    }

    /// True when `candidate` sits below `ancestor` in the parent chain.
    fn is_descendant_of(&self, ancestor: WindowId, candidate: WindowId) -> bool {
        let mut cursor = Some(candidate);
        // Bounded by the number of live windows: even if a caller somehow
        // corrupted the links, this can never loop forever.
        for _ in 0..self.windows.len() {
            match cursor {
                Some(p) if p == ancestor => return true,
                Some(p) => cursor = self.windows.get(&p).and_then(|h| h.parent),
                None => return false,
            }
        }
        false
    }
}

// ---------------------------------------------------------------------------
// Notification actions -> typed app events
// ---------------------------------------------------------------------------

/// A user action produced by an OS/in-app notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NotificationAction {
    /// Re-run the named app action (e.g. a failed upload).
    Retry { action_id: String },
    /// Cancel/dismiss the named app action.
    Cancel { action_id: String },
    /// Navigate to an in-app target.
    Open { target: String },
    /// The notification was dismissed without an explicit choice.
    Dismiss,
    /// Host-defined action name.
    Custom { name: String },
}

impl NotificationAction {
    pub fn retry(action_id: impl Into<String>) -> Self {
        Self::Retry {
            action_id: action_id.into(),
        }
    }

    pub fn cancel(action_id: impl Into<String>) -> Self {
        Self::Cancel {
            action_id: action_id.into(),
        }
    }

    pub fn open(target: impl Into<String>) -> Self {
        Self::Open {
            target: target.into(),
        }
    }

    /// The typed app event this action dispatches. Delegates to `From` so both
    /// spellings can never disagree.
    pub fn to_typed_event(&self) -> TypedEvent {
        TypedEvent::from(self.clone())
    }
}

/// A typed app event: the framework-side representation of a notification
/// action. Distinct actions keep distinct variants and payloads.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypedEvent {
    NotificationRetry { action_id: String },
    NotificationCancel { action_id: String },
    NotificationOpened { target: String },
    NotificationDismissed,
    Custom { name: String },
}

impl From<NotificationAction> for TypedEvent {
    fn from(action: NotificationAction) -> Self {
        match action {
            NotificationAction::Retry { action_id } => Self::NotificationRetry { action_id },
            NotificationAction::Cancel { action_id } => Self::NotificationCancel { action_id },
            NotificationAction::Open { target } => Self::NotificationOpened { target },
            NotificationAction::Dismiss => Self::NotificationDismissed,
            NotificationAction::Custom { name } => Self::Custom { name },
        }
    }
}

// ---------------------------------------------------------------------------
// Permission policy, safe fallback and delivery
// ---------------------------------------------------------------------------

/// What the app asked the OS to show. Pure data; no OS handle is involved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationRequest {
    pub title: String,
    pub body: String,
    pub tone: ToastTone,
    pub action: NotificationAction,
}

impl NotificationRequest {
    pub fn new(
        title: impl Into<String>,
        body: impl Into<String>,
        action: NotificationAction,
    ) -> Self {
        Self {
            title: title.into(),
            body: body.into(),
            tone: ToastTone::Info,
            action,
        }
    }

    pub fn with_tone(mut self, tone: ToastTone) -> Self {
        self.tone = tone;
        self
    }
}

/// Why a notification had to be delivered in-app. Unsupported environments are
/// mapped to the same safe channel by a host adapter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FallbackReason {
    PermissionDenied,
    Unsupported,
}

/// A safe, host-renderable in-app notice (e.g. a `ToastQueue` entry). It keeps
/// the original action so the typed event still flows despite OS denial.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct InAppNotification {
    pub title: String,
    pub body: String,
    pub tone: ToastTone,
    pub action: NotificationAction,
    pub reason: FallbackReason,
}

impl InAppNotification {
    /// Stable one-line message for an in-app toast/banner renderer.
    pub fn message(&self) -> String {
        if self.body.is_empty() {
            self.title.clone()
        } else {
            format!("{}: {}", self.title, self.body)
        }
    }
}

/// Whether the OS granted notification permission. Hosts map an unsupported
/// platform or a denied prompt to [`NotificationPermission::Denied`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum NotificationPermission {
    Granted,
    Denied,
}

impl NotificationPermission {
    pub fn is_granted(self) -> bool {
        matches!(self, Self::Granted)
    }

    /// Produce the safe in-app fallback for a denied permission. The action and
    /// all visible fields are preserved; nothing is dropped.
    pub fn fallback(&self, request: &NotificationRequest) -> InAppNotification {
        self.fallback_with(request, FallbackReason::PermissionDenied)
    }

    /// As [`Self::fallback`], with an explicit reason (e.g.
    /// [`FallbackReason::Unsupported`] on a platform without notifications).
    pub fn fallback_with(
        &self,
        request: &NotificationRequest,
        reason: FallbackReason,
    ) -> InAppNotification {
        let _ = self; // fallback content is identical for either permission
        InAppNotification {
            title: request.title.clone(),
            body: request.body.clone(),
            tone: request.tone,
            action: request.action.clone(),
            reason,
        }
    }

    /// Resolve a request into a typed app event plus a visible route. The event
    /// is produced **before** branching on permission: both routes carry the
    /// exact same typed event, so denial cannot lose the action.
    pub fn deliver(&self, request: NotificationRequest) -> NotificationDelivery {
        let event = request.action.to_typed_event();
        let route = match self {
            Self::Granted => DeliveryRoute::Os,
            Self::Denied => DeliveryRoute::InApp(self.fallback(&request)),
        };
        NotificationDelivery { event, route }
    }
}

/// Where the visible notice was routed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DeliveryRoute {
    /// Handed to the OS notification center (host adapter's responsibility).
    Os,
    /// Permission denied/unsupported: rendered safely in-app.
    InApp(InAppNotification),
}

/// Result of resolving a notification request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NotificationDelivery {
    /// The typed app event to re-dispatch. Always present, on every route.
    pub event: TypedEvent,
    pub route: DeliveryRoute,
}

impl NotificationDelivery {
    pub fn is_in_app_fallback(&self) -> bool {
        matches!(self.route, DeliveryRoute::InApp(_))
    }

    /// The fallback notice, when the OS route was unavailable.
    pub fn in_app_notice(&self) -> Option<&InAppNotification> {
        match &self.route {
            DeliveryRoute::InApp(notice) => Some(notice),
            DeliveryRoute::Os => None,
        }
    }
}

// ---------------------------------------------------------------------------
// Tray: declarative icon/menu state and exact, idempotent sync
// ---------------------------------------------------------------------------

/// One declarative tray menu item (pure descriptor; no native handle).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayMenuItem {
    pub id: String,
    pub label: String,
    pub enabled: bool,
}

impl TrayMenuItem {
    pub fn new(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            enabled: true,
        }
    }

    pub fn disabled(mut self) -> Self {
        self.enabled = false;
        self
    }
}

/// Declarative system-tray snapshot: icon name, tooltip, menu and visibility.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayState {
    pub icon: String,
    pub tooltip: String,
    pub items: Vec<TrayMenuItem>,
    pub visible: bool,
}

impl TrayState {
    pub fn new(icon: impl Into<String>, tooltip: impl Into<String>) -> Self {
        Self {
            icon: icon.into(),
            tooltip: tooltip.into(),
            items: Vec::new(),
            visible: true,
        }
    }

    pub fn with_items(mut self, items: impl Into<Vec<TrayMenuItem>>) -> Self {
        self.items = items.into();
        self
    }

    pub fn hidden(mut self) -> Self {
        self.visible = false;
        self
    }

    /// Apply a desired declarative state to the OS mirror. Returns `true` only
    /// when at least one field changed, so hosts can skip the redundant OS call.
    /// Comparison covers every field including menu order and enabled flags.
    pub fn sync(current: &mut Self, desired: &Self) -> bool {
        if current == desired {
            return false;
        }
        *current = desired.clone();
        true
    }

    /// Derive the declarative tray state from live windows: one menu item per
    /// window plus a disabled placeholder when none are open. The tooltip names
    /// the focused window so focus moves are reflected without an extra call.
    pub fn from_windows(manager: &WindowManager, icon: impl Into<String>) -> Self {
        let icon = icon.into();
        let mut items: Vec<TrayMenuItem> = manager
            .ids()
            .map(|id| {
                TrayMenuItem::new(
                    format!("window-{}", id.get()),
                    format!("Window {}", id.get()),
                )
            })
            .collect();
        if items.is_empty() {
            items.push(TrayMenuItem::new("window-none", "No windows").disabled());
        }
        let tooltip = match manager.focused() {
            Some(id) => format!("{icon} — Window {}", id.get()),
            None => icon.clone(),
        };
        Self {
            icon,
            tooltip,
            items,
            visible: true,
        }
    }
}

// ---------------------------------------------------------------------------
// Pins (REQ-548 completion condition)
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    /// PIN 1: each action maps to a distinct typed event with payload intact;
    /// collapsing variants or dropping `action_id`/`target` fails here.
    #[test]
    fn notification_action_maps_to_distinct_typed_event() {
        let cases = vec![
            (
                NotificationAction::retry("upload-7"),
                TypedEvent::NotificationRetry {
                    action_id: "upload-7".into(),
                },
            ),
            (
                NotificationAction::cancel("upload-7"),
                TypedEvent::NotificationCancel {
                    action_id: "upload-7".into(),
                },
            ),
            (
                NotificationAction::open("settings/theme"),
                TypedEvent::NotificationOpened {
                    target: "settings/theme".into(),
                },
            ),
            (
                NotificationAction::Dismiss,
                TypedEvent::NotificationDismissed,
            ),
            (
                NotificationAction::Custom {
                    name: "snooze".into(),
                },
                TypedEvent::Custom {
                    name: "snooze".into(),
                },
            ),
        ];

        for (action, expected) in cases {
            assert_eq!(TypedEvent::from(action.clone()), expected, "{action:?}");
            assert_eq!(action.to_typed_event(), expected, "{action:?}");
        }

        // Same id, different action kind must not collapse.
        assert_ne!(
            NotificationAction::retry("a").to_typed_event(),
            NotificationAction::cancel("a").to_typed_event()
        );
        // The typed event really reaches the delivery result.
        let delivery = NotificationPermission::Granted.deliver(NotificationRequest::new(
            "Sync",
            "Done",
            NotificationAction::retry("upload-7"),
        ));
        assert_eq!(
            delivery.event,
            TypedEvent::NotificationRetry {
                action_id: "upload-7".into()
            }
        );
    }

    /// PIN 2 (completion condition): denial routes to a safe in-app fallback
    /// without panic or dropped state. The typed event and every fallback field
    /// match the granted intent, and the original request is untouched.
    #[test]
    fn permission_denial_yields_safe_fallback_without_losing_state() {
        let request = NotificationRequest::new(
            "Upload failed",
            "Tap to retry",
            NotificationAction::retry("upload-7"),
        )
        .with_tone(ToastTone::Warning);
        let original = request.clone();

        let granted = NotificationPermission::Granted.deliver(request.clone());
        assert_eq!(granted.route, DeliveryRoute::Os);
        assert!(granted.in_app_notice().is_none());
        assert!(!granted.is_in_app_fallback());

        let denied = NotificationPermission::Denied.deliver(request.clone());
        // The typed action survives denial unchanged — this is the core
        // "no dropped state" assertion.
        assert_eq!(denied.event, granted.event);
        assert!(denied.is_in_app_fallback());
        let notice = denied
            .in_app_notice()
            .expect("denial must fall back in-app");
        assert_eq!(notice.title, "Upload failed");
        assert_eq!(notice.body, "Tap to retry");
        assert_eq!(notice.tone, ToastTone::Warning);
        assert_eq!(notice.action, NotificationAction::retry("upload-7"));
        assert_eq!(notice.reason, FallbackReason::PermissionDenied);
        assert_eq!(notice.message(), "Upload failed: Tap to retry");

        // `fallback()` produces the exact same safe notice and is callable
        // directly (no panic on either permission value).
        assert_eq!(&NotificationPermission::Denied.fallback(&request), notice);
        assert_eq!(
            NotificationPermission::Denied
                .fallback_with(&request, FallbackReason::Unsupported)
                .reason,
            FallbackReason::Unsupported
        );
        let _ = NotificationPermission::Granted.fallback(&request);

        // Delivering never mutates the request.
        assert_eq!(request, original);
    }

    /// PIN 3: closing a parent re-parents surviving children and moves focus;
    /// ids are never reused and closing an unknown id is a harmless no-op.
    #[test]
    fn window_close_reparents_children_moves_focus_and_never_reuses_ids() {
        let mut manager = WindowManager::new();
        let root = manager.create(None).unwrap();
        let child = manager.create(Some(root)).unwrap();
        let grandchild = manager.create(Some(child)).unwrap();
        assert_eq!((root.get(), child.get(), grandchild.get()), (1, 2, 3));
        assert!(manager.get(child).unwrap().is_child_of(root));
        assert_eq!(manager.children_of(child), vec![grandchild]);

        manager.focus(child).unwrap();
        assert_eq!(manager.focused(), Some(child));

        let report = manager.close(child).unwrap();
        assert_eq!(report.reparented, vec![grandchild]);
        assert!(report.focus_moved);
        assert!(!manager.contains(child));
        assert!(manager.get(grandchild).unwrap().is_child_of(root));
        assert_eq!(
            manager.focused(),
            Some(root),
            "focus moves to the surviving parent"
        );
        assert_eq!(manager.len(), 2);

        // Id is not recycled, and an unknown close changes nothing.
        let fresh = manager.create(None).unwrap();
        assert_ne!(fresh, child);
        assert_eq!(fresh.get(), 4);
        assert!(manager.close(child).is_none());
        assert_eq!(manager.len(), 3);
        assert!(manager.focus(child).is_err());
        assert_eq!(manager.focused(), Some(root));
    }

    /// PIN 4: reparent rejects self/cycle/unknown without mutation; re-applying
    /// the current parent is a successful no-op.
    #[test]
    fn reparent_rejects_cycles_and_unknown_without_mutation() {
        let mut manager = WindowManager::new();
        let a = manager.create(None).unwrap();
        let b = manager.create(Some(a)).unwrap();
        let c = manager.create(Some(b)).unwrap();
        let before = manager.clone();

        assert_eq!(manager.reparent(a, Some(a)), Err(WindowError::Cycle));
        assert_eq!(manager.reparent(a, Some(c)), Err(WindowError::Cycle));
        assert_eq!(
            manager.reparent(b, Some(WindowId(999))),
            Err(WindowError::UnknownParent)
        );
        assert_eq!(
            manager.reparent(WindowId(999), None),
            Err(WindowError::UnknownWindow)
        );
        assert_eq!(manager.windows, before.windows);

        // Moving c to a is legal; re-applying it is a no-op.
        assert_eq!(manager.reparent(c, Some(a)), Ok(()));
        assert!(manager.get(c).unwrap().is_child_of(a));
        assert_eq!(manager.reparent(c, Some(a)), Ok(()));
        assert!(manager.get(c).unwrap().is_child_of(a));
        assert_eq!(manager.reparent(c, None), Ok(()));
        assert!(manager.get(c).unwrap().is_root());
    }

    /// PIN 5: tray sync is exact/idempotent and detects changes in every field
    /// (icon, tooltip, visibility, menu label/enabled/order).
    #[test]
    fn tray_sync_is_exact_idempotent_and_detects_every_field() {
        let base = TrayState::new("icon-idle", "Ready").with_items(vec![
            TrayMenuItem::new("open", "Open"),
            TrayMenuItem::new("quit", "Quit"),
        ]);
        let mut current = base.clone();
        assert!(!TrayState::sync(&mut current, &base));

        let mut desired = base.clone();
        desired.icon = "icon-busy".into();
        assert!(TrayState::sync(&mut current, &desired));
        assert_eq!(current, desired);
        assert!(!TrayState::sync(&mut current, &desired));

        desired.tooltip = "Stopped".into();
        assert!(TrayState::sync(&mut current, &desired));
        desired = desired.hidden();
        assert!(TrayState::sync(&mut current, &desired));
        desired.items[1] = TrayMenuItem::new("quit", "Quit app");
        assert!(TrayState::sync(&mut current, &desired));
        desired.items[1].enabled = false;
        assert!(TrayState::sync(&mut current, &desired));
        desired.items.reverse();
        assert!(TrayState::sync(&mut current, &desired));
        assert_eq!(current, desired);
        assert!(!TrayState::sync(&mut current, &desired));
    }

    /// PIN 6: tray derives from windows; closing the last one updates menu/tooltip.
    #[test]
    fn tray_state_tracks_window_lifecycle() {
        let mut manager = WindowManager::new();
        let window = manager.create(None).unwrap();
        manager.focus(window).unwrap();
        let desired = TrayState::from_windows(&manager, "ame");
        assert_eq!(desired.items.len(), 1);
        assert_eq!(desired.items[0].id, "window-1");
        assert_eq!(desired.tooltip, "ame — Window 1");

        let mut mirror = TrayState::new("ame", "boot");
        assert!(TrayState::sync(&mut mirror, &desired));
        assert!(!TrayState::sync(
            &mut mirror,
            &TrayState::from_windows(&manager, "ame")
        ));

        manager.close(window).unwrap();
        let empty = TrayState::from_windows(&manager, "ame");
        assert_eq!(empty.items.len(), 1);
        assert!(!empty.items[0].enabled);
        assert_eq!(empty.tooltip, "ame");
        assert!(TrayState::sync(&mut mirror, &empty));
        assert_eq!(mirror, empty);
    }
}
