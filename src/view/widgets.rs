use super::*;

/// Controls which press paths fire when a button is activated (#131).
///
/// By default ([`ButtonPressHandling::Both`]), clicking a button invokes its
/// local `on_press` closure **and** delivers `AmeEvent::ButtonClicked` plus
/// `AmeEvent::ActionInvoked` (when `action_id` is set). Use `LocalOnly` or
/// `ActionOnly` to suppress double-delivery when both paths are attached.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ButtonPressHandling {
    /// Invoke `on_press`, `AmeEvent::ButtonClicked`, and `AmeEvent::ActionInvoked`.
    #[default]
    Both,
    /// Invoke only the local `on_press` closure; suppress `ButtonClicked` and `ActionInvoked`.
    LocalOnly,
    /// Deliver `AmeEvent::ButtonClicked` / `ActionInvoked` only; suppress `on_press`.
    ActionOnly,
}

/// A Rust button declaration. Its callback stays outside the shared UI tree.
///
/// Note: by default a button with both `on_press` and `action_id` fires all
/// three paths (`on_press`, `AmeEvent::ButtonClicked`, and
/// `AmeEvent::ActionInvoked`). Call [`Self::press_handling`] to opt into
/// `LocalOnly` or `ActionOnly`.
pub struct ButtonView {
    pub(crate) label: String,
    pub(crate) icon_name: Option<String>,
    pub(crate) content: Option<Box<View>>,
    pub(crate) tone: ButtonTone,
    pub(crate) custom_radius: Option<f32>,
    pub(crate) custom_padding: Option<f32>,
    pub(crate) custom_background: Option<String>,
    pub(crate) custom_border: Option<String>,
    pub(crate) custom_text_color: Option<String>,
    pub(crate) size: ButtonSize,
    pub(crate) tooltip: Option<String>,
    pub(crate) shortcut_hint: Option<String>,
    pub(crate) disabled: bool,
    pub(crate) loading: bool,
    pub(crate) action_id: Option<String>,
    pub(crate) action_value: Option<String>,
    pub(crate) selection_group: Option<String>,
    pub(crate) selection_key: Option<String>,
    pub(crate) selected: bool,
    pub(crate) sort_field_binding: Option<String>,
    pub(crate) sort_descending_binding: Option<String>,
    pub(crate) swatch_color: Option<String>,
    /// Scale applied to the button body while pressed (e.g. `0.97`).
    pub(crate) press_scale: Option<f32>,
    pub(crate) press_handling: ButtonPressHandling,
    pub(crate) on_press: Option<Box<dyn FnMut(PressEvent)>>,
}

/// A numeric field with −/+ buttons bound to a Float state.
pub struct StepperView {
    pub(crate) value: f32,
    pub(crate) step: f32,
    pub(crate) min: f32,
    pub(crate) max: f32,
    pub(crate) disabled: bool,
    pub(crate) action_id: Option<String>,
    pub(crate) on_change: Option<Box<dyn FnMut(f32)>>,
}

impl StepperView {
    pub fn new(value: f32, step: f32, min: f32, max: f32) -> Self {
        Self {
            value,
            step: if step.is_finite() && step > 0.0 {
                step
            } else {
                1.0
            },
            min: min.min(max),
            max,
            disabled: false,
            action_id: None,
            on_change: None,
        }
    }

    /// Names the change action in the language-neutral tree.
    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }

    /// Receives each adjusted value while buttons are pressed.
    pub fn on_change(mut self, action: impl FnMut(f32) + 'static) -> Self {
        self.on_change = Some(Box::new(action));
        self
    }

    /// Prevents pointer and keyboard activation while staying visible.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// Page controls bound to an Int `page` state (1-based) and a total count.
/// ◀/▶ buttons deliver `page-1`/`page+1` values through the binding-update
/// pipeline; the indicator shows `page / total`.
pub struct PaginationView {
    pub(crate) page: i64,
    pub(crate) total_pages: i64,
    pub(crate) action_id: Option<String>,
}

