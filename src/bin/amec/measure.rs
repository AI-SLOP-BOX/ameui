use super::usage;
use ame_ui::app::App;
use ame_ui::lang::{AmeRuntime, Value, compile};
use std::path::PathBuf;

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

fn parse_key_press(specification: &str) -> Result<(String, ame_ui::event::KeyModifiers), String> {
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
    fn as_str(self) -> &'static str {
        match self {
            Self::Both => "both",
            Self::Horizontal => "x",
            Self::Vertical => "y",
        }
    }
}

pub(super) struct CenteringRequest {
    pub(super) label: String,
    pub(super) axis: CenteringAxis,
}

pub(super) struct BoundsRequest {
    pub(super) label: String,
    pub(super) expected: [f32; 4],
}

/// Require a visible or accessible node label to match the expected text.
pub(super) struct TextRequest {
    pub(super) expected: String,
    pub(super) match_mode: TextMatchMode,
}

#[derive(Clone, Copy)]
pub(super) enum TextMatchMode {
    Exact,
    Contains,
}

pub(super) struct FocusRequest {
    pub(super) label: String,
}

pub(super) struct StateRequest {
    pub(super) name: String,
    pub(super) expected: serde_json::Value,
}

pub(super) struct SizeRangeRequest {
    pub(super) label: String,
    pub(super) axis: CenteringAxis,
    pub(super) minimum: f32,
    pub(super) maximum: f32,
}

pub(super) struct AlignmentRequest {
    pub(super) first_label: String,
    pub(super) second_label: String,
    pub(super) axis: CenteringAxis,
}

pub(super) struct OverlapRequest {
    pub(super) first_label: String,
    pub(super) second_label: String,
}

pub(super) struct GapRequest {
    pub(super) first_label: String,
    pub(super) second_label: String,
    pub(super) axis: CenteringAxis,
    pub(super) expected: f32,
}

