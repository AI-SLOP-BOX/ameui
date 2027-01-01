//! Unified input shortcut matching across keyboard keys, mouse buttons, and
//! scroll wheel directions (`InputShortcut` / `InputShortcutRegistry`).
//!
//! Extends keyboard-only [`crate::Shortcut`] so apps (launchers, creative
//! canvas tools, media players, browsers) can bind actions to mouse side
//! buttons (`MouseBack` / `MouseForward` / `MouseMiddle` / `MouseN`),
//! modifier+click chords (`Cmd+LeftClick`, `Alt+RightClick`), and wheel
//! gestures (`Cmd+WheelUp`, `Shift+WheelDown`) alongside regular keybindings.

use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use crate::event::{AmeEvent, KeyModifiers, PointerButton};

/// Discrete scroll-wheel direction used by [`InputTrigger::Wheel`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WheelDirection {
    Up,
    Down,
    Left,
    Right,
}

impl WheelDirection {
    /// Classifies a normalized `(delta_x, delta_y)` scroll delta along the
    /// dominant non-zero axis. Returns `None` for zero or non-finite deltas.
    pub fn from_delta(delta_x: f64, delta_y: f64) -> Option<Self> {
        if !delta_x.is_finite() || !delta_y.is_finite() {
            return None;
        }
        let ax = delta_x.abs();
        let ay = delta_y.abs();
        if ax == 0.0 && ay == 0.0 {
            return None;
        }
        if ay >= ax {
            if delta_y > 0.0 {
                Some(Self::Up)
            } else {
                Some(Self::Down)
            }
        } else if delta_x < 0.0 {
            Some(Self::Right)
        } else {
            Some(Self::Left)
        }
    }
}

/// Hardware input trigger for an [`InputShortcut`].
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum InputTrigger {
    /// Keyboard key name (case-insensitive, e.g. `"k"`, `"space"`, `"f5"`).
    Key(String),
    /// Mouse / pointer button (`Primary`, `Secondary`, `Middle`, `Other(n)`).
    Pointer(PointerButton),
    /// Mouse wheel / scroll direction (`Up`, `Down`, `Left`, `Right`).
    Wheel(WheelDirection),
}

/// A cross-device shortcut binding combining a trigger and modifier mask.
///
/// Supports keyboard patterns (`"Cmd+K"`, `"Ctrl+Shift+P"`, `"Primary+S"`),
/// mouse buttons (`"MouseBack"`, `"MouseForward"`, `"Alt+MiddleClick"`,
/// `"Cmd+LeftClick"`, `"Mouse8"`), and wheel chords (`"Cmd+WheelUp"`,
/// `"Shift+WheelDown"`).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct InputShortcut {
    pub trigger: InputTrigger,
    pub modifiers: KeyModifiers,
}

impl InputShortcut {
    /// Creates a shortcut from an explicit trigger and modifier mask.
    pub fn new(trigger: InputTrigger, modifiers: KeyModifiers) -> Self {
        let normalized_trigger = match trigger {
            InputTrigger::Key(k) => InputTrigger::Key(crate::event::normalize_shortcut_key(&k)),
            other => other,
        };
        Self {
            trigger: normalized_trigger,
            modifiers,
        }
    }

    /// Parses a human-readable shortcut pattern across keyboard, mouse, and
    /// wheel inputs.
    pub fn parse(pattern: &str) -> Result<Self, String> {
        let mut modifiers = KeyModifiers::default();
        let trimmed = pattern.trim();
        let (modifiers_pattern, plus_key) = match trimmed.strip_suffix("++") {
            Some(prefix) => (prefix, true),
            None => (trimmed, trimmed == "+"),
        };
        let mut trigger = if plus_key {
            Some(parse_trigger_token("+")?)
        } else {
            None
        };

        for part in modifiers_pattern
            .split('+')
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            match part.to_ascii_lowercase().as_str() {
                "ctrl" | "control" => modifiers.control = true,
                "shift" => modifiers.shift = true,
                "alt" | "option" | "opt" => modifiers.alt = true,
                "cmd" | "command" | "super" | "win" => modifiers.super_key = true,
                "primary" | "ctrlorcmd" | "cmdorctrl" => {
                    if crate::platform::DesktopPlatform::current()
                        == crate::platform::DesktopPlatform::MacOs
                    {
                        modifiers.super_key = true;
                    } else {
                        modifiers.control = true;
                    }
                }
                token => {
                    if trigger.is_some() {
                        return Err(format!(
                            "input shortcut pattern '{pattern}' contains multiple triggers"
                        ));
                    }
                    trigger = Some(parse_trigger_token(token)?);
                }
            }
        }