impl PaginationView {
    pub fn new(page: i64, total_pages: i64) -> Self {
        Self {
            page,
            total_pages: total_pages.max(1),
            action_id: None,
        }
    }

    /// Names the change action in the language-neutral tree.
    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }
}

/// A collapsible section: clicking the header toggles the body. The open
/// state is node-scoped, so sibling sections stay independent.
pub struct AccordionView {
    pub(crate) header: String,
    pub(crate) body: Box<View>,
    pub(crate) expanded: bool,
}

impl AccordionView {
    pub fn new(header: impl Into<String>, body: impl Into<View>) -> Self {
        Self {
            header: header.into(),
            body: Box::new(body.into()),
            expanded: false,
        }
    }

    /// Opens the section by default.
    pub fn expanded(mut self, expanded: bool) -> Self {
        self.expanded = expanded;
        self
    }
}

/// A compact status pill for counts, labels, and states.
pub struct BadgeView {
    pub(crate) text: String,
    pub(crate) tone: BadgeTone,
}

impl BadgeView {
    pub fn new(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            tone: BadgeTone::default(),
        }
    }

    /// Selects the badge's semantic treatment.
    pub fn tone(mut self, tone: BadgeTone) -> Self {
        self.tone = tone;
        self
    }
}

/// A month calendar bound to an ISO `YYYY-MM-DD` String state.
pub struct DatePickerView {
    pub(crate) date: String,
    pub(crate) action_id: Option<String>,
    pub(crate) on_change: Option<Box<dyn FnMut(String)>>,
}

impl DatePickerView {
    pub fn new(date: impl Into<String>) -> Self {
        Self {
            date: date.into(),
            action_id: None,
            on_change: None,
        }
    }

    /// Names the change action in the language-neutral tree.
    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }

    /// Receives each selected `YYYY-MM-DD` value.
    pub fn on_change(mut self, action: impl FnMut(String) + 'static) -> Self {
        self.on_change = Some(Box::new(action));
        self
    }
}

/// Parses `YYYY-MM-DD` into `(year, month 1-12, day 1-31)` with real
/// calendar validation (month lengths, leap years).
pub fn parse_iso_date(date: &str) -> Option<(i32, u32, u32)> {
    let mut parts = date.split('-');
    let year: i32 = parts.next()?.parse().ok()?;
    let month: u32 = parts.next()?.parse().ok()?;
    let day: u32 = parts.next()?.parse().ok()?;
    if parts.next().is_some() || !(1..=12).contains(&month) || !(-999_999..=999_999).contains(&year)
    {
        return None;
    }
    let days_in_month = days_in_month(year, month);
    if !(1..=days_in_month).contains(&day) {
        return None;
    }
    Some((year, month, day))
}

/// Number of days in `month` (1-12) of `year`, honoring leap years.
pub fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap_year(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Gregorian leap-year rule.
pub fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

/// Formats `(year, month, day)` as `YYYY-MM-DD` (zero-padded).
pub fn iso_date(year: i32, month: u32, day: u32) -> String {
    format!("{year:04}-{month:02}-{day:02}")
}

/// A hue/saturation/value color picker bound to a `#RRGGBB` String state.
pub struct ColorPickerView {
    pub(crate) color: String,
    pub(crate) action_id: Option<String>,
    pub(crate) on_change: Option<Box<dyn FnMut(String)>>,
    pub(crate) on_release: Option<Box<dyn FnMut(String)>>,
}

impl ColorPickerView {
    pub fn new(color: impl Into<String>) -> Self {
        Self {
            color: color.into(),
            action_id: None,
            on_change: None,
            on_release: None,
        }
    }

    /// Names the change action in the language-neutral tree.
    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }

    /// Receives each picked `#RRGGBB` value while the pointer drags.
    pub fn on_change(mut self, action: impl FnMut(String) + 'static) -> Self {
        self.on_change = Some(Box::new(action));
        self
    }

    /// Receives the committed `#RRGGBB` value once per gesture end.
    pub fn on_release(mut self, action: impl FnMut(String) + 'static) -> Self {
        self.on_release = Some(Box::new(action));
        self
    }
}