fn parse_binding_value(raw: &str) -> Value {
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
fn json_to_value(json: &serde_json::Value) -> Value {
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

pub(super) fn run(
    path: String,
    source: String,
    runtime: AmeRuntime,
    compile_ms: f64,
    arguments: Vec<String>,
) -> Result<(), String> {
    let args = arguments.into_iter();

    let mut width = 1280u32;
    let mut height = 800u32;
    let mut scales: Vec<f32> = Vec::new();
    let mut viewports = Vec::new();
    let mut width_sweep: Option<Vec<u32>> = None;
    let mut explicit_width = false;
    let mut explicit_width_or_height = false;
    let mut snapshot_path: Option<PathBuf> = None;
    let mut assets_dir: Option<PathBuf> = None;
    let mut full_page = false;
    let mut full_bleed = false;
    let mut scroll_x: Option<f32> = None;
    let mut scroll_y: Option<f32> = None;
    let mut baseline_path: Option<PathBuf> = None;
    let mut approve_baseline_path: Option<PathBuf> = None;
    let mut diff_path: Option<PathBuf> = None;
    let mut pixel_threshold = 2u8;
    let mut max_changed_ratio = 0.0f64;
    let mut max_click_dispatch_ms: Option<f64> = None;
    let mut max_headless_frame_ms: Option<f64> = None;
    let mut max_overflows: Option<usize> = None;
    let mut max_clipped_text_pixels: Option<u64> = None;
    let mut no_overflow_labels = Vec::new();
    let mut no_clip_labels = Vec::new();
    let mut output_format = "json";
    let mut injection_bindings: Vec<(String, String)> = Vec::new();
    let mut expected_window_title: Option<String> = None;
    let mut centering_requests = Vec::new();
    let mut bounds_requests = Vec::new();
    let mut text_requests = Vec::new();
    let mut text_assertion_failed = false;
    let mut focus_requests = Vec::new();
    let mut focus_assertion_failed = false;
    let mut state_requests = Vec::new();
    let mut state_assertion_failed = false;
    let mut size_range_requests = Vec::new();
    let mut size_range_failed = false;
    let mut alignment_requests = Vec::new();
    let mut overlap_requests = Vec::new();
    let mut gap_requests = Vec::new();
    let mut visual_alignment_requests = Vec::new();
    let mut ink_centered_labels = Vec::new();
    let mut ink_layout_centered_labels = Vec::new();
    let mut visual_center_labels = Vec::new();
    let mut visual_center_layout_labels = Vec::new();
    let mut tracked_labels = Vec::new();
    let mut stationary_labels = Vec::new();
    let mut motion_labels = Vec::new();
    let mut settled_labels = Vec::new();
    let mut center_tolerance = 2.0f32;
    let mut bounds_tolerance = 2.0f32;
    let mut alignment_tolerance = 2.0f32;
    let mut overlap_tolerance = 0.0f32;
    let mut gap_tolerance = 2.0f32;
    let mut ink_center_tolerance = 3.0f32;
    let mut visual_center_tolerance = 3.0f32;
    let mut stationary_tolerance = 1.0f32;
    let mut motion_tolerance = 1.0f32;
    let mut settled_tolerance = 1.0f32;
    let mut interactions = Vec::new();
    let mut pointer_timings = Vec::new();
    let mut gesture_timings = Vec::new();
    let mut focus_timings = Vec::new();
    let mut sample_times_ms = Vec::new();
    let mut scrolls = Vec::new();
    let remaining: Vec<_> = args.collect();
    let mut normalized = Vec::with_capacity(remaining.len() + 1);
    let mut index = 0;
    while index < remaining.len() {
        if matches!(remaining[index].as_str(), "--full-page" | "--full-bleed") {
            normalized.push(remaining[index].clone());
            normalized.push("true".to_owned());
            index += 1;
        } else {
            normalized.push(remaining[index].clone());
            if let Some(value) = remaining.get(index + 1) {
                normalized.push(value.clone());
            }
            index += 2;
        }
    }
    let (pairs, remainder) = normalized.as_chunks::<2>();
    if !remainder.is_empty() {
        return Err(usage());
    }
    for [flag, value] in pairs {
        match flag.as_str() {
            "--assert-window-title" => expected_window_title = Some(value.clone()),
            "--pinch-zoom" => {
                let scale = value
                    .parse::<f64>()
                    .map_err(|_| "pinch scale must be a finite positive number")?;
                if !scale.is_finite() || scale <= 0.0 || (scale - 1.0).abs() <= f64::EPSILON {
                    return Err("pinch scale must be finite, positive, and different from 1".into());
                }
                interactions.push(MeasureInteraction::PinchZoom { scale });
            }
            "--width" => {
                width = value.parse().map_err(|_| "invalid width")?;
                explicit_width = true;
                explicit_width_or_height = true;
            }
            "--height" => {
                height = value.parse().map_err(|_| "invalid height")?;
                explicit_width_or_height = true;
            }
            "--viewport" => {
                let (width, height) = value
                    .split_once('x')
                    .ok_or("viewport must be WIDTHxHEIGHT")?;
                viewports.push(ame_ui::app::Viewport {
                    width: width.parse().map_err(|_| "invalid viewport width")?,
                    height: height.parse().map_err(|_| "invalid viewport height")?,
                });
            }
            "--sweep-width" => {
                if width_sweep.is_some() {
                    return Err("--sweep-width may only be specified once".into());
                }
                width_sweep = Some(expand_width_sweep(value)?);
            }
            "--scale" => scales.push(value.parse().map_err(|_| "invalid scale")?),
            "--change-scale" => {
                let scale_factor = value
                    .parse::<f32>()
                    .map_err(|_| "invalid scale change factor")?;
                interactions.push(MeasureInteraction::ScaleChange { scale_factor });
            }
            "--system-theme" => {
                let dark = match value.as_str() {
                    "dark" => true,
                    "light" => false,
                    _ => return Err("--system-theme must be `light` or `dark`".into()),
                };
                interactions.push(MeasureInteraction::SystemThemeChange { dark });
            }
            "--window-focused" => {
                let focused = match value.as_str() {
                    "true" => true,
                    "false" => false,
                    _ => return Err("--window-focused must be `true` or `false`".into()),
                };
                interactions.push(MeasureInteraction::WindowFocusChange { focused });
            }
            "--assert-cursor" => {
                let expected = match value.as_str() {
                    "default" | "pointer" | "text" | "grabbing" | "ew-resize" | "col-resize" => {
                        value.clone()
                    }
                    "ns-resize" | "row-resize" => value.clone(),
                    _ => {
                        return Err("--assert-cursor must be default, pointer, text, grabbing, ew-resize, ns-resize, col-resize, or row-resize".into());
                    }
                };
                interactions.push(MeasureInteraction::AssertCursor(expected));
            }
            "--assert-ime-cursor-area" => {
                let values = value
                    .split(',')
                    .map(str::parse::<f64>)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| "IME cursor area must be X,Y,WIDTH,HEIGHT")?;
                let expected: [f64; 4] = values
                    .try_into()
                    .map_err(|_| "IME cursor area must be X,Y,WIDTH,HEIGHT")?;
                if !expected.iter().all(|value| value.is_finite())
                    || expected[2] <= 0.0
                    || expected[3] <= 0.0
                {
                    return Err(
                        "IME cursor area must have finite coordinates and positive size".into(),
                    );
                }
                interactions.push(MeasureInteraction::AssertImeCursorArea(expected));
            }
            "--drop-file" => {
                if value.is_empty() {
                    return Err("--drop-file path cannot be empty".into());
                }
                interactions.push(MeasureInteraction::DropFile(value.clone()));
            }
            "--assert-ime-allowed" => {
                let allowed = match value.as_str() {
                    "true" => true,
                    "false" => false,
                    _ => return Err("--assert-ime-allowed must be `true` or `false`".into()),
                };
                interactions.push(MeasureInteraction::AssertImeAllowed(allowed));
            }
            "--assert-ime-purpose" => {
                if !matches!(value.as_str(), "normal" | "password") {
                    return Err("--assert-ime-purpose must be `normal` or `password`".into());
                }
                interactions.push(MeasureInteraction::AssertImePurpose(value.clone()));
            }
            "--snapshot" => snapshot_path = Some(PathBuf::from(value)),
            "--assets" => assets_dir = Some(PathBuf::from(value)),
            "--full-page" => {
                if value != "true" {
                    return Err("--full-page expects `true`".into());
                }
                full_page = true;
            }
            "--full-bleed" => {
                if value != "true" {
                    return Err("--full-bleed expects `true`".into());
                }
                full_bleed = true;
            }
            "--bindings" => {
                // Inject initial binding values before the first frame renders:
                // NAME=VALUE, where VALUE is typed true/false -> Bool, integer
                // -> Int, decimal -> Float, everything else -> String. Repeat
                // the flag for multiple bindings (values may not contain
                // newlines; commas are allowed).
                let value = value.trim();
                let Some((name, raw)) = value.split_once('=') else {
                    return Err("--bindings expects NAME=VALUE".into());
                };
                let name = name.trim();
                if name.is_empty() {
                    return Err("--bindings expects a non-empty binding name".into());
                }
                injection_bindings.push((name.to_owned(), raw.to_owned()));
            }
            "--scroll-y" => {
                let offset = value
                    .parse::<f32>()
                    .map_err(|_| "invalid --scroll-y offset")?;
                if !offset.is_finite() || offset < 0.0 {
                    return Err("--scroll-y must be finite and non-negative".into());
                }
                scroll_y = Some(offset);
            }
            "--scroll-x" => {
                let offset = value
                    .parse::<f32>()
                    .map_err(|_| "invalid --scroll-x offset")?;
                if !offset.is_finite() || offset < 0.0 {
                    return Err("--scroll-x must be finite and non-negative".into());
                }
                scroll_x = Some(offset);
            }
            "--baseline" => baseline_path = Some(PathBuf::from(value)),
            "--approve-baseline" => approve_baseline_path = Some(PathBuf::from(value)),
            "--diff" => diff_path = Some(PathBuf::from(value)),
            "--threshold" => {
                pixel_threshold = value
                    .parse()
                    .map_err(|_| "pixel threshold must be an integer from 0 to 255")?
            }
            "--max-changed-ratio" => {
                max_changed_ratio = value
                    .parse()
                    .map_err(|_| "maximum changed ratio must be between 0 and 1")?
            }
            "--max-click-dispatch-ms" => {
                max_click_dispatch_ms = Some(value.parse().map_err(
                    |_| "maximum click dispatch time must be a finite non-negative number",
                )?)
            }
            "--max-headless-frame-ms" => {
                max_headless_frame_ms = Some(value.parse().map_err(
                    |_| "maximum headless frame time must be a finite non-negative number",
                )?)
            }
            "--max-overflows" => {
                max_overflows = Some(
                    value
                        .parse()
                        .map_err(|_| "maximum overflow count must be a non-negative integer")?,
                )
            }
            "--max-clipped-text-pixels" => {
                max_clipped_text_pixels =
                    Some(value.parse().map_err(
                        |_| "maximum clipped text pixels must be a non-negative integer",
                    )?)
            }
            "--assert-no-overflow" => no_overflow_labels.push(value.clone()),
            "--assert-no-clip" => no_clip_labels.push(value.clone()),
            "--assert-text" => {
                if value.is_empty() {
                    return Err("text assertion value cannot be empty".into());
                }
                text_requests.push(TextRequest {
                    expected: value.clone(),
                    match_mode: TextMatchMode::Exact,
                });
            }
            "--assert-text-contains" => {
                if value.is_empty() {
                    return Err("text substring assertion cannot be empty".into());
                }
                text_requests.push(TextRequest {
                    expected: value.clone(),
                    match_mode: TextMatchMode::Contains,
                });
            }
            "--assert-focused" => {
                if value.is_empty() {
                    return Err("focus assertion label cannot be empty".into());
                }
                focus_requests.push(FocusRequest {
                    label: value.clone(),
                });
            }
            "--assert-state" => {
                let (name, expected) = value
                    .split_once('=')
                    .ok_or("state assertion must be written `NAME=JSON_VALUE`")?;
                if name.is_empty() {
                    return Err("state assertion name cannot be empty".into());
                }
                let expected = serde_json::from_str(expected)
                    .map_err(|_| "state assertion value must be valid JSON")?;
                state_requests.push(StateRequest {
                    name: name.to_owned(),
                    expected,
                });
            }
            "--output" => {
                output_format = match value.as_str() {
                    "json" => "json",
                    "summary" => "summary",
                    _ => return Err("--output must be `json` or `summary`".into()),
                }
            }
            "--assert-centered" => centering_requests.push(CenteringRequest {
                label: value.clone(),
                axis: CenteringAxis::Both,
            }),
            "--assert-centered-x" => centering_requests.push(CenteringRequest {
                label: value.clone(),
                axis: CenteringAxis::Horizontal,
            }),
            "--assert-centered-y" => centering_requests.push(CenteringRequest {
                label: value.clone(),
                axis: CenteringAxis::Vertical,
            }),
            "--assert-bounds" => {
                let (label, bounds) = value
                    .split_once('=')
                    .ok_or("bounds assertion must be written `LABEL=X,Y,WIDTH,HEIGHT`")?;
                if label.is_empty() {
                    return Err("bounds assertion label cannot be empty".into());
                }
                let parsed = bounds
                    .split(',')
                    .map(str::parse::<f32>)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| "bounds must contain four finite logical-pixel numbers")?;
                let [x, y, width, height] = parsed.as_slice() else {
                    return Err("bounds must be written `LABEL=X,Y,WIDTH,HEIGHT`".into());
                };
                if [*x, *y, *width, *height]
                    .iter()
                    .any(|value| !value.is_finite() || value.abs() > 32768.0)
                    || *width < 0.0
                    || *height < 0.0
                {
                    return Err(
                        "bounds must be finite, within +/-32768, with non-negative size".into(),
                    );
                }
                bounds_requests.push(BoundsRequest {
                    label: label.to_owned(),
                    expected: [*x, *y, *width, *height],
                });
            }
            "--assert-width-range" | "--assert-height-range" => {
                let (label, range) = value
                    .split_once('=')
                    .ok_or("size range must be written `LABEL=MIN,MAX`")?;
                if label.is_empty() {
                    return Err("size range label cannot be empty".into());
                }
                let parsed_range = range
                    .split(',')
                    .map(str::parse::<f32>)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| "size range must contain two finite numbers")?;
                let [minimum, maximum] = parsed_range.as_slice() else {
                    return Err("size range must be written `LABEL=MIN,MAX`".into());
                };
                if !minimum.is_finite()
                    || !maximum.is_finite()
                    || *minimum < 0.0
                    || minimum > maximum
                    || *maximum > 32768.0
                {
                    return Err("size range must satisfy 0 <= MIN <= MAX <= 32768".into());
                }
                size_range_requests.push(SizeRangeRequest {
                    label: label.to_owned(),
                    axis: if flag == "--assert-width-range" {
                        CenteringAxis::Horizontal
                    } else {
                        CenteringAxis::Vertical
                    },
                    minimum: *minimum,
                    maximum: *maximum,
                });
            }
            "--assert-aligned-x" | "--assert-aligned-y" => {
                let (first_label, second_label) = value
                    .split_once("::")
                    .ok_or("alignment labels must be written `FIRST::SECOND`")?;
                if first_label.is_empty() || second_label.is_empty() {
                    return Err("alignment labels cannot be empty".into());
                }
                alignment_requests.push(AlignmentRequest {
                    first_label: first_label.to_owned(),
                    second_label: second_label.to_owned(),
                    axis: if flag == "--assert-aligned-x" {
                        CenteringAxis::Horizontal
                    } else {
                        CenteringAxis::Vertical
                    },
                });
            }
            "--assert-no-overlap" => {
                let (first_label, second_label) = value
                    .split_once("::")
                    .ok_or("overlap labels must be written `FIRST::SECOND`")?;
                if first_label.is_empty() || second_label.is_empty() {
                    return Err("overlap labels cannot be empty".into());
                }
                overlap_requests.push(OverlapRequest {
                    first_label: first_label.to_owned(),
                    second_label: second_label.to_owned(),
                });
            }
            "--assert-gap-x" | "--assert-gap-y" => {
                let (labels, expected) = value
                    .split_once('=')
                    .ok_or("gap assertion must be written `FIRST::SECOND=PIXELS`")?;
                let (first_label, second_label) = labels
                    .split_once("::")
                    .ok_or("gap labels must be written `FIRST::SECOND=PIXELS`")?;
                if first_label.is_empty() || second_label.is_empty() {
                    return Err("gap labels cannot be empty".into());
                }
                let expected: f32 = expected
                    .parse()
                    .map_err(|_| "expected gap must be a finite number of logical pixels")?;
                if !expected.is_finite() || expected.abs() > 16_384.0 {
                    return Err(
                        "expected gap must be finite and within +/-16384 logical pixels".into(),
                    );
                }
                gap_requests.push(GapRequest {
                    first_label: first_label.to_owned(),
                    second_label: second_label.to_owned(),
                    axis: if flag == "--assert-gap-x" {
                        CenteringAxis::Horizontal
                    } else {
                        CenteringAxis::Vertical
                    },
                    expected,
                });
            }
            "--assert-visual-aligned-x" | "--assert-visual-aligned-y" => {
                let (first_label, second_label) = value
                    .split_once("::")
                    .ok_or("visual alignment labels must be written `FIRST::SECOND`")?;
                if first_label.is_empty() || second_label.is_empty() {
                    return Err("visual alignment labels cannot be empty".into());
                }
                visual_alignment_requests.push(AlignmentRequest {
                    first_label: first_label.to_owned(),
                    second_label: second_label.to_owned(),
                    axis: if flag == "--assert-visual-aligned-x" {
                        CenteringAxis::Horizontal
                    } else {
                        CenteringAxis::Vertical
                    },
                });
            }
            "--assert-ink-centered" => ink_centered_labels.push(value.clone()),
            "--assert-visual-center" => visual_center_labels.push(value.clone()),
            "--assert-visual-center-in-layout" => visual_center_layout_labels.push(value.clone()),
            "--assert-ink-centered-in-layout" => ink_layout_centered_labels.push(value.clone()),
            "--track" => tracked_labels.push(value.clone()),
            "--assert-stationary" => stationary_labels.push(value.clone()),
            "--assert-motion" => motion_labels.push(value.clone()),
            "--assert-settled" => settled_labels.push(value.clone()),
            "--center-tolerance" => {
                center_tolerance = value
                    .parse()
                    .map_err(|_| "center tolerance must be a finite non-negative number")?
            }
            "--bounds-tolerance" => {
                bounds_tolerance = value
                    .parse()
                    .map_err(|_| "bounds tolerance must be a finite non-negative number")?;
                if !bounds_tolerance.is_finite() || bounds_tolerance < 0.0 {
                    return Err("bounds tolerance must be a finite non-negative number".into());
                }
            }
            "--alignment-tolerance" => {
                alignment_tolerance = value
                    .parse()
                    .map_err(|_| "alignment tolerance must be a finite non-negative number")?
            }
            "--overlap-tolerance" => {
                overlap_tolerance = value
                    .parse()
                    .map_err(|_| "overlap tolerance must be a finite non-negative number")?
            }
            "--gap-tolerance" => {
                gap_tolerance = value
                    .parse()
                    .map_err(|_| "gap tolerance must be a finite non-negative number")?
            }
            "--ink-center-tolerance" => {
                ink_center_tolerance = value
                    .parse()
                    .map_err(|_| "ink center tolerance must be a finite non-negative number")?
            }
            "--visual-center-tolerance" => {
                visual_center_tolerance = value
                    .parse()
                    .map_err(|_| "visual center tolerance must be a finite non-negative number")?
            }
            "--stationary-tolerance" => {
                stationary_tolerance = value
                    .parse()
                    .map_err(|_| "stationary tolerance must be a finite non-negative number")?
            }
            "--motion-tolerance" => {
                motion_tolerance = value
                    .parse()
                    .map_err(|_| "motion tolerance must be a finite non-negative number")?
            }
            "--settled-tolerance" => {
                settled_tolerance = value
                    .parse()
                    .map_err(|_| "settled tolerance must be a finite non-negative number")?
            }
            "--action" => {
                interactions.push(MeasureInteraction::Action(value.clone()));
            }
            "--click" => {
                interactions.push(MeasureInteraction::Click(value.clone()));
            }
            "--type" => {
                let (field, text) = value
                    .split_once('=')
                    .ok_or("typing must be written `FIELD_PLACEHOLDER=TEXT`")?;
                if field.is_empty() {
                    return Err("typing field placeholder cannot be empty".into());
                }
                interactions.push(MeasureInteraction::Type {
                    field: field.to_owned(),
                    text: text.to_owned(),
                });
            }
            "--key-press" => {
                let (field, key_spec) = value
                    .split_once('=')
                    .ok_or("key press must be written `FIELD_PLACEHOLDER=KEY` (for example `Notes=Primary+A`)")?;
                if field.is_empty() {
                    return Err("key press field placeholder cannot be empty".into());
                }
                let (key, modifiers) = parse_key_press(key_spec)?;
                interactions.push(MeasureInteraction::KeyPress {
                    field: field.to_owned(),
                    key,
                    modifiers,
                });
            }
            "--tab" => {
                let reverse = match value.as_str() {
                    "next" => false,
                    "previous" => true,
                    _ => return Err("--tab must be `next` or `previous`".into()),
                };
                interactions.push(MeasureInteraction::Tab { reverse });
            }
            "--pointer" => {
                let values = value
                    .split(',')
                    .map(str::parse::<f64>)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| "pointer must be X,Y")?;
                let [x, y]: [f64; 2] = values.try_into().map_err(|_| "pointer must be X,Y")?;
                if !x.is_finite() || !y.is_finite() {
                    return Err("pointer coordinates must be finite".into());
                }
                interactions.push(MeasureInteraction::PointerMove { x, y });
            }
            "--sample-ms" => {
                sample_times_ms.push(value.parse::<u64>().map_err(
                    |_| "animation sample time must be a non-negative integer in milliseconds",
                )?);
            }
            "--scroll" => {
                let values = value
                    .split(',')
                    .map(str::parse::<f64>)
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| "scroll must be X,Y,DELTA_X,DELTA_Y")?;
                let values: [f64; 4] = values
                    .try_into()
                    .map_err(|_| "scroll must be X,Y,DELTA_X,DELTA_Y")?;
                if !values.iter().all(|value| value.is_finite()) {
                    return Err("scroll values must be finite".into());
                }
                scrolls.push(values);
            }
            _ => return Err(usage()),
        }
    }
    let explicit_viewports = !viewports.is_empty();
    if explicit_width_or_height && explicit_viewports {
        return Err("use either --viewport or --width/--height, not both".into());
    }
    if width_sweep.is_some() && (explicit_width || explicit_viewports) {
        return Err("use --sweep-width with --height, not --width or --viewport".into());
    }
    if let Some(widths) = width_sweep {
        viewports.extend(
            widths
                .into_iter()
                .map(|width| ame_ui::app::Viewport { width, height }),
        );
    }
    if viewports.is_empty() {
        viewports.push(ame_ui::app::Viewport { width, height });
    }
    if scales.is_empty() {
        scales.push(1.0);
    }
    if scales
        .iter()
        .enumerate()
        .any(|(index, scale)| scales[..index].contains(scale))
    {
        return Err("--scale values must be unique".into());
    }
    if interactions.iter().any(|interaction| {
        matches!(interaction, MeasureInteraction::ScaleChange { scale_factor }
            if !scale_factor.is_finite() || !(0.25..=8.0).contains(scale_factor))
    }) {
        return Err("scale change factors must be between 0.25 and 8".into());
    }
    if viewports.iter().any(|viewport| {
        viewport.width == 0
            || viewport.height == 0
            || viewport.width > 32768
            || viewport.height > 32768
    }) || scales
        .iter()
        .any(|scale| !scale.is_finite() || !(0.25..=8.0).contains(scale))
        || !max_changed_ratio.is_finite()
        || !(0.0..=1.0).contains(&max_changed_ratio)
        || max_click_dispatch_ms.is_some_and(|budget| !budget.is_finite() || budget < 0.0)
        || max_headless_frame_ms.is_some_and(|budget| !budget.is_finite() || budget < 0.0)
        || !center_tolerance.is_finite()
        || !(0.0..=2048.0).contains(&center_tolerance)
        || !bounds_tolerance.is_finite()
        || !(0.0..=2048.0).contains(&bounds_tolerance)
        || !alignment_tolerance.is_finite()
        || !(0.0..=2048.0).contains(&alignment_tolerance)
        || !overlap_tolerance.is_finite()
        || !(0.0..=2048.0).contains(&overlap_tolerance)
        || !gap_tolerance.is_finite()
        || !(0.0..=2048.0).contains(&gap_tolerance)
        || !ink_center_tolerance.is_finite()
        || !(0.0..=2048.0).contains(&ink_center_tolerance)
        || !visual_center_tolerance.is_finite()
        || !(0.0..=2048.0).contains(&visual_center_tolerance)
        || !stationary_tolerance.is_finite()
        || !(0.0..=2048.0).contains(&stationary_tolerance)
        || !motion_tolerance.is_finite()
        || !(0.0..=2048.0).contains(&motion_tolerance)
        || !settled_tolerance.is_finite()
        || !(0.0..=2048.0).contains(&settled_tolerance)
    {
        return Err(
            "viewports must be 1–32768; scales 0.25–8; changed ratio 0–1; layout tolerances 0–2048"
                .into(),
        );
    }
    if diff_path.is_some() && baseline_path.is_none() {
        return Err("--diff requires --baseline".into());
    }
    if approve_baseline_path.is_some() && baseline_path.is_some() {
        return Err("use either --baseline or --approve-baseline, not both".into());
    }
    if approve_baseline_path.is_some() && diff_path.is_some() {
        return Err("--diff cannot be used while approving a baseline".into());
    }
    if full_page
        && snapshot_path.is_none()
        && baseline_path.is_none()
        && approve_baseline_path.is_none()
    {
        return Err("--full-page requires --snapshot, --baseline, or --approve-baseline".into());
    }
    if full_page && (scroll_x.is_some() || scroll_y.is_some()) {
        return Err("--full-page cannot be combined with --scroll-x or --scroll-y".into());
    }
    if !sample_times_ms.is_empty() && interactions.is_empty() {
        return Err(
            "--sample-ms requires at least one --action, --click, --type, --tab, or --pointer interaction"
                .into(),
        );
    }
    if max_headless_frame_ms.is_some() && interactions.is_empty() && scrolls.is_empty() {
        return Err(
                    "--max-headless-frame-ms requires at least one synthetic action, click, type, tab, pointer, scroll, or animation sample".into(),
                );
    }
    if !stationary_labels.is_empty() && sample_times_ms.len() < 2 {
        return Err("--assert-stationary requires at least two --sample-ms values".into());
    }
    if !motion_labels.is_empty() && sample_times_ms.len() < 2 {
        return Err("--assert-motion requires at least two --sample-ms values".into());
    }
    if !settled_labels.is_empty() && sample_times_ms.len() < 2 {
        return Err("--assert-settled requires at least two --sample-ms values".into());
    }
    if max_click_dispatch_ms.is_some()
        && !interactions
            .iter()
            .any(|interaction| matches!(interaction, MeasureInteraction::Click(_)))
    {
        return Err("--max-click-dispatch-ms requires at least one --click".into());
    }
    if sample_times_ms.windows(2).any(|times| times[0] >= times[1]) {
        return Err("--sample-ms values must be strictly increasing".into());
    }
    if scales.len() > 1 {
        for path in [
            snapshot_path.as_ref(),
            baseline_path.as_ref(),
            approve_baseline_path.as_ref(),
            diff_path.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            if !path.to_string_lossy().contains("{scale}") {
                return Err("multiple scale factors require {scale} in image paths".into());
            }
        }
    }
    if viewports.len() > 1 {
        for path in [
            snapshot_path.as_ref(),
            baseline_path.as_ref(),
            approve_baseline_path.as_ref(),
            diff_path.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            let path = path.to_string_lossy();
            if !path.contains("{width}") || !path.contains("{height}") {
                return Err("multi-viewport image paths must include {width} and {height}".into());
            }
        }
    }
    if sample_times_ms.len() > 1 {
        for path in [
            snapshot_path.as_ref(),
            baseline_path.as_ref(),
            approve_baseline_path.as_ref(),
            diff_path.as_ref(),
        ]
        .into_iter()
        .flatten()
        {
            if !path.to_string_lossy().contains("{time}") {
                return Err("multiple animation samples require {time} in image paths".into());
            }
        }
    }
    let minimum_window_size = [runtime.window.min_width, runtime.window.min_height];
    let mut first_runtime = Some(runtime);
    let mut compile_ms_total = compile_ms;
    let mut build_layout_ms = 0.0;
    let mut initial_build_max_ms = 0.0f64;
    let mut headless_frame_max_ms = 0.0f64;
    let mut action_timings = Vec::new();
    let mut click_timings = Vec::new();
    let mut type_timings = Vec::new();
    let mut key_press_timings = Vec::new();
    let mut scale_change_timings = Vec::new();
    let mut system_theme_timings = Vec::new();
    let mut window_focus_timings = Vec::new();
    let mut cursor_assertions = Vec::new();
    let mut ime_cursor_area_assertions = Vec::new();
    let mut file_drop_timings = Vec::new();
    let mut ime_input_assertions = Vec::new();
    let mut window_title_assertions = Vec::new();
    let mut scroll_timings = Vec::new();
    let mut reports = Vec::with_capacity(viewports.len() * scales.len());
    let mut regression_failed = false;
    let mut centering_failed = false;
    let mut bounds_failed = false;
    let mut alignment_failed = false;
    let mut overlap_failed = false;
    let mut gap_failed = false;
    let mut stationary_failed = false;
    let mut motion_failed = false;
    let mut settled_failed = false;
    let mut click_budget_failed = false;
    let mut cursor_assertion_failed = false;
    let mut ime_cursor_area_failed = false;
    let mut ime_input_assertion_failed = false;
    let mut window_title_assertion_failed = false;
    let mut overflow_budget_failed = false;
    let mut overflow_assertion_failed = false;
    let mut paint_clip_assertion_failed = false;
    let mut text_clip_budget_failed = false;
    let mut visual_center_failed = false;
    for viewport in viewports.iter().copied() {
        let within_minimum_window_size =
            viewport_within_minimum_size(viewport, minimum_window_size);
        for scale in scales.iter().copied() {
            let mut runtime = if let Some(runtime) = first_runtime.take() {
                runtime
            } else {
                let started = std::time::Instant::now();
                let runtime = compile(&path, &source).map_err(|error| error.to_string())?;
                compile_ms_total += started.elapsed().as_secs_f64() * 1000.0;
                runtime
            };
            if let Some(dir) = assets_dir.as_ref() {
                register_assets_dir(&mut runtime, dir)?;
            }
            let started = std::time::Instant::now();
            for (name, raw) in &injection_bindings {
                let value = parse_binding_value(raw);
                runtime
                    .set_binding(name, value)
                    .map_err(|diagnostic| format!("--bindings `{name}`: {diagnostic}"))?;
            }
            let mut harness =
                ame_ui::testing::UiTestHarness::new_with_scale_factor(runtime, viewport, scale)
                    .map_err(|error| error.to_string())?;
            if full_bleed {
                harness
                    .set_full_bleed(true)
                    .map_err(|error| error.to_string())?;
            }
            let mut run_scale_changes = Vec::new();
            let mut pointer_position = None;
            let initial_frame_ms = started.elapsed().as_secs_f64() * 1000.0;
            build_layout_ms += initial_frame_ms;
            initial_build_max_ms = initial_build_max_ms.max(initial_frame_ms);
            if !sample_times_ms.is_empty() {
                harness.reset_animation_clock();
            }
            for interaction in &interactions {
                match interaction {
                    MeasureInteraction::Action(action) => {
                        let started = std::time::Instant::now();
                        harness
                            .app_mut()
                            .invoke_action(action)
                            .map_err(|error| error.to_string())?;
                        let dispatch_ms = started.elapsed().as_secs_f64() * 1000.0;
                        let started = std::time::Instant::now();
                        harness.refresh().map_err(|error| error.to_string())?;
                        let rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                        headless_frame_max_ms = headless_frame_max_ms.max(dispatch_ms + rebuild_ms);
                        action_timings.push(serde_json::json!({
                            "action": action,
                            "viewport": [viewport.width, viewport.height],
                            "scale_factor": harness.scale_factor(),
                            "dispatch_ms": dispatch_ms,
                            "rebuild_ms": rebuild_ms,
                        }));
                    }
                    MeasureInteraction::Click(label) => {
                        let target = harness.find_interactive(label).ok_or_else(|| {
                            format!("could not find an interactive target labeled `{label}`")
                        })?;
                        let started = std::time::Instant::now();
                        let activated = harness
                            .click_interactive(target)
                            .map_err(|error| error.to_string())?;
                        if !activated {
                            return Err(format!(
                                "interactive target `{label}` could not be activated"
                            ));
                        }
                        let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                        headless_frame_max_ms = headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                        if max_click_dispatch_ms
                            .is_some_and(|budget| dispatch_and_rebuild_ms > budget)
                        {
                            click_budget_failed = true;
                        }
                        click_timings.push(serde_json::json!({
                            "label": label,
                            "target": target,
                            "viewport": [viewport.width, viewport.height],
                            "scale_factor": harness.scale_factor(),
                            "dispatch_and_rebuild_ms": dispatch_and_rebuild_ms,
                        }));
                    }
                    MeasureInteraction::Type { field, text } => {
                        let started = std::time::Instant::now();
                        let changed = harness
                            .type_text_in_field(field, text)
                            .map_err(|error| error.to_string())?;
                        if !changed {
                            return Err(format!(
                                "text input `{field}` did not accept the supplied text"
                            ));
                        }
                        let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                        headless_frame_max_ms = headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                        type_timings.push(serde_json::json!({
                            "field": field,
                            "inserted_characters": text.chars().count(),
                            "changed": changed,
                            "viewport": [viewport.width, viewport.height],
                            "scale_factor": harness.scale_factor(),
                            "dispatch_and_rebuild_ms": dispatch_and_rebuild_ms,
                        }));
                    }
                    MeasureInteraction::KeyPress {
                        field,
                        key,
                        modifiers,
                    } => {
                        let started = std::time::Instant::now();
                        let handled = harness
                            .press_text_key_in_field(field, key, *modifiers)
                            .map_err(|error| error.to_string())?;
                        if !handled {
                            return Err(format!("text input `{field}` did not handle key `{key}`"));
                        }
                        let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                        headless_frame_max_ms = headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                        key_press_timings.push(serde_json::json!({
                            "field": field,
                            "key": key,
                            "modifiers": modifiers,
                            "viewport": [viewport.width, viewport.height],
                            "scale_factor": harness.scale_factor(),
                            "dispatch_and_rebuild_ms": dispatch_and_rebuild_ms,
                        }));
                    }
                    MeasureInteraction::Tab { reverse } => {
                        let started = std::time::Instant::now();
                        let changed = harness
                            .tab_and_rebuild(*reverse)
                            .map_err(|error| error.to_string())?;
                        let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                        headless_frame_max_ms = headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                        focus_timings.push(serde_json::json!({
                            "direction": if *reverse { "previous" } else { "next" },
                            "focus_changed": changed,
                            "viewport": [viewport.width, viewport.height],
                            "scale_factor": harness.scale_factor(),
                            "dispatch_and_rebuild_ms": dispatch_and_rebuild_ms,
                        }));
                    }
                    MeasureInteraction::PointerMove { x, y } => {
                        pointer_position = Some((*x, *y));
                        let started = std::time::Instant::now();
                        let hover_changed = harness
                            .move_pointer(*x, *y)
                            .map_err(|error| error.to_string())?;
                        let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                        headless_frame_max_ms = headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                        pointer_timings.push(serde_json::json!({
                            "position": [x, y],
                            "hover_changed": hover_changed,
                            "viewport": [viewport.width, viewport.height],
                            "scale_factor": harness.scale_factor(),
                            "dispatch_and_rebuild_ms": dispatch_and_rebuild_ms,
                        }));
                    }
                    MeasureInteraction::ScaleChange { scale_factor } => {
                        if !scale_factor.is_finite() || !(0.25..=8.0).contains(scale_factor) {
                            return Err("scale change factors must be between 0.25 and 8".into());
                        }
                        let previous_scale = harness.scale_factor();
                        let started = std::time::Instant::now();
                        // Re-run layout at the new logical-to-physical scale, just as a DPI change requires.
                        harness
                            .set_scale_factor(*scale_factor)
                            .map_err(|error| error.to_string())?;
                        let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                        headless_frame_max_ms = headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                        let timing = serde_json::json!({
                            "from": previous_scale,
                            "to": scale_factor,
                            "viewport": [viewport.width, viewport.height],
                            "dispatch_and_rebuild_ms": dispatch_and_rebuild_ms,
                        });
                        scale_change_timings.push(timing.clone());
                        run_scale_changes.push(timing);
                    }
                    MeasureInteraction::SystemThemeChange { dark } => {
                        let started = std::time::Instant::now();
                        harness
                            .app_mut()
                            .on_event(&ame_ui::event::AmeEvent::SystemThemeChanged { dark: *dark });
                        harness.refresh().map_err(|error| error.to_string())?;
                        let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                        headless_frame_max_ms = headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                        system_theme_timings.push(serde_json::json!({
                            "theme": if *dark { "dark" } else { "light" },
                            "viewport": [viewport.width, viewport.height],
                            "scale_factor": harness.scale_factor(),
                            "dispatch_and_rebuild_ms": dispatch_and_rebuild_ms,
                        }));
                    }
                    MeasureInteraction::WindowFocusChange { focused } => {
                        let started = std::time::Instant::now();
                        let changed = harness
                            .set_window_focused(*focused)
                            .map_err(|error| error.to_string())?;
                        let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                        headless_frame_max_ms = headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                        window_focus_timings.push(serde_json::json!({
                            "focused": focused,
                            "changed": changed,
                            "viewport": [viewport.width, viewport.height],
                            "scale_factor": harness.scale_factor(),
                            "dispatch_and_rebuild_ms": dispatch_and_rebuild_ms,
                        }));
                    }
                    MeasureInteraction::AssertCursor(expected) => {
                        let Some((x, y)) = pointer_position else {
                            return Err("--assert-cursor requires a preceding --pointer X,Y".into());
                        };
                        let actual = harness.cursor_icon_at(x, y);
                        let expected = match expected.as_str() {
                            "col-resize" => "ew-resize",
                            "row-resize" => "ns-resize",
                            other => other,
                        };
                        let passed = actual == expected;
                        cursor_assertion_failed |= !passed;
                        cursor_assertions.push(serde_json::json!({
                            "position": [x, y],
                            "expected": expected,
                            "actual": actual,
                            "passed": passed,
                            "viewport": [viewport.width, viewport.height],
                            "scale_factor": harness.scale_factor(),
                        }));
                    }
                    MeasureInteraction::AssertImeCursorArea(expected) => {
                        let actual = harness.ime_cursor_area_physical().ok_or_else(|| {
                            "--assert-ime-cursor-area requires a focused editable text field"
                                .to_owned()
                        })?;
                        let passed = actual
                            .iter()
                            .zip(expected)
                            .all(|(actual, expected)| (actual - expected).abs() <= 0.01);
                        ime_cursor_area_failed |= !passed;
                        ime_cursor_area_assertions.push(serde_json::json!({
                            "expected": expected,
                            "actual": actual,
                            "tolerance_physical_pixels": 0.01,
                            "passed": passed,
                            "viewport": [viewport.width, viewport.height],
                            "scale_factor": harness.scale_factor(),
                        }));
                    }
                    MeasureInteraction::DropFile(path) => {
                        let Some((x, y)) = pointer_position else {
                            return Err("--drop-file requires a preceding --pointer X,Y".into());
                        };
                        let started = std::time::Instant::now();
                        let accepted = harness
                            .drop_file(path, x, y)
                            .map_err(|error| error.to_string())?;
                        let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                        headless_frame_max_ms = headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                        file_drop_timings.push(serde_json::json!({
                            "path": path,
                            "position": [x, y],
                            "accepted": accepted,
                            "viewport": [viewport.width, viewport.height],
                            "scale_factor": harness.scale_factor(),
                            "dispatch_and_rebuild_ms": dispatch_and_rebuild_ms,
                        }));
                    }
                    MeasureInteraction::AssertImeAllowed(expected) => {
                        let actual = harness.ime_allowed();
                        let passed = actual == *expected;
                        ime_input_assertion_failed |= !passed;
                        ime_input_assertions.push(serde_json::json!({
                            "kind": "allowed",
                            "expected": expected,
                            "actual": actual,
                            "passed": passed,
                            "viewport": [viewport.width, viewport.height],
                        }));
                    }
                    MeasureInteraction::AssertImePurpose(expected) => {
                        let actual = harness.ime_purpose().ok_or_else(|| {
                            "--assert-ime-purpose requires a focused editable text field".to_owned()
                        })?;
                        let passed = actual == expected.as_str();
                        ime_input_assertion_failed |= !passed;
                        ime_input_assertions.push(serde_json::json!({
                            "kind": "purpose",
                            "expected": expected,
                            "actual": actual,
                            "passed": passed,
                            "viewport": [viewport.width, viewport.height],
                        }));
                    }
                    MeasureInteraction::PinchZoom { scale } => {
                        let Some((x, y)) = pointer_position else {
                            return Err("--pinch-zoom requires a preceding --pointer X,Y".into());
                        };
                        // Ame's gesture uses relative magnification: 1.25x becomes +0.25.
                        let delta = scale - 1.0;
                        let started = std::time::Instant::now();
                        let consumed_phases = harness
                            .pinch_gesture_at(x, y, delta)
                            .map_err(|error| error.to_string())?;
                        let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                        headless_frame_max_ms = headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                        gesture_timings.push(serde_json::json!({
                            "kind": "pinch",
                            "scale": scale,
                            "delta": delta,
                            "position": [x, y],
                            "consumed_phases": consumed_phases,
                            "viewport": [viewport.width, viewport.height],
                            "dispatch_and_rebuild_ms": dispatch_and_rebuild_ms,
                        }));
                    }
                }
            }
            // Read after interactions because the app may derive its title from state.
            // This mirrors the native runtime's base title plus unsaved marker policy.
            let actual_window_title = harness.window_title();
            if let Some(expected) = &expected_window_title {
                let passed = actual_window_title.as_deref() == Some(expected.as_str());
                window_title_assertion_failed |= !passed;
                window_title_assertions.push(serde_json::json!({
                    "expected": expected,
                    "actual": actual_window_title,
                    "passed": passed,
                    "viewport": [viewport.width, viewport.height],
                    "scale_factor": harness.scale_factor(),
                }));
            }
            let final_scale = harness.scale_factor();
            for [x, y, delta_x, delta_y] in scrolls.iter().copied() {
                let started = std::time::Instant::now();
                let consumed = harness
                    .scroll_at(x, y, delta_x, delta_y, true)
                    .map_err(|error| error.to_string())?;
                let dispatch_and_rebuild_ms = started.elapsed().as_secs_f64() * 1000.0;
                headless_frame_max_ms = headless_frame_max_ms.max(dispatch_and_rebuild_ms);
                scroll_timings.push(serde_json::json!({
                    "position": [x, y], "delta": [delta_x, delta_y], "consumed": consumed,
                    "viewport": [viewport.width, viewport.height],
                    "scale_factor": harness.scale_factor(),
                    "dispatch_and_rebuild_ms": dispatch_and_rebuild_ms,
                }));
            }
            if let Some(offset) = scroll_y {
                if let Some((actual, viewport_height, max_offset)) = harness
                    .set_primary_scroll_y(offset)
                    .map_err(|error| error.to_string())?
                {
                    scroll_timings.push(serde_json::json!({
                        "kind": "absolute_y",
                        "requested": offset,
                        "actual": actual,
                        "viewport_height": viewport_height,
                        "max_offset": max_offset,
                        "viewport": [viewport.width, viewport.height],
                        "scale_factor": harness.scale_factor(),
                    }));
                } else {
                    return Err("--scroll-y requires a vertical ScrollView".into());
                }
            }
            if let Some(offset) = scroll_x {
                if let Some((actual, viewport_width, max_offset)) = harness
                    .set_primary_scroll_x(offset)
                    .map_err(|error| error.to_string())?
                {
                    scroll_timings.push(serde_json::json!({
                        "kind": "absolute_x",
                        "requested": offset,
                        "actual": actual,
                        "viewport_width": viewport_width,
                        "max_offset": max_offset,
                        "viewport": [viewport.width, viewport.height],
                        "scale_factor": harness.scale_factor(),
                    }));
                } else {
                    return Err("--scroll-x requires a horizontal scroll view".into());
                }
            }
            if sample_times_ms.is_empty() {
                let frame = measure_frame(
                    &mut harness,
                    viewport,
                    final_scale,
                    None,
                    &snapshot_path,
                    full_page,
                    &baseline_path,
                    &approve_baseline_path,
                    &diff_path,
                    pixel_threshold,
                    max_changed_ratio,
                    &centering_requests,
                    center_tolerance,
                    &bounds_requests,
                    bounds_tolerance,
                    &text_requests,
                    &mut text_assertion_failed,
                    &focus_requests,
                    &mut focus_assertion_failed,
                    &state_requests,
                    &mut state_assertion_failed,
                    &size_range_requests,
                    &mut size_range_failed,
                    &alignment_requests,
                    &overlap_requests,
                    &gap_requests,
                    &visual_alignment_requests,
                    alignment_tolerance,
                    overlap_tolerance,
                    gap_tolerance,
                    &mut alignment_failed,
                    &mut overlap_failed,
                    &mut gap_failed,
                    &ink_centered_labels,
                    &ink_layout_centered_labels,
                    ink_center_tolerance,
                    &visual_center_labels,
                    &visual_center_layout_labels,
                    visual_center_tolerance,
                    &mut visual_center_failed,
                    &mut regression_failed,
                    &mut centering_failed,
                    &mut bounds_failed,
                    max_overflows,
                    max_clipped_text_pixels,
                    &no_overflow_labels,
                    &no_clip_labels,
                    &mut overflow_budget_failed,
                    &mut overflow_assertion_failed,
                    &mut paint_clip_assertion_failed,
                    &mut text_clip_budget_failed,
                )?;
                reports.push(serde_json::json!({
                    "viewport": [viewport.width, viewport.height],
                    "window_title": actual_window_title,
                    "within_minimum_window_size": within_minimum_window_size,
                    "initial_scale_factor": scale,
                    "scale_factor": final_scale,
                    "scale_changes": run_scale_changes,
                    "initial_build_layout_record_ms": initial_frame_ms,
                    "report": frame["report"],
                    "diagnostics_ms": frame["diagnostics_ms"],
                    "visual_regression": frame["visual_regression"],
                    "center_assertions": frame["center_assertions"],
                    "bounds_assertions": frame["bounds_assertions"],
                    "text_assertions": frame["text_assertions"],
                    "focus_assertions": frame["focus_assertions"],
                    "state_assertions": frame["state_assertions"],
                    "size_range_assertions": frame["size_range_assertions"],
                    "alignment_assertions": frame["alignment_assertions"],
                    "overlap_assertions": frame["overlap_assertions"],
                    "gap_assertions": frame["gap_assertions"],
                    "visual_alignment_assertions": frame["visual_alignment_assertions"],
                    "ink_center_assertions": frame["ink_center_assertions"],
                    "ink_layout_center_assertions": frame["ink_layout_center_assertions"],
                    "visual_center_assertions": frame["visual_center_assertions"],
                    "layout_assertions": frame["layout_assertions"],
                    "overflow_assertions": frame["overflow_assertions"],
                    "paint_clip_assertions": frame["paint_clip_assertions"],
                    "text_clip_assertions": frame["text_clip_assertions"],
                }));
            } else {
                let mut previous_ms = 0;
                let mut samples = Vec::with_capacity(sample_times_ms.len());
                for sample_ms in &sample_times_ms {
                    let sample_started = std::time::Instant::now();
                    harness
                        .advance_animation_time(std::time::Duration::from_millis(
                            sample_ms - previous_ms,
                        ))
                        .map_err(|error| error.to_string())?;
                    let sample_frame_ms = sample_started.elapsed().as_secs_f64() * 1000.0;
                    headless_frame_max_ms = headless_frame_max_ms.max(sample_frame_ms);
                    previous_ms = *sample_ms;
                    let frame = measure_frame(
                        &mut harness,
                        viewport,
                        final_scale,
                        Some(*sample_ms),
                        &snapshot_path,
                        full_page,
                        &baseline_path,
                        &approve_baseline_path,
                        &diff_path,
                        pixel_threshold,
                        max_changed_ratio,
                        &centering_requests,
                        center_tolerance,
                        &bounds_requests,
                        bounds_tolerance,
                        &text_requests,
                        &mut text_assertion_failed,
                        &focus_requests,
                        &mut focus_assertion_failed,
                        &state_requests,
                        &mut state_assertion_failed,
                        &size_range_requests,
                        &mut size_range_failed,
                        &alignment_requests,
                        &overlap_requests,
                        &gap_requests,
                        &visual_alignment_requests,
                        alignment_tolerance,
                        overlap_tolerance,
                        gap_tolerance,
                        &mut alignment_failed,
                        &mut overlap_failed,
                        &mut gap_failed,
                        &ink_centered_labels,
                        &ink_layout_centered_labels,
                        ink_center_tolerance,
                        &visual_center_labels,
                        &visual_center_layout_labels,
                        visual_center_tolerance,
                        &mut visual_center_failed,
                        &mut regression_failed,
                        &mut centering_failed,
                        &mut bounds_failed,
                        max_overflows,
                        max_clipped_text_pixels,
                        &no_overflow_labels,
                        &no_clip_labels,
                        &mut overflow_budget_failed,
                        &mut overflow_assertion_failed,
                        &mut paint_clip_assertion_failed,
                        &mut text_clip_budget_failed,
                    )?;
                    samples.push(serde_json::json!({"time_ms": sample_ms, "frame_ms": sample_frame_ms, "frame": frame}));
                }
                let (stationary_results, stationary_match) =
                    stationary_assertions(&samples, &stationary_labels, stationary_tolerance);
                stationary_failed |= !stationary_match;
                let (motion_results, motion_match) =
                    motion_assertions(&samples, &motion_labels, motion_tolerance);
                motion_failed |= !motion_match;
                let (settled_results, settled_match) =
                    settled_assertions(&samples, &settled_labels, settled_tolerance);
                settled_failed |= !settled_match;
                reports.push(serde_json::json!({"viewport": [viewport.width, viewport.height], "window_title": actual_window_title, "within_minimum_window_size": within_minimum_window_size, "initial_scale_factor": scale, "scale_factor": final_scale, "scale_changes": run_scale_changes, "initial_build_layout_record_ms": initial_frame_ms, "animation_samples": samples, "stationary_assertions": stationary_results, "motion_assertions": motion_results, "settled_assertions": settled_results}));
            }
        }
    }
    let headless_frame_budget_passed =
        max_headless_frame_ms.is_none_or(|budget| headless_frame_max_ms <= budget);
    let output = if reports.len() == 1 && sample_times_ms.is_empty() {
        let report = reports.remove(0);
        serde_json::json!({
            "compile_ms": compile_ms_total,
            "window_constraints": { "min_size": minimum_window_size },
            "viewport_within_minimum_window_size": report["within_minimum_window_size"],
            "visual_center_assertions_passed": !visual_center_failed,
            "bounds_assertions_passed": !bounds_failed,
            "text_assertions_passed": !text_assertion_failed,
            "focus_assertions_passed": !focus_assertion_failed,
            "state_assertions_passed": !state_assertion_failed,
            "size_range_assertions_passed": !size_range_failed,
            "actions": action_timings,
            "clicks": click_timings,
            "typing": type_timings,
            "key_presses": key_press_timings,
            "scale_changes": scale_change_timings,
            "system_theme_changes": system_theme_timings,
            "window_focus_changes": window_focus_timings,
            "cursor_assertions": cursor_assertions,
            "cursor_assertions_passed": !cursor_assertion_failed,
            "ime_cursor_area_assertions": ime_cursor_area_assertions,
            "ime_cursor_area_assertions_passed": !ime_cursor_area_failed,
            "file_drops": file_drop_timings,
            "ime_input_assertions": ime_input_assertions,
            "ime_input_assertions_passed": !ime_input_assertion_failed,
            "window_title_assertions": window_title_assertions,
            "window_title_assertions_passed": !window_title_assertion_failed,
            "focus_moves": focus_timings,
            "click_dispatch_budget_ms": max_click_dispatch_ms,
            "click_dispatch_budget_passed": !click_budget_failed,
            "headless_frame_budget_ms": max_headless_frame_ms,
            "headless_frame_budget_passed": headless_frame_budget_passed,
            "headless_frame_max_ms": headless_frame_max_ms,
            "initial_build_layout_record_ms": report["initial_build_layout_record_ms"],
            "motion_assertions_passed": !motion_failed,
            "settled_assertions_passed": !settled_failed,
            "overlap_assertions_passed": !overlap_failed,
            "gap_assertions_passed": !gap_failed,
            "overflow_budget_passed": !overflow_budget_failed,
            "overflow_assertions_passed": !overflow_assertion_failed,
            "paint_clip_assertions_passed": !paint_clip_assertion_failed,
            "text_clip_budget_passed": !text_clip_budget_failed,
            "pointer_moves": pointer_timings,
            "gestures": gesture_timings,
            "scrolls": scroll_timings,
            "headless_build_layout_and_record_ms": build_layout_ms,
            "diagnostics_ms": report["diagnostics_ms"],
            "window_title": report["window_title"],
            "timing_scope": "CPU wall time; excludes GPU execution, native event loop and presentation",
            "report": report["report"],
            "visual_regression": report["visual_regression"],
            "center_assertions": report["center_assertions"],
            "bounds_assertions": report["bounds_assertions"],
            "text_assertions": report["text_assertions"],
            "focus_assertions": report["focus_assertions"],
            "state_assertions": report["state_assertions"],
            "size_range_assertions": report["size_range_assertions"],
            "alignment_assertions": report["alignment_assertions"],
            "overlap_assertions": report["overlap_assertions"],
            "gap_assertions": report["gap_assertions"],
            "visual_alignment_assertions": report["visual_alignment_assertions"],
            "ink_center_assertions": report["ink_center_assertions"],
            "ink_layout_center_assertions": report["ink_layout_center_assertions"],
            "visual_center_assertions": report["visual_center_assertions"],
            "layout_assertions": report["layout_assertions"],
            "overflow_assertions": report["overflow_assertions"],
            "paint_clip_assertions": report["paint_clip_assertions"],
            "text_clip_assertions": report["text_clip_assertions"],
            "tracked_labels": tracked_labels,
        })
    } else {
        serde_json::json!({
            "compile_ms": compile_ms_total,
            "window_constraints": { "min_size": minimum_window_size },
            "visual_center_assertions_passed": !visual_center_failed,
            "bounds_assertions_passed": !bounds_failed,
            "text_assertions_passed": !text_assertion_failed,
            "focus_assertions_passed": !focus_assertion_failed,
            "state_assertions_passed": !state_assertion_failed,
            "size_range_assertions_passed": !size_range_failed,
            "actions": action_timings,
            "clicks": click_timings,
            "typing": type_timings,
            "key_presses": key_press_timings,
            "scale_changes": scale_change_timings,
            "system_theme_changes": system_theme_timings,
            "window_focus_changes": window_focus_timings,
            "cursor_assertions": cursor_assertions,
            "cursor_assertions_passed": !cursor_assertion_failed,
            "ime_cursor_area_assertions": ime_cursor_area_assertions,
            "ime_cursor_area_assertions_passed": !ime_cursor_area_failed,
            "file_drops": file_drop_timings,
            "ime_input_assertions": ime_input_assertions,
            "ime_input_assertions_passed": !ime_input_assertion_failed,
            "window_title_assertions": window_title_assertions,
            "window_title_assertions_passed": !window_title_assertion_failed,
            "focus_moves": focus_timings,
            "click_dispatch_budget_ms": max_click_dispatch_ms,
            "click_dispatch_budget_passed": !click_budget_failed,
            "headless_frame_budget_ms": max_headless_frame_ms,
            "headless_frame_budget_passed": headless_frame_budget_passed,
            "headless_frame_max_ms": headless_frame_max_ms,
            "motion_assertions_passed": !motion_failed,
            "settled_assertions_passed": !settled_failed,
            "overlap_assertions_passed": !overlap_failed,
            "gap_assertions_passed": !gap_failed,
            "overflow_budget_passed": !overflow_budget_failed,
            "overflow_assertions_passed": !overflow_assertion_failed,
            "paint_clip_assertions_passed": !paint_clip_assertion_failed,
            "text_clip_budget_passed": !text_clip_budget_failed,
            "pointer_moves": pointer_timings,
            "gestures": gesture_timings,
            "scrolls": scroll_timings,
            "headless_build_layout_and_record_ms": build_layout_ms,
            "timing_scope": "CPU wall time; excludes GPU execution, native event loop and presentation",
            "reports": reports,
            "tracked_labels": tracked_labels,
        })
    };
    let output = if output_format == "summary" {
        summarize_measurement_output(&output)
    } else {
        output
    };
    println!(
        "{}",
        serde_json::to_string_pretty(&output).map_err(|error| error.to_string())?
    );
    if regression_failed {
        return Err(
            "visual regression exceeded --max-changed-ratio for at least one viewport".into(),
        );
    }
    if centering_failed {
        return Err("one or more requested centering assertions failed".into());
    }
    if bounds_failed {
        return Err("one or more requested absolute-bounds assertions failed".into());
    }
    if text_assertion_failed {
        return Err("one or more requested visible-text assertions failed".into());
    }
    if focus_assertion_failed {
        return Err("one or more requested keyboard-focus assertions failed".into());
    }
    if state_assertion_failed {
        return Err("one or more requested state-value assertions failed".into());
    }
    if size_range_failed {
        return Err("one or more requested size-range assertions failed".into());
    }
    if alignment_failed {
        return Err("one or more requested sibling-alignment assertions failed".into());
    }
    if overlap_failed {
        return Err("one or more requested no-overlap assertions failed".into());
    }
    if gap_failed {
        return Err("one or more requested spacing assertions failed".into());
    }
    if stationary_failed {
        return Err("one or more requested stationary-layout assertions failed".into());
    }
    if motion_failed {
        return Err("one or more requested motion assertions failed".into());
    }
    if settled_failed {
        return Err("one or more requested settled-layout assertions failed".into());
    }
    if click_budget_failed {
        return Err("one or more click dispatches exceeded --max-click-dispatch-ms".into());
    }
    if !headless_frame_budget_passed {
        return Err("one or more headless frames exceeded --max-headless-frame-ms".into());
    }
    if cursor_assertion_failed {
        return Err("one or more --assert-cursor checks failed".into());
    }
    if ime_cursor_area_failed {
        return Err("one or more --assert-ime-cursor-area checks failed".into());
    }
    if ime_input_assertion_failed {
        return Err("one or more IME allowed/purpose assertions failed".into());
    }
    if window_title_assertion_failed {
        return Err("one or more --assert-window-title checks failed".into());
    }
    if overflow_budget_failed {
        return Err("one or more viewports exceeded --max-overflows".into());
    }
    if overflow_assertion_failed {
        return Err("one or more --assert-no-overflow checks failed".into());
    }
    if paint_clip_assertion_failed {
        return Err("one or more --assert-no-clip checks failed".into());
    }
    if text_clip_budget_failed {
        return Err("one or more viewports exceeded --max-clipped-text-pixels".into());
    }
    if visual_center_failed {
        return Err("one or more visual-center assertions failed".into());
    }
    Ok(())
}

