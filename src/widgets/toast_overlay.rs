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

impl WidgetRenderer {
    /// Push a host-owned toast onto the built-in overlay. Cap of 4 entries;
    /// oldest evicted first so a burst never floods the window.
    pub fn show_global_toast(
        &mut self,
        message: String,
        duration: std::time::Duration,
        tone: crate::notification::ToastTone,
        priority: crate::notification::ToastPriority,
        retry_action: Option<String>,
        cancel_action: Option<String>,
    ) {
        let now = self.animation_now();
        self.global_toasts.retain(|toast| toast.expires_at > now);
        let id = self.notification_next_id;
        self.notification_next_id = self.notification_next_id.wrapping_add(1).max(1);
        if self.notification_history.len() >= 30 {
            self.notification_history.pop_front();
        }
        self.notification_history.push_back(NotificationInboxEntry {
            id,
            message: message.clone(),
            tone,
            priority,
            created_at: now,
            retry_action: retry_action.clone(),
            cancel_action: cancel_action.clone(),
            acknowledged: false,
        });
        self.global_toasts.push(ToastVisual {
            message,
            tone,
            expires_at: now + duration,
            priority,
        });
        if self.global_toasts.len() > 4 {
            // Evict the lowest priority entry (oldest of those) so a burst of
            // informational spam can never displace a critical toast.
            let evict_index = self
                .global_toasts
                .iter()
                .enumerate()
                .min_by_key(|(index, toast)| (toast.priority, *index))
                .map(|(index, _)| index)
                .expect("stack non-empty at capacity");
            self.global_toasts.remove(evict_index);
        }
        self.invalidate_paint_cache();
    }

    /// Single-letter tone code painted inside the tone dot so colorblind
    /// users can distinguish toasts without color.
    fn toast_tone_glyph(tone: crate::notification::ToastTone) -> &'static str {
        match tone {
            crate::notification::ToastTone::Info => "i",
            crate::notification::ToastTone::Success => "S",
            crate::notification::ToastTone::Warning => "W",
            crate::notification::ToastTone::Error => "E",
        }
    }

    /// Tone tint color for the left strip of each toast panel.
    fn toast_accent(theme: &Theme, tone: crate::notification::ToastTone) -> Color {
        match tone {
            crate::notification::ToastTone::Info => theme.accent,
            crate::notification::ToastTone::Success => Color::from_rgba8(94, 206, 138, 255),
            crate::notification::ToastTone::Warning => Color::from_rgba8(255, 193, 7, 255),
            crate::notification::ToastTone::Error => theme.destructive_button,
        }
    }

    /// Draw stacked toasts in the top-right corner of the window.
    pub(crate) fn draw_toast_overlay(
        &mut self,
        scene: &mut Scene,
        viewport: Viewport,
        theme: &Theme,
    ) {
        if viewport.width < 40 || viewport.height < 40 {
            return;
        }
        let now = self.animation_now();
        self.global_toasts.retain(|toast| toast.expires_at > now);
        if self.global_toasts.is_empty() {
            return;
        }
        const PANEL_WIDTH: f32 = 280.0;
        const ROW_HEIGHT: f32 = 48.0;
        const MARGIN: f32 = 12.0;
        const SPACING: f32 = 8.0;
        // Leave room for the notification-center pill at the top-right.
        const TOAST_STACK_TOP: f32 = 40.0;
        let viewport_width = viewport.width as f32;
        let viewport_height = viewport.height as f32;
        let panel_width = PANEL_WIDTH.min(viewport_width - MARGIN * 2.0).max(140.0);
        let start_x = (viewport_width - panel_width - MARGIN).max(MARGIN);

        // Highest priority first; ties keep insertion order.
        let mut entries: Vec<(
            String,
            crate::notification::ToastTone,
            crate::notification::ToastPriority,
        )> = self
            .global_toasts
            .iter()
            .map(|toast| (toast.message.clone(), toast.tone, toast.priority))
            .collect();
        entries.sort_by_key(|(_, _, priority)| std::cmp::Reverse(*priority));
        for (index, (message, tone, _priority)) in entries.into_iter().enumerate() {
            let x = start_x;
            let y = TOAST_STACK_TOP + index as f32 * (ROW_HEIGHT + SPACING);
            if y + ROW_HEIGHT > viewport_height - MARGIN {
                break;
            }
            let rect = RoundedRect::new(
                f64::from(x),
                f64::from(y),
                f64::from(x + panel_width),
                f64::from(y + ROW_HEIGHT),
                8.0,
            );
            // Panel background — semi-transparent near-black panel.
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                Color::from_rgba8(17, 20, 25, 235),
                None,
                &rect,
            );
            // Tone accent strip.
            let strip = Rect::new(
                f64::from(x),
                f64::from(y),
                f64::from(x + 6.0),
                f64::from(y + ROW_HEIGHT),
            );
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                Self::toast_accent(theme, tone),
                None,
                &strip,
            );
            // Tone dot + glyph alongside the strip so colorblind users can
            // also tell tones apart.
            let dot = Rect::new(
                f64::from(x + 9.0),
                f64::from(y + ROW_HEIGHT * 0.5 - 7.0),
                f64::from(x + 23.0),
                f64::from(y + ROW_HEIGHT * 0.5 + 7.0),
            );
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                Self::toast_accent(theme, tone),
                None,
                &dot,
            );
            let glyph_color = if tone == crate::notification::ToastTone::Success
                || tone == crate::notification::ToastTone::Warning
            {
                Color::from_rgb8(17, 20, 25)
            } else {
                Color::from_rgb8(238, 242, 246)
            };
            self.draw_text_with_scroll(
                scene,
                Self::toast_tone_glyph(tone),
                x + 15.0,
                y + ROW_HEIGHT * 0.5 - 6.5,
                12.0,
                13.0,
                10.0,
                glyph_color,
                Wrap::None,
                Scroll::default(),
            );
            // Text one wrapped line.
            let primary = Color::from_rgb8(238, 242, 246);
            let text_x = x + 14.0;
            let text_width = (panel_width - 22.0).max(1.0);
            self.draw_text_with_scroll(
                scene,
                &message,
                text_x,
                y + 6.0,
                text_width,
                ROW_HEIGHT - 12.0,
                12.0,
                primary,
                Wrap::WordOrGlyph,
                Scroll::default(),
            );
        }
    }
}