/// A page in a controlled tab view. Only the selected page is placed in the
/// built tree; its keyed identity prevents state from migrating between pages.
pub struct TabPage {
    pub(crate) id: String,
    pub(crate) label: String,
    pub(crate) content: View,
}

impl TabPage {
    pub fn new(id: impl Into<String>, label: impl Into<String>, content: impl Into<View>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            content: content.into(),
        }
    }
}

/// Builds a tab bar and its selected page from portable button actions.
pub struct TabsView {
    pub(crate) selected: String,
    pub(crate) action_id: String,
    pub(crate) pages: Vec<TabPage>,
}

impl TabsView {
    pub fn new(selected: impl Into<String>, action_id: impl Into<String>) -> Self {
        Self {
            selected: selected.into(),
            action_id: action_id.into(),
            pages: Vec::new(),
        }
    }

    pub fn page(mut self, page: TabPage) -> Self {
        self.pages.push(page);
        self
    }

    pub fn into_view(self) -> Result<View, String> {
        if self.action_id.is_empty() || self.pages.is_empty() {
            return Err("TabsView requires an action ID and at least one page".to_owned());
        }
        let mut ids = HashSet::new();
        for page in &self.pages {
            if page.id.is_empty()
                || page.id.len() > 128
                || !page
                    .id
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"_-".contains(&byte))
            {
                return Err("tab IDs must be 1–128 ASCII letters, digits, `_`, or `-`".to_owned());
            }
            if !ids.insert(page.id.as_str()) {
                return Err(format!("duplicate tab ID `{}`", page.id));
            }
        }
        let active_index = self
            .pages
            .iter()
            .position(|page| page.id == self.selected)
            .ok_or_else(|| format!("selected tab `{}` does not exist", self.selected))?;
        let buttons = self
            .pages
            .iter()
            .map(|page| {
                let button = ButtonView::new(&page.label)
                    .small()
                    .action_id(&self.action_id)
                    .action_value(&page.id);
                View::Button(if page.id == self.selected {
                    button.primary()
                } else {
                    button.secondary()
                })
            })
            .collect();
        let active = self
            .pages
            .into_iter()
            .nth(active_index)
            .ok_or_else(|| "selected tab disappeared while building TabsView".to_owned())?;
        Ok(View::Stack {
            axis: StackAxis::Vertical,
            spacing: 12,
            children: vec![
                View::Stack {
                    axis: StackAxis::Horizontal,
                    spacing: 6,
                    children: buttons,
                },
                View::ForEach(vec![(StableKey::String(self.selected), active.content)]),
            ],
        })
    }
}

/// Semantic treatment for a compact status badge.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BadgeTone {
    #[default]
    Neutral,
    Primary,
    Destructive,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ButtonTone {
    #[default]
    Primary,
    Secondary,
    Destructive,
    /// Transparent surface with restrained hover and pressed overlays.
    Ghost,
    /// Reveals icon or label on hover/focus over artwork without covering it.
    Overlay,
}

/// A compact, standard, or prominent button density.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ButtonSize {
    Small,
    #[default]
    Regular,
    Large,
}