pub(super) fn measurement_output_path(
    path: &std::path::Path,
    viewport: ame_ui::app::Viewport,
    scale: f32,
    sample_ms: Option<u64>,
) -> PathBuf {
    PathBuf::from(
        path.to_string_lossy()
            .replace("{width}", &viewport.width.to_string())
            .replace("{height}", &viewport.height.to_string())
            .replace("{scale}", &scale.to_string())
            .replace("{time}", &sample_ms.unwrap_or_default().to_string()),
    )
}

pub(super) fn expand_width_sweep(spec: &str) -> Result<Vec<u32>, String> {
    let parts: Vec<_> = spec.split(':').collect();
    let [minimum, maximum, step] = parts.as_slice() else {
        return Err("width sweep must be MIN:MAX:STEP".into());
    };
    let minimum = minimum
        .parse::<u32>()
        .map_err(|_| "invalid width sweep minimum")?;
    let maximum = maximum
        .parse::<u32>()
        .map_err(|_| "invalid width sweep maximum")?;
    let step = step
        .parse::<u32>()
        .map_err(|_| "invalid width sweep step")?;
    if minimum == 0 || maximum > 32768 || minimum > maximum || step == 0 {
        return Err("width sweep must satisfy 1 <= MIN <= MAX <= 32768 and STEP > 0".into());
    }

    let span = u64::from(maximum - minimum);
    let step = u64::from(step);
    let sample_count = span.div_ceil(step) + 1;
    if sample_count > 256 {
        return Err("width sweep may contain at most 256 viewport samples".into());
    }

    let mut widths = Vec::with_capacity(sample_count as usize);
    let mut current = u64::from(minimum);
    let maximum = u64::from(maximum);
    while current < maximum {
        widths.push(current as u32);
        current = (current + step).min(maximum);
    }
    widths.push(maximum as u32);
    Ok(widths)
}