impl WidgetRenderer {
    /// Toggle pill ("INBOX n") anchored to the top-right of the window.
    /// Always visible when there is history or active toasts; clicking flips
    /// the center panel open/closed.
    pub(crate) fn draw_notification_center(
        &mut self,
        scene: &mut Scene,
        viewport: Viewport,
        theme: &Theme,
    ) {
        let unread_count = self
            .notification_history
            .iter()
            .filter(|entry| !entry.acknowledged)
            .count();
        let has_context = !self.global_toasts.is_empty() || !self.notification_history.is_empty();
        const PILL_WIDTH: f32 = 96.0;
        const PILL_HEIGHT: f32 = 20.0;
        const MARGIN: f32 = 12.0;
        let vw = viewport.width as f32;
        let pill_x = (vw - PILL_WIDTH - MARGIN).max(MARGIN);
        let pill_y = MARGIN;
        self.notification_toggle_bounds = None;
        self.notification_clear_all_bounds = None;
        self.notification_ack_all_bounds = None;
        self.notification_dismiss_bounds.clear();
        self.notification_retry_bounds.clear();
        self.notification_chip_bounds.clear();
        self.notification_panel_focusables.clear();
        self.notification_dismiss_ids.clear();
        self.notification_cancel_bounds.clear();
        self.notification_cancel_bounds.clear();
        if !has_context {
            self.notification_center_open = false;
            return;
        }

        let total = self.notification_history.len();
        let pill_color = if self.notification_center_open {
            theme.accent
        } else {
            Color::from_rgba8(17, 20, 25, 235)
        };
        let pill = RoundedRect::new(
            f64::from(pill_x),
            f64::from(pill_y),
            f64::from(pill_x + PILL_WIDTH),
            f64::from(pill_y + PILL_HEIGHT),
            f64::from(PILL_HEIGHT * 0.5),
        );
        scene.fill(Fill::NonZero, Affine::IDENTITY, pill_color, None, &pill);
        let pill_text = if unread_count > 0 {
            format!("INBOX {}/{}", unread_count, total)
        } else {
            format!("INBOX {}", total)
        };
        let (text_w, text_h) = self.measure_text(&pill_text, 10.0);
        self.draw_text_with_scroll(
            scene,
            &pill_text,
            pill_x + (PILL_WIDTH - text_w) * 0.5,
            pill_y + (PILL_HEIGHT - text_h) * 0.5,
            PILL_WIDTH,
            PILL_HEIGHT,
            10.0,
            Color::from_rgb8(238, 242, 246),
            Wrap::None,
            Scroll::default(),
        );
        self.notification_toggle_bounds = Some([pill_x, pill_y, PILL_WIDTH, PILL_HEIGHT]);

        if !self.notification_center_open {
            return;
        }

        const PANEL_WIDTH: f32 = 280.0;
        const HEADER_HEIGHT: f32 = 28.0;
        const CHIPS_HEIGHT: f32 = 26.0;
        const ROW_HEIGHT: f32 = 36.0;
        const PANEL_MAX_ROWS: usize = 8;
        let panel_width = PANEL_WIDTH.min(vw - MARGIN * 2.0).max(160.0);
        let panel_x = (vw - panel_width - MARGIN).max(MARGIN);
        let rows = self.notification_history.len().min(PANEL_MAX_ROWS);
        let panel_height = HEADER_HEIGHT
            + CHIPS_HEIGHT
            + rows as f32 * ROW_HEIGHT
            + (self
                .notification_history
                .len()
                .saturating_sub(PANEL_MAX_ROWS) as f32)
                .min(1.0)
                * 0.0
            + 4.0;
        let panel_y = pill_y + PILL_HEIGHT + 8.0;
        let panel = RoundedRect::new(
            f64::from(panel_x),
            f64::from(panel_y),
            f64::from(panel_x + panel_width),
            f64::from(panel_y + panel_height),
            8.0,
        );
        scene.fill(
            Fill::NonZero,
            Affine::IDENTITY,
            Color::from_rgba8(17, 20, 25, 245),
            None,
            &panel,
        );
        scene.stroke(
            &vello::kurbo::Stroke::new(1.0),
            Affine::IDENTITY,
            Color::from_rgba8(77, 88, 98, 245),
            None,
            &panel,
        );
        // Header: title + clear all
        self.draw_text_with_scroll(
            scene,
            "Notifications",
            panel_x + 10.0,
            panel_y + 6.0,
            panel_width - 100.0,
            HEADER_HEIGHT,
            12.0,
            Color::from_rgb8(238, 242, 246),
            Wrap::None,
            Scroll::default(),
        );
        // Label and removal scope both follow the active tone filter.
        let clear_text = clear_label_for_tone_filter(self.notification_tone_filter);
        let (clear_text_w, _) = self.measure_text(&clear_text, 11.0);
        let clear_w = (clear_text_w + 16.0).max(58.0);
        let clear_x = panel_x + panel_width - clear_w - 6.0;
        self.draw_text_with_scroll(
            scene,
            &clear_text,
            clear_x + 6.0,
            panel_y + 6.0,
            clear_w - 12.0,
            HEADER_HEIGHT,
            11.0,
            Color::from_rgb8(140, 160, 230),
            Wrap::None,
            Scroll::default(),
        );
        self.notification_clear_all_bounds = Some([clear_x, panel_y, clear_w, HEADER_HEIGHT]);
        self.notification_panel_focusables
            .push(NotificationFocusItem::ClearAll);
        // "Read all" only paints when there is unread inbox content; dismissed
        // all rows stay acknowledged so the button wouldn't do anything.
        let unread_count = self
            .notification_history
            .iter()
            .filter(|entry| !entry.acknowledged)
            .count();
        if unread_count > 0 {
            let ack_x = panel_x + panel_width - 140.0;
            self.notification_panel_focusables
                .push(NotificationFocusItem::ReadAll);
            self.draw_text_with_scroll(
                scene,
                "Read all",
                ack_x + 6.0,
                panel_y + 6.0,
                64.0,
                HEADER_HEIGHT,
                11.0,
                Color::from_rgb8(140, 200, 160),
                Wrap::None,
                Scroll::default(),
            );
            self.notification_ack_all_bounds = Some([ack_x, panel_y, 64.0, HEADER_HEIGHT]);
        }

        // Filter chips row (All, Info, Success, Warning, Error with live counts).
        const CHIP_HEIGHT: f32 = 20.0;
        const CHIP_GAP: f32 = 6.0;
        let tone_masks: [(&str, crate::notification::ToastTone, u8); 4] = [
            ("Info", crate::notification::ToastTone::Info, 0b0001),
            ("Success", crate::notification::ToastTone::Success, 0b0010),
            ("Warning", crate::notification::ToastTone::Warning, 0b0100),
            ("Error", crate::notification::ToastTone::Error, 0b1000),
        ];
        let all_count = self.notification_history.len();
        let tone_counts: [usize; 4] = [
            self.notification_history
                .iter()
                .filter(|entry| entry.tone == crate::notification::ToastTone::Info)
                .count(),
            self.notification_history
                .iter()
                .filter(|entry| entry.tone == crate::notification::ToastTone::Success)
                .count(),
            self.notification_history
                .iter()
                .filter(|entry| entry.tone == crate::notification::ToastTone::Warning)
                .count(),
            self.notification_history
                .iter()
                .filter(|entry| entry.tone == crate::notification::ToastTone::Error)
                .count(),
        ];
        let tone_count = |index: usize| tone_counts[index];
        let mut chip_x = panel_x + 10.0;
        let chips_y = panel_y + HEADER_HEIGHT - 2.0;
        {
            let all_text = format!("All {all_count}");
            let (chip_w, _) = self.measure_text(&all_text, 9.0);
            let pad = 14.0;
            let bounds = [chip_x, chips_y, chip_w + pad, CHIP_HEIGHT];
            self.notification_chip_bounds.push((bounds, 0b1111));
            self.notification_panel_focusables
                .push(NotificationFocusItem::Chip(
                    self.notification_chip_bounds.len() - 1,
                ));
            let all_on = self.notification_tone_filter == 0b1111;
            let chip = RoundedRect::new(
                f64::from(chip_x),
                f64::from(chips_y),
                f64::from(chip_x + chip_w + pad),
                f64::from(chips_y + CHIP_HEIGHT),
                f64::from(CHIP_HEIGHT * 0.5),
            );
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                if all_on {
                    theme.accent
                } else {
                    Color::from_rgba8(48, 55, 66, 255)
                },
                None,
                &chip,
            );
            self.draw_text_with_scroll(
                scene,
                &all_text,
                chip_x + pad * 0.5,
                chips_y + 4.0,
                chip_w,
                CHIP_HEIGHT,
                9.0,
                Color::from_rgb8(238, 242, 246),
                Wrap::None,
                Scroll::default(),
            );
            chip_x += chip_w + pad + CHIP_GAP;
        }
        for (chip_index, (tone_label, tone, mask)) in tone_masks.into_iter().enumerate() {
            let count = tone_count(chip_index);
            let chip_text = format!("{tone_label} {count}");
            let (chip_w, _) = self.measure_text(&chip_text, 9.0);
            let pad = 14.0;
            let active = self.notification_tone_filter & mask != 0;
            let bounds = [chip_x, chips_y, chip_w + pad, CHIP_HEIGHT];
            self.notification_chip_bounds.push((bounds, mask));
            self.notification_panel_focusables
                .push(NotificationFocusItem::Chip(
                    self.notification_chip_bounds.len() - 1,
                ));
            let chip = RoundedRect::new(
                f64::from(chip_x),
                f64::from(chips_y),
                f64::from(chip_x + chip_w + pad),
                f64::from(chips_y + CHIP_HEIGHT),
                f64::from(CHIP_HEIGHT * 0.5),
            );
            scene.fill(
                Fill::NonZero,
                Affine::IDENTITY,
                if active {
                    Self::toast_accent(theme, tone)
                } else {
                    Color::from_rgba8(48, 55, 66, 255)
                },
                None,
                &chip,
            );
            self.draw_text_with_scroll(
                scene,
                &chip_text,
                chip_x + pad * 0.5,
                chips_y + 4.0,
                chip_w,
                CHIP_HEIGHT,
                9.0,
                if active {
                    Color::from_rgb8(17, 20, 25)
                } else {
                    Color::from_rgb8(238, 242, 246)
                },
                Wrap::None,
                Scroll::default(),
            );
            chip_x += chip_w + pad + CHIP_GAP;
        }