impl ButtonView {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            icon_name: None,
            content: None,
            tone: ButtonTone::Primary,
            custom_radius: None,
            custom_padding: None,
            custom_background: None,
            custom_border: None,
            custom_text_color: None,
            size: ButtonSize::Regular,
            tooltip: None,
            shortcut_hint: None,
            disabled: false,
            loading: false,
            action_id: None,
            action_value: None,
            selection_group: None,
            selection_key: None,
            selected: false,
            sort_field_binding: None,
            sort_descending_binding: None,
            swatch_color: None,
            press_scale: None,
            press_handling: ButtonPressHandling::Both,
            on_press: None,
        }
    }

    /// Sink the button to `min_scale` while pressed (`1.0` at rest).
    pub fn press_scale(mut self, min_scale: f32) -> Self {
        self.press_scale = Some(min_scale);
        self
    }

    /// Configure whether activation fires `on_press`, `ActionInvoked`/`ButtonClicked`,
    /// or both (#131). Defaults to [`ButtonPressHandling::Both`].
    pub fn press_handling(mut self, mode: ButtonPressHandling) -> Self {
        self.press_handling = mode;
        self
    }

    pub fn primary(mut self) -> Self {
        self.tone = ButtonTone::Primary;
        self
    }

    pub fn secondary(mut self) -> Self {
        self.tone = ButtonTone::Secondary;
        self
    }

    pub fn destructive(mut self) -> Self {
        self.tone = ButtonTone::Destructive;
        self
    }

    /// Uses a transparent surface with a restrained hover and pressed overlay.
    pub fn ghost(mut self) -> Self {
        self.tone = ButtonTone::Ghost;
        self
    }

    /// Reveals an icon or label on hover/focus over artwork without covering it.
    pub fn overlay(mut self) -> Self {
        self.tone = ButtonTone::Overlay;
        self
    }

    pub fn small(mut self) -> Self {
        self.size = ButtonSize::Small;
        self
    }

    pub fn large(mut self) -> Self {
        self.size = ButtonSize::Large;
        self
    }

    /// Shows a built-in Ame icon beside the label. Passing the icon name as
    /// the label renders an icon-only button whose accessible name is the
    /// icon identity. Unknown names fail tree validation.
    pub fn icon(mut self, name: impl Into<String>) -> Self {
        self.icon_name = Some(name.into());
        self
    }

    /// Replaces the visible label with an arbitrary presentational view while
    /// keeping `label` as the button's accessible name. The child should not
    /// contain independent interactive controls; the button owns the hit target.
    pub fn content(mut self, content: impl Into<View>) -> Self {
        self.content = Some(Box::new(content.into()));
        self
    }

    /// Formats a tooltip string with an optional keyboard shortcut hint.
    /// Returns `None` when neither is provided.
    pub fn format_tooltip_with_shortcut(
        tooltip: Option<&str>,
        shortcut_hint: Option<&str>,
    ) -> Option<String> {
        let hint = shortcut_hint.map(str::trim).filter(|s| !s.is_empty());
        let tip = tooltip.map(str::trim).filter(|s| !s.is_empty());
        match (tip, hint) {
            (Some(t), Some(h)) => Some(format!("{t}  ({h})")),
            (Some(t), None) => Some(t.to_owned()),
            (None, Some(h)) => Some(h.to_owned()),
            (None, None) => None,
        }
    }

    /// Shows a delayed hover tooltip for this button.
    pub fn tooltip(mut self, text: impl Into<String>) -> Self {
        let tip = text.into();
        self.tooltip = match self.shortcut_hint.as_deref() {
            Some(hint) => Self::format_tooltip_with_shortcut(Some(tip.as_str()), Some(hint)),
            None => Some(tip),
        };
        self
    }

    /// Attaches a keyboard shortcut hint to this button's tooltip
    /// (for example `"Ctrl+Alt+Shift+1"`).
    ///
    /// Safe to call before or after [`Self::tooltip`]; an empty or
    /// whitespace-only hint is ignored. Existing buttons that do not call
    /// `shortcut_hint` remain unchanged (#1037).
    pub fn shortcut_hint(mut self, hint: impl Into<String>) -> Self {
        let hint = hint.into();
        let trimmed = hint.trim();
        if !trimmed.is_empty() {
            let prev_suffix = self
                .shortcut_hint
                .as_deref()
                .map(|prev| format!("  ({prev})"));
            let base_tip = match (self.tooltip.as_deref(), self.shortcut_hint.as_deref()) {
                (Some(tip), Some(prev)) if tip == prev => None,
                (Some(tip), Some(_)) => prev_suffix
                    .as_deref()
                    .and_then(|suf| tip.strip_suffix(suf))
                    .or(Some(tip)),
                (tip, _) => tip,
            };
            self.tooltip = Self::format_tooltip_with_shortcut(base_tip, Some(trimmed));
            self.shortcut_hint = Some(trimmed.to_owned());
        }
        self
    }

    /// Prevents pointer and keyboard activation while keeping the button visible.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }

    /// Keeps the button's measured size while showing a spinner and blocking
    /// activation until the owner clears the in-flight state.
    pub fn loading(mut self, loading: bool) -> Self {
        self.loading = loading;
        self
    }

    pub fn on_press(mut self, action: impl FnMut(PressEvent) + 'static) -> Self {
        self.on_press = Some(Box::new(action));
        self
    }

    /// Names this action in the language-neutral tree for non-Rust frontends.
    pub fn action_id(mut self, id: impl Into<String>) -> Self {
        self.action_id = Some(id.into());
        self
    }

    /// Attaches a portable string payload to the named button action.
    pub fn action_value(mut self, value: impl Into<String>) -> Self {
        self.action_value = Some(value.into());
        self
    }

    /// Updates the active table sort bindings when this column action fires.
    /// The optional direction binding toggles when the same column is chosen again.
    pub fn table_sort_binding(
        mut self,
        field_binding: impl Into<String>,
        descending_binding: Option<String>,
    ) -> Self {
        self.sort_field_binding = Some(field_binding.into());
        self.sort_descending_binding = descending_binding;
        self
    }

    /// Turns this action button into a circular palette swatch.
    pub fn color_swatch(mut self, color: impl Into<String>, selected: bool) -> Self {
        self.swatch_color = Some(color.into());
        self.selected = selected;
        self
    }

    /// Makes this button part of a host-controlled multi-selection group.
    /// Selection changes are emitted as a complete list of stable keys.
    pub fn selectable(
        mut self,
        group: impl Into<String>,
        key: impl Into<String>,
        selected: bool,
    ) -> Self {
        self.selection_group = Some(group.into());
        self.selection_key = Some(key.into());
        self.selected = selected;
        self
    }
}

