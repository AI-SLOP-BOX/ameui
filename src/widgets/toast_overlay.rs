//! Built-in window-level toast overlay (REQ-265 phase 2).
//!
//! The renderer owns a small bounded FIFO of `ToastVisual` entries fed by
//! `.ame`-side `.toast(...)` proposals (forwarded by the window runtime as
//! `AmeEvent::ToastProposed`). The overlay paints above every widget and
//! below nothing: toasts live for `ToastEntry::duration` (or pruned at
//! capacity) and vanish silently when expired.

use super::*;

/// One on-screen toast.
pub(crate) struct ToastVisual {
    pub(crate) message: String,
    pub(crate) tone: crate::notification::ToastTone,
    pub(crate) expires_at: Instant,
    pub(crate) priority: crate::notification::ToastPriority,
}

/// One entry in the in-memory notification inbox (what the window painted).
#[derive(Clone)]
pub(crate) struct NotificationInboxEntry {
    pub(crate) id: u64,
    pub(crate) message: String,
    pub(crate) tone: crate::notification::ToastTone,
    pub(crate) priority: crate::notification::ToastPriority,
    pub(crate) created_at: Instant,
    pub(crate) retry_action: Option<String>,
    pub(crate) cancel_action: Option<String>,
    /// Whether the user has acknowledged this entry (visible row marked read).
    pub(crate) acknowledged: bool,
}

/// One focusable element inside the open notification inbox panel.
/// Order matches paint order (header → chips → rows) for linear navigation.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum NotificationFocusItem {
    /// Index into `notification_chip_bounds` (0 = All, 1..=4 = tones).
    Chip(usize),
    /// "Clear all" button in the header.
    ClearAll,
    /// "Read all" button (only painted when unread entries exist).
    ReadAll,
    /// Index into `notification_retry_bounds`.
    Retry(usize),
    /// Index into `notification_cancel_bounds`.
    Cancel(usize),
    /// Index into `notification_dismiss_bounds`.
    Dismiss(usize),
}

/// What the focused item triggered, for the window pump to finish.
#[derive(Clone, PartialEq, Eq, Debug)]
pub(crate) enum NotificationPanelAction {
    /// A chip was toggled (no host event needed).
    ChipToggled,
    /// The inbox was emptied and the panel closed.
    Cleared,
    /// All unread entries were acknowledged.
    AcknowledgedAll,
    /// A row was dismissed inline (no host event).
    DismissedRow,
    /// The host must re-invoke the named action via `AmeEvent::NotificationRetry`.
    Retry(String),
    /// The host must re-invoke the named action via `AmeEvent::NotificationCancel`.
    Cancel(String),
}

#[path = "toast_overlay/pa01.rs"]
mod pa01;

#[path = "toast_overlay/pb01.rs"]
mod pb01;
#[path = "toast_overlay/pb02.rs"]
mod pb02;

/// Label for the notification-center clear button, scoped to the active
/// tone-filter bitmask. Single-tone filters get a named button; mixed
/// non-`All` filters read "Clear shown"; the unfiltered `All` mask keeps
/// the long-standing "Clear all".
fn clear_label_for_tone_filter(filter: u8) -> String {
    if filter == 0b1111 {
        return "Clear all".to_owned();
    }
    match filter {
        0b0001 => "Clear Info".to_owned(),
        0b0010 => "Clear Success".to_owned(),
        0b0100 => "Clear Warning".to_owned(),
        0b1000 => "Clear Error".to_owned(),
        _ => "Clear shown".to_owned(),
    }
}