        let filter = self.notification_tone_filter;
        let mut entries: Vec<NotificationInboxEntry> = self
            .notification_history
            .iter()
            .filter(|entry| match entry.tone {
                crate::notification::ToastTone::Info => filter & 0b0001 != 0,
                crate::notification::ToastTone::Success => filter & 0b0010 != 0,
                crate::notification::ToastTone::Warning => filter & 0b0100 != 0,
                crate::notification::ToastTone::Error => filter & 0b1000 != 0,
            })
            .cloned()
            .collect();
        // Same contract as ToastQueue::take: highest priority first, ties keep
        // FIFO (declaration) order — the panel always surfaces the most urgent
        // entries, matching banner priority.
        entries.sort_by(|a, b| {
            b.priority
                .cmp(&a.priority)
                .then_with(|| a.created_at.cmp(&b.created_at))
        });
        entries.truncate(PANEL_MAX_ROWS);
        for (index, entry) in entries.into_iter().enumerate() {
            let y = panel_y + HEADER_HEIGHT + CHIPS_HEIGHT + index as f32 * ROW_HEIGHT;
            // Tone dot + glyph (colorblind-safe).
            let dot_color = Self::toast_accent(theme, entry.tone);
            let dot = Rect::new(
                f64::from(panel_x + 8.0),
                f64::from(y + ROW_HEIGHT * 0.5 - 7.0),
                f64::from(panel_x + 22.0),
                f64::from(y + ROW_HEIGHT * 0.5 + 7.0),
            );
            scene.fill(Fill::NonZero, Affine::IDENTITY, dot_color, None, &dot);
            let glyph_color = if entry.tone == crate::notification::ToastTone::Success
                || entry.tone == crate::notification::ToastTone::Warning
            {
                Color::from_rgb8(17, 20, 25)
            } else {
                Color::from_rgb8(238, 242, 246)
            };
            self.draw_text_with_scroll(
                scene,
                Self::toast_tone_glyph(entry.tone),
                panel_x + 12.5,
                y + ROW_HEIGHT * 0.5 - 6.5,
                12.0,
                13.0,
                10.0,
                glyph_color,
                Wrap::None,
                Scroll::default(),
            );
            let now_for_age = self.animation_now();
            let age_secs = now_for_age
                .saturating_duration_since(entry.created_at)
                .as_secs();
            let age = if age_secs < 60 {
                format!("{}s", age_secs)
            } else {
                format!("{}m", age_secs / 60)
            };
            let mut marker = String::new();
            if entry.priority >= crate::notification::ToastPriority::High {
                marker.push('!');
                marker.push(' ');
            }
            let row_text = format!("{marker}{}", entry.message);
            self.draw_text_with_scroll(
                scene,
                &row_text,
                panel_x + 20.0,
                y + 4.0,
                panel_width
                    - match (entry.retry_action.is_some(), entry.cancel_action.is_some()) {
                        (true, true) => 170.0,
                        (true, false) | (false, true) => 118.0,
                        (false, false) => 80.0,
                    },
                ROW_HEIGHT - 8.0,
                11.0,
                Color::from_rgb8(222, 228, 236),
                Wrap::WordOrGlyph,
                Scroll::default(),
            );
            self.draw_text_with_scroll(
                scene,
                &age,
                panel_x + panel_width - 66.0,
                y + 10.0,
                34.0,
                ROW_HEIGHT - 12.0,
                10.0,
                Color::from_rgb8(150, 158, 168),
                Wrap::None,
                Scroll::default(),
            );
            if entry.cancel_action.is_some() {
                let cancel_x = panel_x + panel_width - 118.0;
                let cancel_bounds = [cancel_x, y + 4.0, 46.0, ROW_HEIGHT - 8.0];
                self.notification_cancel_bounds.push((
                    cancel_bounds,
                    entry.cancel_action.clone().expect("is_some checked"),
                ));
                self.notification_panel_focusables
                    .push(NotificationFocusItem::Cancel(
                        self.notification_cancel_bounds.len() - 1,
                    ));
                let cancel = RoundedRect::new(
                    f64::from(cancel_x),
                    f64::from(y + 4.0),
                    f64::from(cancel_x + 46.0),
                    f64::from(y + ROW_HEIGHT - 4.0),
                    4.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    Color::from_rgba8(64, 48, 48, 255),
                    None,
                    &cancel,
                );
                let (cancel_w, cancel_h) = self.measure_text("Cancel", 10.0);
                self.draw_text_with_scroll(
                    scene,
                    "Cancel",
                    cancel_x + (46.0 - cancel_w) * 0.5,
                    y + (ROW_HEIGHT - cancel_h) * 0.5,
                    46.0,
                    ROW_HEIGHT,
                    10.0,
                    Color::from_rgb8(255, 205, 200),
                    Wrap::None,
                    Scroll::default(),
                );
            }
            if entry.retry_action.is_some() {
                let retry_x = panel_x + panel_width - 66.0;
                let retry_bounds = [retry_x, y + 4.0, 44.0, ROW_HEIGHT - 8.0];
                self.notification_retry_bounds.push((
                    retry_bounds,
                    entry.retry_action.clone().expect("is_some checked"),
                ));
                self.notification_panel_focusables
                    .push(NotificationFocusItem::Retry(
                        self.notification_retry_bounds.len() - 1,
                    ));
                let retry = RoundedRect::new(
                    f64::from(retry_x),
                    f64::from(y + 4.0),
                    f64::from(retry_x + 44.0),
                    f64::from(y + ROW_HEIGHT - 4.0),
                    4.0,
                );
                scene.fill(
                    Fill::NonZero,
                    Affine::IDENTITY,
                    Color::from_rgba8(48, 55, 66, 255),
                    None,
                    &retry,
                );
                let (retry_w, retry_h) = self.measure_text("Retry", 10.0);
                self.draw_text_with_scroll(
                    scene,
                    "Retry",
                    retry_x + (44.0 - retry_w) * 0.5,
                    y + (ROW_HEIGHT - retry_h) * 0.5,
                    44.0,
                    ROW_HEIGHT,
                    10.0,
                    Color::from_rgb8(238, 242, 246),
                    Wrap::None,
                    Scroll::default(),
                );
            }
            // Per-row dismiss ×
            let x_x = panel_x + panel_width - 22.0;
            let x_bounds = [x_x, y, 18.0, ROW_HEIGHT];
            self.notification_dismiss_bounds.push(x_bounds);
            self.notification_dismiss_ids.push(entry.id);
            self.notification_panel_focusables
                .push(NotificationFocusItem::Dismiss(
                    self.notification_dismiss_bounds.len() - 1,
                ));
            self.draw_text_with_scroll(
                scene,
                "×",
                x_x + 3.0,
                y + 4.0,
                12.0,
                ROW_HEIGHT - 8.0,
                13.0,
                Color::from_rgb8(200, 210, 220),
                Wrap::None,
                Scroll::default(),
            );
        }
        if Self::entries_is_empty(self) {
            self.draw_text_with_scroll(
                scene,
                "No matching notifications",
                panel_x + 10.0,
                panel_y + HEADER_HEIGHT + CHIPS_HEIGHT + 10.0,
                panel_width,
                ROW_HEIGHT,
                11.0,
                Color::from_rgb8(150, 158, 168),
                Wrap::None,
                Scroll::default(),
            );
        }
        if self.notification_history.len() > PANEL_MAX_ROWS {
            let overflow = format!(
                "+ {} more",
                self.notification_history.len() - PANEL_MAX_ROWS
            );
            self.draw_text_with_scroll(
                scene,
                &overflow,
                panel_x + 10.0,
                panel_y + HEADER_HEIGHT + CHIPS_HEIGHT + PANEL_MAX_ROWS as f32 * ROW_HEIGHT - 2.0,
                panel_width,
                14.0,
                10.0,
                Color::from_rgb8(150, 158, 168),
                Wrap::None,
                Scroll::default(),
            );
        }
        // Draw the focus ring on top of everything else in the panel when
        // keyboard/aria focus has landed on one of its items.
        if let Some(index) = self.notification_panel_focus
            && let Some(bounds) = self.notification_focus_bounds(index)
        {
            let ring = RoundedRect::new(
                f64::from(bounds[0] - 2.0),
                f64::from(bounds[1] - 2.0),
                f64::from(bounds[0] + bounds[2] + 4.0),
                f64::from(bounds[1] + bounds[3] + 4.0),
                f64::from((bounds[3] + 4.0).min(18.0) * 0.5),
            );
            scene.stroke(
                &vello::kurbo::Stroke::new(2.0),
                Affine::IDENTITY,
                theme.accent,
                None,
                &ring,
            );
        }
    }

    fn entries_is_empty(renderer: &WidgetRenderer) -> bool {
        let filter = renderer.notification_tone_filter;
        !renderer
            .notification_history
            .iter()
            .any(|entry| match entry.tone {
                crate::notification::ToastTone::Info => filter & 0b0001 != 0,
                crate::notification::ToastTone::Success => filter & 0b0010 != 0,
                crate::notification::ToastTone::Warning => filter & 0b0100 != 0,
                crate::notification::ToastTone::Error => filter & 0b1000 != 0,
            })
    }

    /// Whether the notification center panel is open.
    fn notification_focus_bounds(&self, index: usize) -> Option<[f32; 4]> {
        match self.notification_panel_focusables.get(index)? {
            NotificationFocusItem::Chip(i) => self
                .notification_chip_bounds
                .get(*i)
                .map(|(bounds, _)| *bounds),
            NotificationFocusItem::ClearAll => self.notification_clear_all_bounds,
            NotificationFocusItem::ReadAll => self.notification_ack_all_bounds,
            NotificationFocusItem::Retry(i) => self
                .notification_retry_bounds
                .get(*i)
                .map(|(bounds, _)| *bounds),
            NotificationFocusItem::Cancel(i) => self
                .notification_cancel_bounds
                .get(*i)
                .map(|(bounds, _)| *bounds),
            NotificationFocusItem::Dismiss(i) => self.notification_dismiss_bounds.get(*i).copied(),
        }
    }

    /// The focused panel item itself (for headless assertions).
    pub(crate) fn notification_panel_focus_item(&self) -> Option<NotificationFocusItem> {
        self.notification_panel_focusables
            .get(self.notification_panel_focus?)
            .copied()
    }

    /// Moves the panel focus one step in `direction` (positive = forward),
    /// wrapping around. Returns true when focus moved.
    pub(crate) fn notification_panel_move(&mut self, direction: i32) -> bool {
        let count = self.notification_panel_focusables.len();
        if count == 0 {
            return false;
        }
        let next = match self.notification_panel_focus {
            None => {
                if direction >= 0 {
                    0
                } else {
                    count - 1
                }
            }
            Some(current) => (current as i32 + direction).rem_euclid(count as i32) as usize,
        };
        self.notification_panel_focus = Some(next);
        true
    }

    /// Activates the focused panel item (chip reset/toggle, clear-all,
    /// read-all, row dismiss, or row Retry/Cancel action re-dispatch).
    pub(crate) fn notification_panel_activate_focused(
        &mut self,
    ) -> Option<NotificationPanelAction> {
        let index = self.notification_panel_focus?;
        let item = *self.notification_panel_focusables.get(index)?;
        match item {
            NotificationFocusItem::Chip(chip_index) => {
                let mask = self
                    .notification_chip_bounds
                    .get(chip_index)
                    .map(|(_, mask)| *mask)?;
                if mask == 0b1111 {
                    self.notification_tone_filter = 0b1111;
                } else {
                    self.notification_tone_filter ^= mask;
                }
                Some(NotificationPanelAction::ChipToggled)
            }
            NotificationFocusItem::ClearAll => {
                self.remove_notifications_matching_filter();
                self.notification_panel_focus = None;
                self.notification_center_open = false;
                Some(NotificationPanelAction::Cleared)
            }
            NotificationFocusItem::ReadAll => {
                for entry in &mut self.notification_history {
                    entry.acknowledged = true;
                }
                Some(NotificationPanelAction::AcknowledgedAll)
            }
            NotificationFocusItem::Dismiss(row_index) => {
                let id = self.notification_dismiss_ids.get(row_index).copied()?;
                if let Some(entry) = self
                    .notification_history
                    .iter_mut()
                    .find(|entry| entry.id == id)
                {
                    entry.acknowledged = true;
                }
                self.notification_history.retain(|entry| entry.id != id);
                Some(NotificationPanelAction::DismissedRow)
            }
            NotificationFocusItem::Retry(row_index) => {
                let action_id = self.notification_retry_bounds.get(row_index)?.1.clone();
                Some(NotificationPanelAction::Retry(action_id))
            }
            NotificationFocusItem::Cancel(row_index) => {
                let action_id = self.notification_cancel_bounds.get(row_index)?.1.clone();
                Some(NotificationPanelAction::Cancel(action_id))
            }
        }
    }

    // Kept for call sites that still use the chip-focus helpers;
    // they forward to the unified panel focus model.
    pub(crate) fn notification_chip_focus(&self) -> Option<usize> {
        match self.notification_panel_focus {
            Some(index) => match self.notification_panel_focusables.get(index)? {
                NotificationFocusItem::Chip(chip_index) => Some(*chip_index),
                _ => None,
            },
            None => None,
        }
    }

    /// Removes only the entries whose tone is included in the active filter,
    /// matching the "clear shown" / "clear {tone}" button label.
    fn remove_notifications_matching_filter(&mut self) {
        let mask = self.notification_tone_filter;
        self.notification_history.retain(|entry| {
            let bit = match entry.tone {
                crate::notification::ToastTone::Info => 0b0001,
                crate::notification::ToastTone::Success => 0b0010,
                crate::notification::ToastTone::Warning => 0b0100,
                crate::notification::ToastTone::Error => 0b1000,
            };
            mask & bit == 0
        });
    }

    /// Whether the notification center panel is open.
    pub(crate) fn notification_center_is_open(&self) -> bool {
        self.notification_center_open
    }

    /// Number of entries in the paint-side inbox.
    pub(crate) fn notification_history_count(&self) -> usize {
        self.notification_history.len()
    }

    /// Close the notification center (Escape).
    pub fn close_notification_center(&mut self) -> bool {
        let was_open = self.notification_center_open;
        self.notification_center_open = false;
        self.notification_panel_focus = None;
        self.notification_panel_focusables.clear();
        was_open
    }

    /// Returns the cancel action id when the click lands on a row's Cancel
    /// button, else None. Call this before `notification_center_retry_hit`.
    pub fn notification_center_cancel_hit(&self, x: f64, y: f64) -> Option<String> {
        self.notification_cancel_bounds
            .iter()
            .find(|(bounds, _)| {
                x >= f64::from(bounds[0])
                    && x < f64::from(bounds[0] + bounds[2])
                    && y >= f64::from(bounds[1])
                    && y < f64::from(bounds[1] + bounds[3])
            })
            .map(|(_, action_id)| action_id.clone())
    }

    /// Returns the retry action id when the click lands on a row's Retry
    /// button, else None. Call this before `notification_center_consume_click`.
    pub fn notification_center_retry_hit(&self, x: f64, y: f64) -> Option<String> {
        self.notification_retry_bounds
            .iter()
            .find(|(bounds, _)| {
                x >= f64::from(bounds[0])
                    && x < f64::from(bounds[0] + bounds[2])
                    && y >= f64::from(bounds[1])
                    && y < f64::from(bounds[1] + bounds[3])
            })
            .map(|(_, action_id)| action_id.clone())
    }

    /// The currently focused tone filter chip, if the panel is open and the
    /// user navigated onto one. Reset to `None` when the panel closes.
    /// Tone filter bitmask (All = 0b1111). Used by headless tests to assert
    /// keyboard toggling matches click toggling.
    pub(crate) fn notification_tone_filter(&self) -> u8 {
        self.notification_tone_filter
    }

    /// Click routing for the notification center. Returns true if the click
    /// was consumed (toggle, dismiss row, or clear-all).
    pub fn notification_center_consume_click(&mut self, x: f64, y: f64) -> bool {
        let contains = |bounds: &[f32; 4]| {
            x >= f64::from(bounds[0])
                && x < f64::from(bounds[0] + bounds[2])
                && y >= f64::from(bounds[1])
                && y < f64::from(bounds[1] + bounds[3])
        };
        // Filter chips first: All resets to all tones; tone chips toggle bits.
        let chip_hit = self
            .notification_chip_bounds
            .iter()
            .position(|(bounds, _)| contains(bounds));
        if let Some(index) = chip_hit {
            self.notification_panel_focus = None;
            let mask = self.notification_chip_bounds[index].1;
            if mask == 0b1111 {
                self.notification_tone_filter = 0b1111;
            } else {
                self.notification_tone_filter ^= mask;
            }
            return true;
        }
        if self
            .notification_toggle_bounds
            .as_ref()
            .is_some_and(contains)
        {
            self.notification_center_open = !self.notification_center_open;
            self.notification_panel_focus = None;
            return true;
        }
        if self
            .notification_clear_all_bounds
            .as_ref()
            .is_some_and(contains)
        {
            self.remove_notifications_matching_filter();
            self.notification_center_open = false;
            self.notification_panel_focus = None;
            return true;
        }
        if self
            .notification_ack_all_bounds
            .as_ref()
            .is_some_and(contains)
        {
            for entry in &mut self.notification_history {
                entry.acknowledged = true;
            }
            return true;
        }
        // Dismiss-row hit areas are in display order (newest first); remove
        // the matching entry from the back of the underlying deque.
        let row_index = self.notification_dismiss_bounds.iter().position(contains);
        if let Some(index) = row_index
            && let Some(id) = self.notification_dismiss_ids.get(index).copied()
        {
            // Acknowledge the row before eviction so the renderer's state model keeps a
            // coherent "read/unread" view (an empty inbox is a clean unread view).
            if let Some(entry) = self
                .notification_history
                .iter_mut()
                .find(|entry| entry.id == id)
            {
                entry.acknowledged = true;
            }
            self.notification_history.retain(|entry| entry.id != id);
            return true;
        }
        false
    }
}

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
