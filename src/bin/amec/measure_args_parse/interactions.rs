use super::super::*;
use super::ParsedArgs;

pub(super) fn try_parse_interaction(
    flag: &str,
    value: &str,
    parsed: &mut ParsedArgs,
) -> Result<bool, String> {
    match flag {
        "--pinch-zoom" => {
            let scale = value
                .parse::<f64>()
                .map_err(|_| "pinch scale must be a finite positive number")?;
            if !scale.is_finite() || scale <= 0.0 || (scale - 1.0).abs() <= f64::EPSILON {
                return Err("pinch scale must be finite, positive, and different from 1".into());
            }
            parsed
                .interactions
                .push(MeasureInteraction::PinchZoom { scale });
        }
        "--change-scale" => {
            let scale_factor = value
                .parse::<f32>()
                .map_err(|_| "invalid scale change factor")?;
            if !scale_factor.is_finite() || scale_factor <= 0.0 {
                return Err("scale change factor must be finite and positive".into());
            }
            parsed
                .interactions
                .push(MeasureInteraction::ScaleChange { scale_factor });
        }
        "--system-theme" => {
            let dark = match value {
                "dark" => true,
                "light" => false,
                _ => return Err("--system-theme must be `light` or `dark`".into()),
            };
            parsed
                .interactions
                .push(MeasureInteraction::SystemThemeChange { dark });
        }
        "--window-focused" => {
            let focused = match value {
                "true" => true,
                "false" => false,
                _ => return Err("--window-focused must be `true` or `false`".into()),
            };
            parsed
                .interactions
                .push(MeasureInteraction::WindowFocusChange { focused });
        }
        "--assert-cursor" => {
            let expected = match value {
                "default" | "pointer" | "text" | "grabbing" | "ew-resize" | "col-resize"
                | "ns-resize" | "row-resize" => value.to_owned(),
                _ => {
                    return Err("--assert-cursor must be default, pointer, text, grabbing, ew-resize, ns-resize, col-resize, or row-resize".into());
                }
            };
            parsed
                .interactions
                .push(MeasureInteraction::AssertCursor(expected));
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
            if !expected.iter().all(|v| v.is_finite())
                || expected[2] <= 0.0
                || expected[3] <= 0.0
            {
                return Err(
                    "IME cursor area must have finite coordinates and positive size".into(),
                );
            }
            parsed
                .interactions
                .push(MeasureInteraction::AssertImeCursorArea(expected));
        }
        "--drop-file" => {
            if value.is_empty() {
                return Err("--drop-file path cannot be empty".into());
            }
            parsed
                .interactions
                .push(MeasureInteraction::DropFile(value.to_owned()));
        }
        "--assert-ime-allowed" => {
            let allowed = match value {
                "true" => true,
                "false" => false,
                _ => return Err("--assert-ime-allowed must be `true` or `false`".into()),
            };
            parsed
                .interactions
                .push(MeasureInteraction::AssertImeAllowed(allowed));
        }
        "--assert-ime-purpose" => {
            if !matches!(value, "normal" | "password") {
                return Err("--assert-ime-purpose must be `normal` or `password`".into());
            }
            parsed
                .interactions
                .push(MeasureInteraction::AssertImePurpose(value.to_owned()));
        }
        "--action" => {
            parsed
                .interactions
                .push(MeasureInteraction::Action(value.to_owned()));
        }
        "--click" => {
            parsed
                .interactions
                .push(MeasureInteraction::Click(value.to_owned()));
        }
        "--type" => {
            let (field, text) = value
                .split_once('=')
                .ok_or("typing must be written `FIELD_PLACEHOLDER=TEXT`")?;
            if field.is_empty() {
                return Err("typing field placeholder cannot be empty".into());
            }
            parsed.interactions.push(MeasureInteraction::Type {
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
            parsed.interactions.push(MeasureInteraction::KeyPress {
                field: field.to_owned(),
                key,
                modifiers,
            });
        }
        "--tab" => {
            let reverse = match value {
                "next" => false,
                "previous" => true,
                _ => return Err("--tab must be `next` or `previous`".into()),
            };
            parsed
                .interactions
                .push(MeasureInteraction::Tab { reverse });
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
            parsed
                .interactions
                .push(MeasureInteraction::PointerMove { x, y });
        }
        "--sample-ms" => {
            parsed.sample_times_ms.push(value.parse::<u64>().map_err(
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
            if !values.iter().all(|v| v.is_finite()) {
                return Err("scroll values must be finite".into());
            }
            parsed.scrolls.push(values);
        }
        _ => return Ok(false),
    }
    Ok(true)
}