pub(super) fn viewport_within_minimum_size(
    viewport: ame_ui::app::Viewport,
    minimum: [f64; 2],
) -> bool {
    viewport.width as f64 >= minimum[0] && viewport.height as f64 >= minimum[1]
}

#[path = "measure/assertions.rs"]
mod assertions;
#[path = "measure/frame.rs"]
mod frame;
pub(super) use assertions::*;
use frame::measure_frame;

#[path = "measure/summary.rs"]
mod summary;
pub(super) use summary::summarize_measurement_output;
/// REQ-390: load every supported image in `dir` (png/jpg/jpeg/webp/gif/svg)
/// and register it under its file stem with revision 1 so `.ame` apps with
/// `AssetImage` widgets render real images in offscreen snapshots.
fn register_assets_dir(
    runtime: &mut ame_ui::lang::AmeRuntime,
    dir: &std::path::Path,
) -> Result<(), String> {
    let entries = std::fs::read_dir(dir).map_err(|error| {
        format!(
            "--assets `{}`: could not read directory: {error}",
            dir.display()
        )
    })?;
    let mut registered = 0usize;
    for entry in entries {
        let entry = entry.map_err(|error| format!("--assets read_dir entry: {error}"))?;
        let path = entry.path();
        let Some(stem) = path
            .file_stem()
            .map(|stem| stem.to_string_lossy().into_owned())
        else {
            continue;
        };
        let Some(extension) = path
            .extension()
            .map(|extension| extension.to_string_lossy().into_owned())
        else {
            continue;
        };
        let mime = match extension.to_ascii_lowercase().as_str() {
            "png" => ame_ui::asset::AssetMime::Png,
            "jpg" | "jpeg" => ame_ui::asset::AssetMime::Jpeg,
            "webp" => ame_ui::asset::AssetMime::Webp,
            "gif" => ame_ui::asset::AssetMime::Gif,
            "svg" => ame_ui::asset::AssetMime::Svg,
            _ => continue,
        };
        let bytes = std::fs::read(&path).map_err(|error| {
            format!(
                "--assets `{}`: could not read file: {error}",
                path.display()
            )
        })?;
        if bytes.is_empty() {
            continue;
        }
        runtime
            .register_asset(
                stem,
                1,
                ame_ui::asset::AssetData::new(mime, bytes)
                    .map_err(|error| format!("--assets `{}`: {error}", path.display()))?,
            )
            .map_err(|error| error.to_string())?;
        registered += 1;
    }
    if registered == 0 {
        return Err(format!(
            "--assets `{}`: no supported images (png/jpg/jpeg/webp/svg) found",
            dir.display()
        ));
    }
    Ok(())
}