        let trigger = trigger
            .ok_or_else(|| format!("input shortcut pattern '{pattern}' contains no trigger"))?;
        Ok(Self { trigger, modifiers })
    }

    /// Returns `true` if a pressed keyboard key and modifier state match.
    pub fn matches_key(&self, event_key: &str, event_modifiers: KeyModifiers) -> bool {
        self.modifiers == event_modifiers
            && matches!(
                &self.trigger,
                InputTrigger::Key(k)
                    if crate::event::normalize_shortcut_key(k)
                        == crate::event::normalize_shortcut_key(event_key)
            )
    }

    /// Returns `true` if a pressed pointer button and modifier state match.
    pub fn matches_pointer(&self, button: PointerButton, event_modifiers: KeyModifiers) -> bool {
        self.modifiers == event_modifiers
            && matches!(self.trigger, InputTrigger::Pointer(b) if b == button)
    }

    /// Returns `true` if a scroll delta and modifier state match.
    pub fn matches_wheel(&self, delta_x: f64, delta_y: f64, event_modifiers: KeyModifiers) -> bool {
        if !delta_x.is_finite() || !delta_y.is_finite() {
            return false;
        }
        self.modifiers == event_modifiers
            && WheelDirection::from_delta(delta_x, delta_y)
                .is_some_and(|dir| matches!(self.trigger, InputTrigger::Wheel(w) if w == dir))
    }

    /// Matches a normalized [`AmeEvent`] (`Key` press, `PointerDown`, or
    /// `Scroll`) with the caller's current [`KeyModifiers`] state.
    pub fn matches_event(&self, event: &AmeEvent, current_modifiers: KeyModifiers) -> bool {
        match event {
            AmeEvent::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
            } => self.matches_key(key, *modifiers),
            AmeEvent::PointerDown { button, .. } => {
                self.matches_pointer(*button, current_modifiers)
            }
            AmeEvent::Scroll { delta_x, delta_y } => {
                self.matches_wheel(*delta_x, *delta_y, current_modifiers)
            }
            _ => false,
        }
    }
}

fn parse_trigger_token(token: &str) -> Result<InputTrigger, String> {
    let trigger = match token {
        "mouseleft" | "leftclick" | "primaryclick" | "mouse1" => {
            InputTrigger::Pointer(PointerButton::Primary)
        }
        "mouseright" | "rightclick" | "secondaryclick" | "mouse2" => {
            InputTrigger::Pointer(PointerButton::Secondary)
        }
        "mousemiddle" | "middleclick" | "mouse3" => InputTrigger::Pointer(PointerButton::Middle),
        "mouseback" | "backbutton" | "mouse4" => InputTrigger::Pointer(PointerButton::Other(4)),
        "mouseforward" | "forwardbutton" | "mouse5" => {
            InputTrigger::Pointer(PointerButton::Other(5))
        }
        "wheelup" | "scrollup" => InputTrigger::Wheel(WheelDirection::Up),
        "wheeldown" | "scrolldown" => InputTrigger::Wheel(WheelDirection::Down),
        "wheelleft" | "scrollleft" => InputTrigger::Wheel(WheelDirection::Left),
        "wheelright" | "scrollright" => InputTrigger::Wheel(WheelDirection::Right),
        other => {
            if let Some(rest) = other.strip_prefix("mouse") {
                let rest = rest
                    .strip_prefix("button")
                    .unwrap_or(rest)
                    .trim_matches(|c| c == '(' || c == ')');
                if let Ok(code) = rest.parse::<u16>() {
                    if code == 0 {
                        return Err("mouse button index must be >= 1".to_owned());
                    }
                    let button = match code {
                        1 => PointerButton::Primary,
                        2 => PointerButton::Secondary,
                        3 => PointerButton::Middle,
                        n => PointerButton::Other(n),
                    };
                    return Ok(InputTrigger::Pointer(button));
                }
            }
            InputTrigger::Key(crate::event::normalize_shortcut_key(other))
        }
    };
    Ok(trigger)
}

