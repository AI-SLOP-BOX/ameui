use super::*;

impl WidgetRenderer {
    pub(crate) fn filtered_notification_count(&self) -> usize {
        let filter = self.notification_tone_filter;
        self.notification_history
            .iter()
            .filter(|entry| match entry.tone {
                crate::notification::ToastTone::Info => filter & 0b0001 != 0,
                crate::notification::ToastTone::Success => filter & 0b0010 != 0,
                crate::notification::ToastTone::Warning => filter & 0b0100 != 0,
                crate::notification::ToastTone::Error => filter & 0b1000 != 0,
            })
            .count()
    }

    pub(crate) fn entries_is_empty(renderer: &WidgetRenderer) -> bool {
        renderer.filtered_notification_count() == 0
    }

    /// Whether the notification center panel is open.
    pub(crate) fn notification_focus_bounds(&self, index: usize) -> Option<[f32; 4]> {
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
    pub(crate) fn remove_notifications_matching_filter(&mut self) {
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
