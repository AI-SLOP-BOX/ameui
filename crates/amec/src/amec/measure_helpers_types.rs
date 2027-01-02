use super::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum CenteringAxis {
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
    pub(crate) label: String,
    pub(crate) axis: CenteringAxis,
}

pub(crate) struct BoundsRequest {
    pub(crate) label: String,
    pub(crate) expected: [f32; 4],
}

pub(crate) struct RegionDiffRequest {
    pub(crate) rect: [f32; 4],
    pub(crate) min_ratio: f64,
}

pub(crate) struct RegionColorRequest {
    pub(crate) rect: [f32; 4],
    pub(crate) expected_rgba: [u8; 4],
    pub(crate) expected_hex: String,
    pub(crate) tolerance: u8,
    pub(crate) min_ratio: f64,
}

pub(crate) fn parse_modifier_name(raw: &str) -> Result<ame_ui::event::KeyModifiers, String> {
    let mut modifiers = ame_ui::event::KeyModifiers::default();
    match raw.trim().to_ascii_lowercase().as_str() {
        "" => {}
        "shift" => modifiers.shift = true,
        "alt" | "option" => modifiers.alt = true,
        "ctrl" | "control" => modifiers.control = true,
        "meta" | "super" | "cmd" | "command" => modifiers.super_key = true,
        other => return Err(format!("unknown modifier `{other}`")),
    }
    Ok(modifiers)
}

/// Parse a comma-separated modifier list such as `shift,alt`.
pub(crate) fn parse_modifier_list(spec: &str) -> Result<ame_ui::event::KeyModifiers, String> {
    let mut combined = ame_ui::event::KeyModifiers::default();
    for raw in spec.split(',') {
        let modifiers = parse_modifier_name(raw)?;
        combined.shift |= modifiers.shift;
        combined.control |= modifiers.control;
        combined.alt |= modifiers.alt;
        combined.super_key |= modifiers.super_key;
    }
    Ok(combined)
}

/// Names used in the headless probe protocol for held modifier keys.
pub(crate) fn modifier_names(modifiers: ame_ui::event::KeyModifiers) -> Vec<&'static str> {
    let mut names = Vec::new();
    if modifiers.shift {
        names.push("shift");
    }
    if modifiers.alt {
        names.push("alt");
    }
    if modifiers.control {
        names.push("ctrl");
    }
    if modifiers.super_key {
        names.push("meta");
    }
    names
}

/// Require a visible or accessible node label to match the expected text.
pub(crate) struct TextRequest {
    pub(crate) expected: String,
    pub(crate) match_mode: TextMatchMode,
}

#[derive(Clone, Copy)]
pub(crate) enum TextMatchMode {
    Exact,
    Contains,
}

pub(crate) struct FocusRequest {
    pub(crate) label: String,
}

#[derive(Clone, Copy)]
pub(crate) enum TargetStateKind {
    Enabled,
    Visible,
    Focusable,
}

impl TargetStateKind {
    pub(crate) fn as_str(self) -> &'static str {
        match self {
            Self::Enabled => "enabled",
            Self::Visible => "visible",
            Self::Focusable => "focusable",
        }
    }
}

pub(crate) struct TargetStateRequest {
    pub(crate) label: String,
    pub(crate) kind: TargetStateKind,
    pub(crate) expected: bool,
}

pub(crate) struct StateRequest {
    pub(crate) name: String,
    pub(crate) expected: serde_json::Value,
}

pub(crate) struct SizeRangeRequest {
    pub(crate) label: String,
    pub(crate) axis: CenteringAxis,
    pub(crate) minimum: f32,
    pub(crate) maximum: f32,
}

pub(crate) struct AlignmentRequest {
    pub(crate) first_label: String,
    pub(crate) second_label: String,
    pub(crate) axis: CenteringAxis,
}

pub(crate) struct OverlapRequest {
    pub(crate) first_label: String,
    pub(crate) second_label: String,
}

pub(crate) struct GapRequest {
    pub(crate) first_label: String,
    pub(crate) second_label: String,
    pub(crate) axis: CenteringAxis,
    pub(crate) expected: f32,
}

pub(crate) fn parse_binding_value(raw: &str) -> Value {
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
pub(crate) fn json_to_value(json: &serde_json::Value) -> Value {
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

/// REQ-425: write a deterministic sequence of PNG frames from the current
/// harness state. The first frame is the state left by the normal measurement
/// loop; each subsequent frame advances the harness animation clock by exactly
/// one frame interval before capturing. `refresh()` is called before every
/// capture because `UiTestHarness::capture_snapshot` caches its image and
/// `advance_animation_time` only records a new scene — rebuilding is what
/// clears that cache, so without it every frame would be byte-identical.
pub(crate) fn write_frame_sequence(
    harness: &mut ame_ui::testing::UiTestHarness<ame_ui::lang::AmeRuntime>,
    dir: &std::path::Path,
    count: usize,
    fps: u32,
) -> Result<serde_json::Value, String> {
    std::fs::create_dir_all(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    // An integer microsecond step keeps playback identical across runs/platforms.
    let step = std::time::Duration::from_micros(1_000_000 / u64::from(fps.max(1)));
    let mut files = Vec::with_capacity(count);
    for index in 0..count {
        if index > 0 {
            harness
                .advance_animation_time(step)
                .map_err(|error| error.to_string())?;
        }
        harness.refresh().map_err(|error| error.to_string())?;
        let image = harness
            .capture_snapshot()
            .map_err(|error| error.to_string())?;
        let path = dir.join(format!("frame_{index:04}.png"));
        ame_ui::testing::save_snapshot_png(&image, &path)?;
        files.push(path.display().to_string());
    }
    Ok(serde_json::json!({
        "count": count,
        "dir": dir.display().to_string(),
        "fps": fps,
        "format": "png",
        "pattern": "frame_%04d.png",
        "advanced_us_per_frame": step.as_micros(),
        "files": files,
    }))
}
