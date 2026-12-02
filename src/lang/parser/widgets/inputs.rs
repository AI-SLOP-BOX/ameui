//! inputs widget parser.

use super::*;

impl Parser {
    pub(super) fn parse_input_widget(
        &mut self,
        kind: &str,
        _line: usize,
        _column: usize,
        __symbol_token: &Token,
    ) -> Result<Option<Widget>, Diagnostic> {
        if let Some(widget) = self.parse_inputs_tail(kind, _line, _column, __symbol_token)? {
            return Ok(Some(widget));
        }

        let widget = match kind {
            "Spacer" => Ok(Widget::Spacer),
            "Divider" => {
                let mut thickness = 1_u32;
                if self.at_symbol('(') {
                    self.advance();
                    while !self.at_symbol(')') {
                        let line = self.location().0;
                        let column = self.location().1;
                        match self.take_ident("divider option")?.as_str() {
                            "thickness" => {
                                self.expect_symbol(':')?;
                                let value = self.take_u32("divider thickness")?;
                                if value == 0 || value > 16 {
                                    return Err(self.error_at(
                                        line,
                                        column,
                                        "divider thickness must be 1-16 logical pixels",
                                    ));
                                }
                                thickness = value;
                            }
                            other => {
                                return Err(self.error_at(
                                    line,
                                    column,
                                    format!("unknown Divider option `{other}`"),
                                ));
                            }
                        }
                        if !self.at_symbol(')') {
                            self.expect_symbol(',')?;
                        }
                    }
                    self.expect_symbol(')')?;
                }
                Ok(Widget::Misc(Box::new(WidgetMisc::Divider { thickness })))
            }
            "ProgressBar" => {
                self.expect_symbol('(')?;
                let value = if matches!(&self.tokens[self.cursor].kind, TokenKind::Int(_)) {
                    let value = self.take_u32("progress percentage")?;
                    if value > 100 {
                        return Err(
                            self.error_here("progress percentage must be between 0 and 100")
                        );
                    }
                    ProgressBarValue::Literal(value as u8)
                } else {
                    ProgressBarValue::Binding(
                        self.take_ident("Int binding or progress percentage")?,
                    )
                };
                self.expect_symbol(')')?;
                Ok(Widget::ProgressBar(value))
            }
            "DatePicker" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("date picker binding")?;
                let action = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    Some(self.take_ident("date change action")?)
                } else {
                    None
                };
                self.expect_symbol(')')?;
                Ok(Widget::DatePicker { binding, action })
            }
            "Accordion" => {
                self.expect_symbol('(')?;
                let header = self.take_string("accordion header")?;
                let mut expanded = None;
                if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("expanded")?;
                    self.expect_symbol(':')?;
                    expanded = Some(self.parse_expression()?);
                }
                self.expect_symbol(')')?;
                let body = self.parse_widget_block()?;
                Ok(Widget::Accordion {
                    header,
                    expanded,
                    body: Box::new(body),
                })
            }
            "Pagination" => {
                self.expect_symbol('(')?;
                let page = self.take_control_binding("pagination page binding")?;
                self.expect_symbol(',')?;
                let total_pages = self.take_control_binding("pagination total binding")?;
                let action = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    Some(self.take_ident("pagination change action")?)
                } else {
                    None
                };
                self.expect_symbol(')')?;
                Ok(Widget::Pagination {
                    page,
                    total_pages,
                    action,
                })
            }
            "Stepper" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("stepper binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("step")?;
                self.expect_symbol(':')?;
                let step = self.take_f64("stepper step")?;
                self.expect_symbol(',')?;
                self.expect_keyword("min")?;
                self.expect_symbol(':')?;
                let min = self.take_f64("stepper minimum")?;
                self.expect_symbol(',')?;
                self.expect_keyword("max")?;
                self.expect_symbol(':')?;
                let max = self.take_f64("stepper maximum")?;
                let action = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    Some(self.take_ident("stepper change action")?)
                } else {
                    self.expect_symbol(')')?;
                    None
                };
                if action.is_some() {
                    self.expect_symbol(')')?;
                }
                Ok(Widget::Stepper {
                    binding,
                    step,
                    min,
                    max,
                    action,
                })
            }
            // REQ-482: `TimelineView` is the guide-facing name for the same
            // builtin; both keywords lower through `Widget::Timeline`.
            "Timeline" | "TimelineView" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("timeline playhead binding")?;
                let mut duration: Option<f64> = None;
                let mut height: Option<u32> = None;
                let mut ruler_height: Option<u32> = None;
                let mut header_indent: Option<u32> = None;
                let mut bpm: Option<f64> = None;
                let mut time_signature: Option<(u32, u32)> = None;
                let mut beats_domain: Option<(u32, u32)> = None;
                let mut zoom: Option<f64> = None;
                let mut offset: Option<String> = None;
                let mut markers: Option<String> = None;
                let mut loop_start: Option<String> = None;
                let mut loop_end: Option<String> = None;
                let mut selection_start: Option<String> = None;
                let mut selection_end: Option<String> = None;
                let mut action: Option<String> = None;
                let mut keyframe_action: Option<String> = None;
                let mut interaction_actions = crate::view::TimelineActions::new();
                let mut seen: HashSet<&'static str> = HashSet::new();
                while self.at_symbol(',') {
                    self.advance();
                    let (line, column) = self.location();
                    let option = self.take_ident("timeline option")?;
                    self.expect_symbol(':')?;
                    use crate::view::TimelineInteraction::*;
                    let interaction = match option.as_str() {
                        "on_scrub" => Some(Scrub),
                        "on_navigate" => Some(Navigate),
                        "on_marker_add" => Some(MarkerAdd),
                        "on_marker_move" => Some(MarkerMove),
                        "on_marker_delete" => Some(MarkerDelete),
                        "on_loop_change" => Some(LoopChange),
                        "on_selection_change" => Some(SelectionChange),
                        _ => None,
                    };
                    if let Some(interaction) = interaction {
                        let action = self.take_ident("timeline action")?;
                        if interaction_actions.insert(interaction, action).is_some() {
                            return Err(self.error_at(line, column, format!("timeline option `{option}` is repeated")));
                        }
                        continue;
                    }
                    let slot: &'static str = match option.as_str() {
                        "duration" => "duration",
                        "height" => "height",
                        "ruler_height" => "ruler_height",
                        "header_indent" => "header_indent",
                        "bpm" => "bpm",
                        "time_signature" => "time_signature",
                        "beats_domain" => "beats_domain",
                        "zoom" => "zoom",
                        "offset" => "offset",
                        "markers" => "markers",
                        "loop_start" => "loop_start",
                        "loop_end" => "loop_end",
                        "selection_start" => "selection_start",
                        "selection_end" => "selection_end",
                        "action" => "action",
                        "on_keyframe_move" => "on_keyframe_move",
                        other => {
                            return Err(self.error_at(
                                line,
                                column,
                                format!(
                                    "unknown timeline option `{other}`; expected a geometry, binding, or action option"
                                ),
                            ));
                        }
                    };
                    if !seen.insert(slot) {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("timeline option `{option}` is repeated"),
                        ));
                    }
                    match slot {
                        "duration" => duration = Some(self.take_f64("timeline duration")?),
                        "height" => height = Some(self.take_u32("timeline height")?),
                        "ruler_height" => {
                            ruler_height = Some(self.take_u32("timeline ruler height")?)
                        }
                        "header_indent" => {
                            header_indent = Some(self.take_u32("timeline header indent")?)
                        }
                        "bpm" => bpm = Some(self.take_f64("timeline bpm")?),
                        "time_signature" | "beats_domain" => {
                            let (num, denom) = if self.at_symbol('[') || self.at_symbol('(') {
                                let close = if self.at_symbol('[') { ']' } else { ')' };
                                self.advance();
                                let num = self.take_u32("time signature numerator")?;
                                self.expect_symbol(',')?;
                                let denom = self.take_u32("time signature denominator")?;
                                self.expect_symbol(close)?;
                                (num, denom)
                            } else {
                                let s = self.take_string("time signature (e.g. \"4/4\")")?;
                                let mut parts = s.split('/');
                                let num: u32 = parts
                                    .next()
                                    .and_then(|p| p.trim().parse().ok())
                                    .unwrap_or(4);
                                let denom: u32 = parts
                                    .next()
                                    .and_then(|p| p.trim().parse().ok())
                                    .unwrap_or(4);
                                (num, denom)
                            };
                            if slot == "time_signature" {
                                time_signature = Some((num, denom));
                            } else {
                                beats_domain = Some((num, denom));
                            }
                        }
                        "zoom" => zoom = Some(self.take_f64("timeline zoom")?),
                        "offset" => {
                            offset = Some(self.take_control_binding("timeline offset binding")?)
                        }
                        "markers" => {
                            markers = Some(self.take_control_binding("timeline markers binding")?)
                        }
                        "loop_start" => {
                            loop_start =
                                Some(self.take_control_binding("timeline loop start binding")?)
                        }
                        "loop_end" => {
                            loop_end = Some(self.take_control_binding("timeline loop end binding")?)
                        }
                        "selection_start" => {
                            selection_start =
                                Some(self.take_control_binding("timeline selection start binding")?)
                        }
                        "selection_end" => {
                            selection_end =
                                Some(self.take_control_binding("timeline selection end binding")?)
                        }
                        "on_keyframe_move" => {
                            keyframe_action = Some(self.take_ident("keyframe move action")?)
                        }
                        _ => action = Some(self.take_ident("timeline action")?),
                    }
                }
                self.expect_symbol(')')?;
                let Some(duration) = duration else {
                    return Err(self.error_here("timeline requires `duration:`"));
                };
                if beats_domain.is_some() && (bpm.is_some() || time_signature.is_some()) {
                    return Err(self.error_here(
                        "timeline `beats_domain` is mutually exclusive with `bpm`/`time_signature`",
                    ));
                }
                Ok(Widget::Timeline {
                    binding,
                    duration,
                    height,
                    ruler_height,
                    header_indent,
                    bpm,
                    time_signature,
                    beats_domain,
                    zoom,
                    offset,
                    markers,
                    loop_start,
                    loop_end,
                    selection_start,
                    selection_end,
                    action,
                    keyframe_action,
                    interaction_actions,
                })
            }
            "ColorPicker" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("color picker binding")?;
                let action = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    Some(self.take_ident("color change action")?)
                } else {
                    None
                };
                self.expect_symbol(')')?;
                Ok(Widget::ColorPicker { binding, action })
            }
            "Slider" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("Float binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("min")?;
                self.expect_symbol(':')?;
                let min = self.take_f64("slider minimum")?;
                self.expect_symbol(',')?;
                self.expect_keyword("max")?;
                self.expect_symbol(':')?;
                let max = self.take_f64("slider maximum")?;
                let mut action = None;
                let mut disabled = None;
                while self.at_symbol(',') {
                    self.advance();
                    let option = self.take_ident("Slider option")?;
                    self.expect_symbol(':')?;
                    match option.as_str() {
                        "action" if action.is_none() => {
                            let name = self.take_ident("slider change action")?;
                            if name.starts_with(super::IMPLICIT_BINDING_ACTION_PREFIX) {
                                return Err(self.error_here("action IDs with the `__ame_binding_update_` prefix are reserved"));
                            }
                            action = Some(name);
                        }
                        "disabled" if disabled.is_none() => {
                            disabled = Some(self.parse_expression()?);
                        }
                        "action" | "disabled" => {
                            return Err(
                                self.error_here(format!("Slider option `{option}` is repeated"))
                            );
                        }
                        _ => {
                            return Err(
                                self.error_here(format!("unknown Slider option `{option}`"))
                            );
                        }
                    }
                }
                let action = match action {
                    Some(action) => action,
                    None if self.host_bindings.contains(&binding) => {
                        format!("{}{binding}", super::IMPLICIT_BINDING_ACTION_PREFIX)
                    }
                    None => {
                        return Err(self.error_here(format!(
                            "slider change action is required unless `{binding}` is a top-level `bind`; use `action: changed` for a row field or local state"
                        )));
                    }
                };
                self.expect_symbol(')')?;
                if min >= max
                    || (max - min) > f32::MAX as f64
                    || min < -(f32::MAX as f64)
                    || max > f32::MAX as f64
                {
                    return Err(self.error_here(
                        "Slider requires finite bounds representable as f32, with min < max",
                    ));
                }
                Ok(Widget::Slider {
                    binding,
                    min,
                    max,
                    action,
                    disabled,
                })
            }
            "ValueSlider" => {
                self.expect_symbol('(')?;
                let binding = self.take_control_binding("Float binding")?;
                self.expect_symbol(',')?;
                self.expect_keyword("min")?;
                self.expect_symbol(':')?;
                let min = self.take_f64("ValueSlider minimum")?;
                self.expect_symbol(',')?;
                self.expect_keyword("max")?;
                self.expect_symbol(':')?;
                let max = self.take_f64("ValueSlider maximum")?;
                self.expect_symbol(',')?;
                self.expect_keyword("unit")?;
                self.expect_symbol(':')?;
                let unit = self.take_string("ValueSlider unit")?;
                self.expect_symbol(',')?;
                self.expect_keyword("precision")?;
                self.expect_symbol(':')?;
                let precision = self.take_u32("ValueSlider decimal precision")?;
                let action = self.take_control_action(&binding, "ValueSlider change action")?;
                self.expect_symbol(')')?;
                if min >= max
                    || (max - min) > f32::MAX as f64
                    || min < -(f32::MAX as f64)
                    || max > f32::MAX as f64
                {
                    return Err(self.error_here(
                        "ValueSlider requires finite bounds representable as f32, with min < max",
                    ));
                }
                if precision > 3 {
                    return Err(self.error_here("ValueSlider precision must be between 0 and 3"));
                }
                if unit.chars().count() > 16 {
                    return Err(self.error_here("ValueSlider unit must be at most 16 characters"));
                }
                Ok(Widget::ValueSlider {
                    binding,
                    min,
                    max,
                    unit,
                    precision: precision as u8,
                    action,
                })
            }
            _ => return Ok(None),
        };
        Ok(Some(widget?))
    }
}