/// Deterministic registry mapping [`InputShortcut`] triggers to action IDs,
/// allowing multiple bindings (keyboard + mouse + wheel) per action.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct InputShortcutRegistry {
    bindings: Vec<(InputShortcut, String)>,
}

impl InputShortcutRegistry {
    pub fn new() -> Self {
        Self::default()
    }

    /// Registers a shortcut for `action_id`. If the exact same shortcut was
    /// already bound, its action is replaced.
    pub fn bind(&mut self, mut shortcut: InputShortcut, action_id: impl Into<String>) {
        if let InputTrigger::Key(ref mut key) = shortcut.trigger {
            key.make_ascii_lowercase();
        }
        let action_id = action_id.into();
        if let Some((_, existing)) = self.bindings.iter_mut().find(|(s, _)| s == &shortcut) {
            *existing = action_id;
        } else {
            self.bindings.push((shortcut, action_id));
        }
    }

    /// Convenience helper that parses a shortcut pattern and binds it.
    pub fn bind_pattern(
        &mut self,
        pattern: &str,
        action_id: impl Into<String>,
    ) -> Result<(), String> {
        let shortcut = InputShortcut::parse(pattern)?;
        self.bind(shortcut, action_id);
        Ok(())
    }

    /// Resolves the first matching action ID for an incoming [`AmeEvent`].
    pub fn match_event(&self, event: &AmeEvent, current_modifiers: KeyModifiers) -> Option<&str> {
        self.bindings
            .iter()
            .find(|(shortcut, _)| shortcut.matches_event(event, current_modifiers))
            .map(|(_, action)| action.as_str())
    }

    /// Lists all shortcuts currently bound to `action_id`.
    pub fn shortcuts_for(&self, action_id: &str) -> Vec<&InputShortcut> {
        self.bindings
            .iter()
            .filter(|(_, id)| id == action_id)
            .map(|(s, _)| s)
            .collect()
    }

