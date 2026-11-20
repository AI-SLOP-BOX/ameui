use super::*;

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
}