impl From<ButtonView> for View {
    fn from(button: ButtonView) -> Self {
        Self::Button(button)
    }
}

/// Reusable keyboard shortcut keycap primitive for toolbar buttons, menus,
/// and shortcut help sheets (#1037).
///
/// Renders each key in a chord (e.g. `"Ctrl+Alt+Shift+1"`) inside a compact
/// static surface (`hover_strength = 0`, `hover_elevation = 0`) so repaint
/// boundaries can cache it, and exposes the full chord as accessible text.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct KeycapView {
    pub shortcut: String,
    pub accessibility_name: Option<String>,
}

impl KeycapView {
    /// Creates a keycap display for a shortcut chord such as `"Ctrl+K"`.
    pub fn new(shortcut: impl Into<String>) -> Self {
        Self {
            shortcut: shortcut.into(),
            accessibility_name: None,
        }
    }

    /// Overrides the accessible name exposed for the shortcut chord.
    pub fn accessibility_name(mut self, name: impl Into<String>) -> Self {
        self.accessibility_name = Some(name.into());
        self
    }

    /// Splits a shortcut chord on `+` into trimmed non-empty key labels.
    ///
    /// Returns an empty vector when the input is blank.
    pub fn split_chord(shortcut: &str) -> Vec<String> {
        shortcut
            .split('+')
            .map(str::trim)
            .filter(|part| !part.is_empty())
            .map(str::to_owned)
            .collect()
    }

    /// Lowers this keycap primitive into a styled static [`View`] tree.
    pub fn into_view(self) -> View {
        let keys = Self::split_chord(&self.shortcut);
        let fallback_label = self.shortcut.trim();
        let a11y_label = self
            .accessibility_name
            .filter(|name| !name.trim().is_empty())
            .unwrap_or_else(|| format!("Shortcut: {fallback_label}"));
        let caps: Vec<View> = keys
            .into_iter()
            .map(|key| View::CardStyled {
                children: vec![View::Caption(key)],
                padding: Some(4),
                spacing: None,
                hover_color: None,
                hover_border_color: None,
                hover_duration_ms: None,
                hover_easing: None,
                hover_elevation: Some(0.0),
                hover_strength: Some(0.0),
                hover_scale: None,
                background_color: None,
                border_color: None,
                radius: Some(4.0),
                corner_radii: None,
                border: Some(true),
                border_width: Some(1.0),
                corner_smoothing: None,
                shadows: None,
            })
            .collect();
        let container = match caps.len() {
            0 => View::Caption(String::new()),
            1 => caps.into_iter().next().unwrap(),
            _ => View::HStack(caps),
        };
        if fallback_label.is_empty() {
            container
        } else {
            container.with_accessibility_name(a11y_label)
        }
    }
}