    /// Groups all registered shortcuts by `action_id` in deterministic order.
    pub fn grouped(&self) -> BTreeMap<&str, Vec<&InputShortcut>> {
        let mut map: BTreeMap<&str, Vec<&InputShortcut>> = BTreeMap::new();
        for (shortcut, action_id) in &self.bindings {
            map.entry(action_id.as_str()).or_default().push(shortcut);
        }
        map
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_matches_keyboard_mouse_and_wheel_shortcuts() {
        let key_sc = InputShortcut::parse("Ctrl+Shift+K").expect("key shortcut");
        let ctrl_shift = KeyModifiers {
            shift: true,
            control: true,
            ..KeyModifiers::default()
        };
        assert!(key_sc.matches_event(
            &AmeEvent::Key {
                key: "k".to_owned(),
                pressed: true,
                repeat: false,
                modifiers: ctrl_shift,
            },
            KeyModifiers::default(),
        ));
        assert!(!key_sc.matches_event(
            &AmeEvent::Key {
                key: "k".to_owned(),
                pressed: true,
                repeat: true,
                modifiers: ctrl_shift,
            },
            KeyModifiers::default(),
        ));

        let back = InputShortcut::parse("MouseBack").expect("mouse back");
        assert!(back.matches_event(
            &AmeEvent::PointerDown {
                button: PointerButton::Other(4),
                x: 10.0,
                y: 20.0,
            },
            KeyModifiers::default(),
        ));
        assert!(!back.matches_event(
            &AmeEvent::PointerDown {
                button: PointerButton::Other(4),
                x: 10.0,
                y: 20.0,
            },
            KeyModifiers::shift(),
        ));

        let alt_middle = InputShortcut::parse("Alt+MiddleClick").expect("alt+middle");
        assert!(alt_middle.matches_pointer(PointerButton::Middle, KeyModifiers::alt()));

        let mouse8 = InputShortcut::parse("Mouse8").expect("extra mouse button");
        assert_eq!(
            mouse8.trigger,
            InputTrigger::Pointer(PointerButton::Other(8))
        );

        let mouse_btn1 = InputShortcut::parse("MouseButton1").expect("mouse button 1");
        assert_eq!(
            mouse_btn1.trigger,
            InputTrigger::Pointer(PointerButton::Primary)
        );
        let mouse_btn2 = InputShortcut::parse("Mouse(2)").expect("mouse button 2");
        assert_eq!(
            mouse_btn2.trigger,
            InputTrigger::Pointer(PointerButton::Secondary)
        );
        let mouse_btn3 = InputShortcut::parse("MouseButton(3)").expect("mouse button 3");
        assert_eq!(
            mouse_btn3.trigger,
            InputTrigger::Pointer(PointerButton::Middle)
        );

        let zoom_in = InputShortcut::parse("Cmd+WheelUp").expect("cmd+wheelup");
        let cmd = KeyModifiers {
            super_key: true,
            ..KeyModifiers::default()
        };
        assert!(zoom_in.matches_event(
            &AmeEvent::Scroll {
                delta_x: 0.0,
                delta_y: 12.0,
            },
            cmd,
        ));
        assert!(!zoom_in.matches_event(
            &AmeEvent::Scroll {
                delta_x: 0.0,
                delta_y: -12.0,
            },
            cmd,
        ));
    }

    #[test]
    fn registry_supports_multiple_devices_per_action_and_rejects_invalid_patterns() {
        let mut reg = InputShortcutRegistry::new();
        reg.bind_pattern("Cmd+=", "zoom.in").unwrap();
        reg.bind_pattern("Cmd+WheelUp", "zoom.in").unwrap();
        reg.bind_pattern("MouseBack", "nav.back").unwrap();
        reg.bind_pattern("MouseForward", "nav.forward").unwrap();

        assert_eq!(reg.shortcuts_for("zoom.in").len(), 2);
        assert_eq!(
            reg.match_event(
                &AmeEvent::PointerDown {
                    button: PointerButton::Other(5),
                    x: 0.0,
                    y: 0.0,
                },
                KeyModifiers::default(),
            ),
            Some("nav.forward")
        );

        let cmd = KeyModifiers {
            super_key: true,
            ..KeyModifiers::default()
        };
        assert_eq!(
            reg.match_event(
                &AmeEvent::Scroll {
                    delta_x: 0.0,
                    delta_y: 3.0,
                },
                cmd,
            ),
            Some("zoom.in")
        );

        assert!(InputShortcut::parse("Ctrl+Shift").is_err());
        assert!(InputShortcut::parse("Mouse0").is_err());
        assert!(InputShortcut::parse("Ctrl+A+B").is_err());
    }

    #[test]
    fn named_keys_and_shifted_characters_match_canonical_event_keys() {
        let ctrl = KeyModifiers {
            control: true,
            ..KeyModifiers::default()
        };
        let enter = InputShortcut::parse("Ctrl+Enter").expect("Ctrl+Enter parses");
        assert!(enter.matches_key("Named(Enter)", ctrl));

        let f1 = InputShortcut::parse("F1").expect("F1 parses");
        assert!(f1.matches_key("Named(F1)", KeyModifiers::default()));

        let shift_k = InputShortcut::parse("Shift+K").expect("Shift+K parses");
        assert!(shift_k.matches_key("K", KeyModifiers::shift()));
    }

    #[test]
    fn parses_literal_plus_key_and_preserves_modifiers() {
        let ctrl_plus = InputShortcut::parse("Ctrl++").expect("Ctrl++ parses");
        assert!(ctrl_plus.modifiers.control);
        assert_eq!(ctrl_plus.trigger, InputTrigger::Key("+".to_owned()));

        let plus = InputShortcut::parse("+").expect("literal plus parses");
        assert_eq!(plus.trigger, InputTrigger::Key("+".to_owned()));
        assert_eq!(plus.modifiers, KeyModifiers::default());
    }
}
