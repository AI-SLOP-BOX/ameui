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
            if !expected.iter().all(|v| v.is_finite()) || expected[2] <= 0.0 || expected[3] <= 0.0 {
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
        "--hover" => {
            if value.trim().is_empty() {
                return Err("--hover target cannot be empty".into());
            }
            parsed
                .interactions
                .push(MeasureInteraction::Hover(value.to_owned()));
        }
        "--click" => {
            parsed
                .interactions
                .push(MeasureInteraction::Click(value.to_owned()));
        }
        "--type" => {
            let (field, text) = crate::target_selector::split_target_and_value(value)
                .ok_or("typing must be written `FIELD_PLACEHOLDER=TEXT` or `SELECTOR=TEXT`")?;
            if field.is_empty() {
                return Err("typing field placeholder cannot be empty".into());
            }
            parsed.interactions.push(MeasureInteraction::Type {
                field: field.to_owned(),
                text: text.to_owned(),
            });
        }
        "--key-press" => {
            let (field, key_spec) = crate::target_selector::split_target_and_value(value).ok_or(
                "key press must be written `FIELD_PLACEHOLDER=KEY` (for example `Notes=Primary+A`)",
            )?;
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
        "--drag-modifiers" => {
            let modifiers = parse_modifier_list(value)?;
            let Some((base, _)) = last_drag_modifiers(parsed) else {
                return Err(
                    "--drag-modifiers must follow --drag, --drag-canvas, or --drag-widget".into(),
                );
            };
            *base = modifiers;
        }
        "--drag-modifiers-at" => {
            let (fraction_raw, mods_raw) = value
                .split_once('=')
                .ok_or("--drag-modifiers-at must be FRACTION=MODIFIERS (for example 0.5=shift)")?;
            let fraction = fraction_raw
                .trim()
                .parse::<f64>()
                .map_err(|_| "drag modifier switch fraction must be a number 0.0..=1.0")?;
            if !fraction.is_finite() || !(0.0..=1.0).contains(&fraction) {
                return Err("drag modifier switch fraction must be between 0.0 and 1.0".into());
            }
            let modifiers = parse_modifier_list(mods_raw)?;
            let Some((_, schedule)) = last_drag_modifiers(parsed) else {
                return Err(
                    "--drag-modifiers-at must follow --drag, --drag-canvas, or --drag-widget"
                        .into(),
                );
            };
            if let Some(existing) = schedule.iter_mut().find(|(at, _)| *at == fraction) {
                existing.1 = modifiers;
            } else {
                schedule.push((fraction, modifiers));
                schedule.sort_by(|a, b| a.0.total_cmp(&b.0));
            }
        }
        "--drag" => {
            let (coords_raw, steps) = match value.split_once('@') {
                Some((coords, steps_raw)) => {
                    let steps = steps_raw.trim().parse::<usize>().map_err(|_| {
                        "drag steps must be a positive integer (1..=500)".to_owned()
                    })?;
                    if steps == 0 || steps > 500 {
                        return Err("drag steps must be between 1 and 500".into());
                    }
                    if parsed.has_explicit_drag_steps {
                        return Err(
                            "conflicting drag step specifications: cannot combine per-drag @STEPS with global --drag-steps"
                                .into(),
                        );
                    }
                    parsed.has_per_drag_steps = true;
                    (coords, Some(steps))
                }
                None => (value, None),
            };
            let (start_raw, end_raw) = coords_raw
                .split_once("->")
                .ok_or_else(|| "drag must be X1,Y1->X2,Y2[@STEPS]".to_owned())?;
            let parse_pt = |raw: &str| -> Result<(f64, f64), String> {
                let vals = raw
                    .trim()
                    .split(',')
                    .map(|v| v.trim().parse::<f64>())
                    .collect::<Result<Vec<_>, _>>()
                    .map_err(|_| "drag must be X1,Y1->X2,Y2[@STEPS]".to_owned())?;
                let [x, y]: [f64; 2] = vals
                    .try_into()
                    .map_err(|_| "drag must be X1,Y1->X2,Y2[@STEPS]".to_owned())?;
                if !x.is_finite() || !y.is_finite() {
                    return Err("drag coordinates must be finite".into());
                }
                Ok((x, y))
            };
            let (start_x, start_y) = parse_pt(start_raw)?;
            let (end_x, end_y) = parse_pt(end_raw)?;
            parsed.interactions.push(MeasureInteraction::Drag {
                start_x,
                start_y,
                end_x,
                end_y,
                steps,
                modifiers: ame_ui::event::KeyModifiers::default(),
                modifiers_at: Vec::new(),
            });
        }
        "--drag-canvas" | "--drag-widget" => {
            let (spec_raw, steps) = match value.split_once('@') {
                Some((spec, steps_raw)) => {
                    let steps = steps_raw.trim().parse::<usize>().map_err(|_| {
                        "drag steps must be a positive integer (1..=500)".to_owned()
                    })?;
                    if steps == 0 || steps > 500 {
                        return Err("drag steps must be between 1 and 500".into());
                    }
                    if parsed.has_explicit_drag_steps {
                        return Err(
                            "conflicting drag step specifications: cannot combine per-drag @STEPS with global --drag-steps"
                                .into(),
                        );
                    }
                    parsed.has_per_drag_steps = true;
                    (spec, Some(steps))
                }
                None => (value, None),
            };
            let (target, delta_raw) = spec_raw
                .rsplit_once(':')
                .ok_or_else(|| format!("{flag} must be TARGET:DX,DY[@STEPS]"))?;
            let target = target.trim();
            if target.is_empty() {
                return Err(format!("{flag} target cannot be empty"));
            }
            let vals = delta_raw
                .trim()
                .split(',')
                .map(|v| v.trim().parse::<f64>())
                .collect::<Result<Vec<_>, _>>()
                .map_err(|_| format!("{flag} must be TARGET:DX,DY[@STEPS]"))?;
            let [dx, dy]: [f64; 2] = vals
                .try_into()
                .map_err(|_| format!("{flag} must be TARGET:DX,DY[@STEPS]"))?;
            if !dx.is_finite() || !dy.is_finite() {
                return Err("drag delta values must be finite".into());
            }
            if flag == "--drag-canvas" {
                parsed.interactions.push(MeasureInteraction::DragCanvas {
                    canvas_id: target.to_owned(),
                    dx,
                    dy,
                    steps,
                    modifiers: ame_ui::event::KeyModifiers::default(),
                    modifiers_at: Vec::new(),
                });
            } else {
                parsed.interactions.push(MeasureInteraction::DragWidget {
                    label: target.to_owned(),
                    dx,
                    dy,
                    steps,
                    modifiers: ame_ui::event::KeyModifiers::default(),
                    modifiers_at: Vec::new(),
                });
            }
        }
        "--drag-steps" => {
            if parsed.has_per_drag_steps {
                return Err(
                    "conflicting drag step specifications: cannot combine global --drag-steps with per-drag @STEPS"
                        .into(),
                );
            }
            let steps = value
                .parse::<usize>()
                .map_err(|_| "drag steps must be a positive integer (1..=500)")?;
            if steps == 0 || steps > 500 {
                return Err("drag steps must be between 1 and 500".into());
            }
            parsed.drag_steps = steps;
            parsed.has_explicit_drag_steps = true;
        }
        "--sample-ms" => {
            parsed.sample_times_ms.push(value.parse::<u64>().map_err(
                |_| "animation sample time must be a non-negative integer in milliseconds",
            )?);
        }
        "--scrub" => {
            let (target, dx_raw) = value
                .split_once('=')
                .ok_or_else(|| "--scrub must be ACTION_OR_LABEL=DX".to_owned())?;
            let target = target.trim();
            if target.is_empty() {
                return Err("--scrub target cannot be empty".into());
            }
            let dx = dx_raw
                .trim()
                .parse::<f64>()
                .map_err(|_| "--scrub DX must be a finite number".to_owned())?;
            if !dx.is_finite() {
                return Err("--scrub DX must be a finite number".into());
            }
            parsed.interactions.push(MeasureInteraction::Scrub {
                target: target.to_owned(),
                dx,
                shift: false,
                alt: false,
            });
        }
        "--shift" => match parsed.interactions.last_mut() {
            Some(MeasureInteraction::Scrub { shift, .. }) => *shift = true,
            Some(MeasureInteraction::Drag { modifiers, .. })
            | Some(MeasureInteraction::DragCanvas { modifiers, .. })
            | Some(MeasureInteraction::DragWidget { modifiers, .. }) => modifiers.shift = true,
            _ => {
                return Err(
                    "--shift must follow --scrub, --drag, --drag-canvas, or --drag-widget".into(),
                );
            }
        },
        "--alt" => match parsed.interactions.last_mut() {
            Some(MeasureInteraction::Scrub { alt, .. }) => *alt = true,
            Some(MeasureInteraction::Drag { modifiers, .. })
            | Some(MeasureInteraction::DragCanvas { modifiers, .. })
            | Some(MeasureInteraction::DragWidget { modifiers, .. }) => modifiers.alt = true,
            _ => {
                return Err(
                    "--alt must follow --scrub, --drag, --drag-canvas, or --drag-widget".into(),
                );
            }
        },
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

fn last_drag_modifiers(
    parsed: &mut ParsedArgs,
) -> Option<(
    &mut ame_ui::event::KeyModifiers,
    &mut Vec<(f64, ame_ui::event::KeyModifiers)>,
)> {
    match parsed.interactions.last_mut()? {
        MeasureInteraction::Drag {
            modifiers,
            modifiers_at,
            ..
        }
        | MeasureInteraction::DragCanvas {
            modifiers,
            modifiers_at,
            ..
        }
        | MeasureInteraction::DragWidget {
            modifiers,
            modifiers_at,
            ..
        } => Some((modifiers, modifiers_at)),
        _ => None,
    }
}