impl From<KeycapView> for View {
    fn from(keycap: KeycapView) -> Self {
        keycap.into_view()
    }
}

#[cfg(test)]
mod date_parser_tests {
    use super::{days_in_month, parse_iso_date};

    #[test]
    fn parse_iso_date_rejects_extreme_years_without_overflow() {
        assert_eq!(parse_iso_date("-2147483648-01-01"), None);
        assert_eq!(parse_iso_date("2147483647-01-01"), None);
        assert_eq!(parse_iso_date("2024-02-29"), Some((2024, 2, 29)));
        assert_eq!(parse_iso_date("2023-02-29"), None);
        assert_eq!(days_in_month(2024, 2), 29);
    }
}

#[cfg(test)]
mod shortcut_hint_tests {
    use super::ButtonView;

    #[test]
    fn shortcut_hint_works_in_either_call_order() {
        let a = ButtonView::new("SENDS")
            .tooltip("Toggle sends")
            .shortcut_hint("Ctrl+Alt+Shift+1");
        assert_eq!(
            a.tooltip.as_deref(),
            Some("Toggle sends  (Ctrl+Alt+Shift+1)")
        );
        assert_eq!(a.shortcut_hint.as_deref(), Some("Ctrl+Alt+Shift+1"));

        let b = ButtonView::new("SENDS")
            .shortcut_hint("Ctrl+Alt+Shift+1")
            .tooltip("Toggle sends");
        assert_eq!(
            b.tooltip.as_deref(),
            Some("Toggle sends  (Ctrl+Alt+Shift+1)")
        );

        let c = ButtonView::new("SENDS").shortcut_hint("  Ctrl+1  ");
        assert_eq!(c.tooltip.as_deref(), Some("Ctrl+1"));

        let d = ButtonView::new("SENDS")
            .tooltip("Only tip")
            .shortcut_hint("   ");
        assert_eq!(d.tooltip.as_deref(), Some("Only tip"));
        assert_eq!(d.shortcut_hint, None);
    }

    #[test]
    fn keycap_view_splits_chords_and_builds_static_accessible_view() {
        use super::{KeycapView, View};

        assert_eq!(
            KeycapView::split_chord("Ctrl+Alt+Shift+1"),
            vec!["Ctrl", "Alt", "Shift", "1"]
        );
        assert_eq!(KeycapView::split_chord("  Cmd + K  "), vec!["Cmd", "K"]);
        assert!(KeycapView::split_chord("   ").is_empty());

        let view: View = KeycapView::new("Ctrl+K").into();
        match view {
            View::Accessible { properties, child } => {
                assert_eq!(properties.name.as_deref(), Some("Shortcut: Ctrl+K"));
                assert!(matches!(*child, View::HStack(ref items) if items.len() == 2));
            }
            other => panic!(
                "expected Accessible wrapper, got variant {:?}",
                std::mem::discriminant(&other)
            ),
        }

        let single = KeycapView::new("Esc")
            .accessibility_name("Close dialog")
            .into_view();
        match single {
            View::Accessible { properties, child } => {
                assert_eq!(properties.name.as_deref(), Some("Close dialog"));
                assert!(matches!(
                    *child,
                    View::CardStyled {
                        hover_strength: Some(0.0),
                        hover_elevation: Some(0.0),
                        ..
                    }
                ));
            }
            other => panic!(
                "expected Accessible single keycap, got variant {:?}",
                std::mem::discriminant(&other)
            ),
        }
    }
}
