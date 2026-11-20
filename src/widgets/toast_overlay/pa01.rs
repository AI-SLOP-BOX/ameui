use super::*;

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
    pub(crate) fn toast_tone_glyph(tone: crate::notification::ToastTone) -> &'static str {
        match tone {
            crate::notification::ToastTone::Info => "i",
            crate::notification::ToastTone::Success => "S",
            crate::notification::ToastTone::Warning => "W",
            crate::notification::ToastTone::Error => "E",
        }
    }

    /// Tone tint color for the left strip of each toast panel.
    pub(crate) fn toast_accent(theme: &Theme, tone: crate::notification::ToastTone) -> Color {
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
