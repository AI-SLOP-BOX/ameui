use ame_ui::lang::Value;

pub(super) enum MeasureInteraction {
    Action(String),
    Click(String),
    Type {
        field: String,
        text: String,
    },
    KeyPress {
        field: String,
        key: String,
        modifiers: ame_ui::event::KeyModifiers,
    },
    Tab {
        reverse: bool,
    },
    PointerMove {
        x: f64,
        y: f64,
    },
    ScaleChange {
        scale_factor: f32,
    },
    SystemThemeChange {
        dark: bool,
    },
    WindowFocusChange {
        focused: bool,
    },
    AssertCursor(String),
    AssertImeCursorArea([f64; 4]),
    DropFile(String),
    AssertImeAllowed(bool),
    AssertImePurpose(String),
    PinchZoom {
        scale: f64,
    },
}

pub(super) fn parse_key_press(
    specification: &str,
) -> Result<(String, ame_ui::event::KeyModifiers), String> {
    let mut parts = specification.split('+').peekable();
    let mut modifiers = ame_ui::event::KeyModifiers::default();
    while parts.peek().is_some_and(|part| {
        matches!(
            part.to_ascii_lowercase().as_str(),
            "primary" | "ctrl" | "control" | "super" | "cmd" | "shift" | "alt" | "option"
        )
    }) {
        let Some(modifier) = parts.next() else {
            break;
        };
        let modifier = modifier.to_ascii_lowercase();
        match modifier.as_str() {
            "primary" => match ame_ui::platform::DesktopPlatform::current() {
                ame_ui::platform::DesktopPlatform::MacOs => modifiers.super_key = true,
                _ => modifiers.control = true,
            },
            "ctrl" | "control" => modifiers.control = true,
            "super" | "cmd" => modifiers.super_key = true,
            "shift" => modifiers.shift = true,
            "alt" | "option" => modifiers.alt = true,
            _ => unreachable!(),
        }
    }
    let key = parts.next().ok_or("key press must end with a key name")?;
    if parts.next().is_some() || key.is_empty() {
        return Err("key press may contain modifiers followed by one key".into());
    }
    let normalized = match key.to_ascii_lowercase().as_str() {
        "backspace" => "Named(Backspace)".to_owned(),
        "delete" => "Named(Delete)".to_owned(),
        "enter" | "return" => "Named(Enter)".to_owned(),
        "space" => "Named(Space)".to_owned(),
        "arrowleft" | "left" => "Named(ArrowLeft)".to_owned(),
        "arrowright" | "right" => "Named(ArrowRight)".to_owned(),
        "arrowup" | "up" => "Named(ArrowUp)".to_owned(),
        "arrowdown" | "down" => "Named(ArrowDown)".to_owned(),
        "home" => "Named(Home)".to_owned(),
        "end" => "Named(End)".to_owned(),
        _ if key.chars().count() == 1
            && matches!(key.to_ascii_lowercase().as_str(), "a" | "z" | "y")
            && modifiers.is_primary() =>
        {
            key.to_lowercase()
        }
        _ => {
            return Err(format!(
                "unsupported key `{key}`; use a named editing key or one character"
            ));
        }
    };
    if modifiers.control && modifiers.super_key {
        return Err("Ctrl and Super cannot be combined in a key press".into());
    }
    Ok((normalized, modifiers))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum CenteringAxis {
    Both,
    Horizontal,
    Vertical,
}

impl CenteringAxis {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Both => "both",
            Self::Horizontal => "x",
            Self::Vertical => "y",
        }
    }
}

pub(crate) struct CenteringRequest {
    pub(super) label: String,
    pub(super) axis: CenteringAxis,
}

pub(crate) struct BoundsRequest {
    pub(super) label: String,
    pub(super) expected: [f32; 4],
}

/// Require a visible or accessible node label to match the expected text.
pub(crate) struct TextRequest {
    pub(super) expected: String,
    pub(super) match_mode: TextMatchMode,
}

#[derive(Clone, Copy)]
pub(super) enum TextMatchMode {
    Exact,
    Contains,
}

pub(crate) struct FocusRequest {
    pub(super) label: String,
}

pub(crate) struct StateRequest {
    pub(super) name: String,
    pub(super) expected: serde_json::Value,
}

pub(crate) struct SizeRangeRequest {
    pub(super) label: String,
    pub(super) axis: CenteringAxis,
    pub(super) minimum: f32,
    pub(super) maximum: f32,
}

pub(crate) struct AlignmentRequest {
    pub(super) first_label: String,
    pub(super) second_label: String,
    pub(super) axis: CenteringAxis,
}

pub(crate) struct OverlapRequest {
    pub(super) first_label: String,
    pub(super) second_label: String,
}

pub(crate) struct GapRequest {
    pub(super) first_label: String,
    pub(super) second_label: String,
    pub(super) axis: CenteringAxis,
    pub(super) expected: f32,
}

pub(super) fn parse_binding_value(raw: &str) -> Value {
    let trimmed = raw.trim();
    if (trimmed.starts_with('[') || trimmed.starts_with('{'))
        && let Ok(json) = serde_json::from_str::<serde_json::Value>(trimmed)
    {
        return json_to_value(&json);
    }
    match raw {
        "true" => Value::Bool(true),
        "false" => Value::Bool(false),
        _ => {
            if let Ok(value) = raw.parse::<i64>() {
                Value::Int(value)
            } else if let Ok(value) = raw.parse::<f64>() {
                Value::Float(value)
            } else {
                Value::String(raw.to_owned())
            }
        }
    }
}

/// Convert a JSON literal into the Ame value model so `--bindings` can mock
/// List/Record binding values, e.g. `--bindings rows=[{id: 1, title: "Draft"}]`.
pub(super) fn json_to_value(json: &serde_json::Value) -> Value {
    match json {
        serde_json::Value::Null => Value::Optional(None),
        serde_json::Value::Bool(value) => Value::Bool(*value),
        serde_json::Value::Number(number) => number
            .as_i64()
            .map(Value::Int)
            .or_else(|| {
                number
                    .as_u64()
                    .and_then(|value| i64::try_from(value).ok())
                    .map(Value::Int)
            })
            .or_else(|| number.as_f64().map(Value::Float))
            .unwrap_or(Value::Int(0)),
        serde_json::Value::String(value) => Value::String(value.clone()),
        serde_json::Value::Array(items) => Value::List(items.iter().map(json_to_value).collect()),
        serde_json::Value::Object(fields) => {
            let mut map = std::collections::BTreeMap::new();
            for (key, value) in fields {
                map.insert(key.clone(), json_to_value(value));
            }
            Value::Record(map)
        }
    }
}
