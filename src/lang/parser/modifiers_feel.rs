//! Parser for declarative feel modifiers (#3172, #3179, #3180, #3177, #3184,
//! #3182). Each modifier lowers to one transparent `Widget::Feel` wrapper.

use super::*;
use crate::feel_modifiers::{DrivenProperty, FeelModifier, SnapAlignment, StaggerEase};

impl Parser {
    pub(super) fn parse_feel_modifier(
        &mut self,
        widget: Widget,
        modifier: &str,
    ) -> Result<std::ops::ControlFlow<Widget, Widget>, Diagnostic> {
        let spec = match modifier {
            "snap_to_children" => {
                self.expect_symbol('(')?;
                let mut threshold = FeelModifier::DEFAULT_SNAP_THRESHOLD;
                let mut alignment = SnapAlignment::Start;
                let mut enabled = true;
                while !self.at_symbol(')') {
                    match &self.current().kind {
                        TokenKind::Ident(name) if name == "true" || name == "false" => {
                            enabled = self.take_bool("snap_to_children enabled")?;
                        }
                        TokenKind::Ident(name)
                            if matches!(name.as_str(), "threshold" | "alignment") =>
                        {
                            let key = self.take_ident("snap_to_children option")?;
                            self.expect_symbol(':')?;
                            match key.as_str() {
                                "threshold" => {
                                    threshold = self.take_f64("snap threshold")? as f32;
                                    if !threshold.is_finite() || threshold < 0.0 {
                                        return Err(self.error_here(
                                            "snap_to_children threshold must be finite and >= 0",
                                        ));
                                    }
                                }
                                "alignment" => {
                                    let value = self.take_alignment_ident_or_string()?;
                                    alignment = match value.as_str() {
                                        "start" => SnapAlignment::Start,
                                        "center" => SnapAlignment::Center,
                                        "end" => SnapAlignment::End,
                                        other => {
                                            return Err(self.error_here(format!(
                                                "unknown snap alignment `{other}` (expected start, center, end)"
                                            )));
                                        }
                                    };
                                }
                                _ => unreachable!(),
                            }
                        }
                        _ => {
                            threshold = self.take_f64("snap threshold")? as f32;
                            if !threshold.is_finite() || threshold < 0.0 {
                                return Err(self.error_here(
                                    "snap_to_children threshold must be finite and >= 0",
                                ));
                            }
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.expect_symbol(')')?;
                if !enabled {
                    return Ok(std::ops::ControlFlow::Continue(widget));
                }
                FeelModifier::snap_to_children(threshold, alignment)
            }
            "snap_to_others" => {
                self.expect_symbol('(')?;
                let mut threshold = FeelModifier::DEFAULT_MAGNETIC_THRESHOLD;
                let mut enabled = true;
                while !self.at_symbol(')') {
                    match &self.current().kind {
                        TokenKind::Ident(name) if name == "true" || name == "false" => {
                            enabled = self.take_bool("snap_to_others enabled")?;
                        }
                        TokenKind::Ident(name) if name == "threshold" => {
                            let _ = self.take_ident("snap_to_others option")?;
                            self.expect_symbol(':')?;
                            threshold = self.take_f64("snap threshold")? as f32;
                            if !threshold.is_finite() || threshold < 0.0 {
                                return Err(self.error_here(
                                    "snap_to_others threshold must be finite and >= 0",
                                ));
                            }
                        }
                        _ => {
                            threshold = self.take_f64("snap threshold")? as f32;
                            if !threshold.is_finite() || threshold < 0.0 {
                                return Err(self.error_here(
                                    "snap_to_others threshold must be finite and >= 0",
                                ));
                            }
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.expect_symbol(')')?;
                if !enabled {
                    return Ok(std::ops::ControlFlow::Continue(widget));
                }
                FeelModifier::snap_to_others(threshold)
            }
            "marquee" => {
                self.expect_symbol('(')?;
                let enabled = if self.at_symbol(')') {
                    true
                } else {
                    self.take_bool("marquee enabled")?
                };
                self.expect_symbol(')')?;
                if !enabled {
                    return Ok(std::ops::ControlFlow::Continue(widget));
                }
                FeelModifier::Marquee { enabled: true }
            }
            "nudge" => {
                self.expect_symbol('(')?;
                let defaults = crate::nudge::NudgeSpec::default();
                let mut step = defaults.step;
                let mut fine_step = defaults.fine_step;
                let mut shift_multiplier = defaults.shift_multiplier;
                while !self.at_symbol(')') {
                    let key = self.take_ident("nudge option")?;
                    self.expect_symbol(':')?;
                    let value = self.take_f64("nudge value")?;
                    match key.as_str() {
                        "step" => step = value,
                        "fine_step" => fine_step = value,
                        "shift_multiplier" => shift_multiplier = value,
                        other => {
                            return Err(self.error_here(format!(
                                "unknown nudge option `{other}` (expected step, fine_step, shift_multiplier)"
                            )));
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.expect_symbol(')')?;
                let spec = crate::nudge::NudgeSpec::new(step, fine_step, shift_multiplier);
                FeelModifier::Nudge {
                    step: spec.step,
                    fine_step: spec.fine_step,
                    shift_multiplier: spec.shift_multiplier,
                }
            }
            "scroll_driven" => {
                self.expect_symbol('(')?;
                let mut start = 0.0_f32;
                let mut end = 0.0_f32;
                let mut property = DrivenProperty::Opacity;
                let mut from = 0.0_f32;
                let mut to = 1.0_f32;
                while !self.at_symbol(')') {
                    let key = self.take_ident("scroll_driven option")?;
                    self.expect_symbol(':')?;
                    match key.as_str() {
                        "start" => start = self.take_f64("scroll start")? as f32,
                        "end" => end = self.take_f64("scroll end")? as f32,
                        "from" => from = self.take_f64("driven from")? as f32,
                        "to" => to = self.take_f64("driven to")? as f32,
                        "property" => {
                            let value = self.take_property_ident_or_string()?;
                            property = match value.as_str() {
                                "opacity" => DrivenProperty::Opacity,
                                "translate_x" | "x" => DrivenProperty::TranslateX,
                                "translate_y" | "y" => DrivenProperty::TranslateY,
                                "scale" => DrivenProperty::Scale,
                                other => {
                                    return Err(self.error_here(format!(
                                        "unknown scroll_driven property `{other}` (expected opacity, translate_x, translate_y, scale)"
                                    )));
                                }
                            };
                        }
                        other => {
                            return Err(self.error_here(format!(
                                "unknown scroll_driven option `{other}` (expected start, end, property, from, to)"
                            )));
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.expect_symbol(')')?;
                FeelModifier::scroll_driven(start, end, property, from, to)
            }
            "scroll_fling" => {
                self.expect_symbol('(')?;
                let mut decay_seconds = FeelModifier::DEFAULT_FLING_DECAY_SECONDS;
                let mut max_velocity = FeelModifier::DEFAULT_FLING_MAX_VELOCITY;
                while !self.at_symbol(')') {
                    let key = self.take_ident("scroll_fling option")?;
                    self.expect_symbol(':')?;
                    let value = self.take_f64("scroll_fling value")? as f32;
                    match key.as_str() {
                        "decay_seconds" => {
                            if !value.is_finite() || !(0.05..=2.0).contains(&value) {
                                return Err(self.error_here(
                                    "scroll_fling decay_seconds must be in [0.05, 2.0]",
                                ));
                            }
                            decay_seconds = value;
                        }
                        "max_velocity" => {
                            if !value.is_finite() || !(100.0..=20_000.0).contains(&value) {
                                return Err(self.error_here(
                                    "scroll_fling max_velocity must be in [100, 20000]",
                                ));
                            }
                            max_velocity = value;
                        }
                        other => {
                            return Err(self.error_here(format!(
                                "unknown scroll_fling option `{other}` (expected decay_seconds, max_velocity)"
                            )));
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.expect_symbol(')')?;
                FeelModifier::scroll_fling(decay_seconds, max_velocity)
            }
            "caret_motion_duration" => {
                self.expect_symbol('(')?;
                let duration_ms = if matches!(&self.current().kind, TokenKind::Ident(name) if name == "duration")
                {
                    let _ = self.take_ident("caret_motion_duration option")?;
                    self.expect_symbol(':')?;
                    self.take_u64("caret motion duration")?
                } else {
                    self.take_u64("caret motion duration")?
                };
                self.expect_symbol(')')?;
                if duration_ms > 10_000 {
                    return Err(self.error_here("caret_motion_duration must be <= 10000 ms"));
                }
                FeelModifier::CaretMotionDuration { duration_ms }
            }
            "stagger" => {
                self.expect_symbol('(')?;
                let mut interval_ms = FeelModifier::DEFAULT_STAGGER_INTERVAL_MS;
                let mut duration_ms = FeelModifier::DEFAULT_STAGGER_DURATION_MS;
                let mut easing = StaggerEase::EaseOut;
                let mut rise_px = FeelModifier::DEFAULT_STAGGER_RISE_PX;
                while !self.at_symbol(')') {
                    let key = self.take_ident("stagger option")?;
                    self.expect_symbol(':')?;
                    match key.as_str() {
                        "interval_ms" | "interval" => {
                            interval_ms = self.take_u64("stagger interval")?;
                            if interval_ms > 10_000 {
                                return Err(self.error_here(
                                    "stagger interval_ms must be <= 10000 ms",
                                ));
                            }
                        }
                        "duration_ms" | "duration" => {
                            duration_ms = self.take_u64("stagger duration")?;
                            if duration_ms > 10_000 {
                                return Err(self.error_here(
                                    "stagger duration_ms must be <= 10000 ms",
                                ));
                            }
                        }
                        "rise" | "rise_px" => {
                            rise_px = self.take_f64("stagger rise")? as f32;
                            if !rise_px.is_finite() || !(0.0..=200.0).contains(&rise_px) {
                                return Err(self.error_here(
                                    "stagger rise must be finite and in [0, 200]",
                                ));
                            }
                        }
                        "easing" => {
                            let value = self.take_ease_ident_or_string()?;
                            easing = match value.as_str() {
                                "linear" => StaggerEase::Linear,
                                "ease_in" | "in" => StaggerEase::EaseIn,
                                "ease_out" | "out" => StaggerEase::EaseOut,
                                "ease_in_out" | "in_out" => StaggerEase::EaseInOut,
                                other => {
                                    return Err(self.error_here(format!(
                                        "unknown stagger easing `{other}` (expected linear, ease_in, ease_out, ease_in_out)"
                                    )));
                                }
                            };
                        }
                        other => {
                            return Err(self.error_here(format!(
                                "unknown stagger option `{other}` (expected interval_ms, duration_ms, easing, rise)"
                            )));
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.expect_symbol(')')?;
                FeelModifier::stagger(interval_ms, duration_ms, easing, rise_px)
            }
            "text_stagger" => {
                self.expect_symbol('(')?;
                let mut interval_ms = FeelModifier::DEFAULT_STAGGER_INTERVAL_MS;
                let mut duration_ms = FeelModifier::DEFAULT_STAGGER_DURATION_MS;
                let mut slide_px = FeelModifier::DEFAULT_TEXT_STAGGER_SLIDE_PX;
                while !self.at_symbol(')') {
                    let key = self.take_ident("text_stagger option")?;
                    self.expect_symbol(':')?;
                    match key.as_str() {
                        "interval_ms" | "interval" => {
                            interval_ms = self.take_u64("text_stagger interval")?;
                            if interval_ms > 10_000 {
                                return Err(self.error_here(
                                    "text_stagger interval_ms must be <= 10000 ms",
                                ));
                            }
                        }
                        "duration_ms" | "duration" => {
                            duration_ms = self.take_u64("text_stagger duration")?;
                            if duration_ms > 10_000 {
                                return Err(self.error_here(
                                    "text_stagger duration_ms must be <= 10000 ms",
                                ));
                            }
                        }
                        "slide" | "slide_px" => {
                            slide_px = self.take_f64("text_stagger slide")? as f32;
                            if !slide_px.is_finite() || !(0.0..=200.0).contains(&slide_px) {
                                return Err(self.error_here(
                                    "text_stagger slide must be finite and in [0, 200]",
                                ));
                            }
                        }
                        other => {
                            return Err(self.error_here(format!(
                                "unknown text_stagger option `{other}` (expected interval_ms, duration_ms, slide)"
                            )));
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.expect_symbol(')')?;
                FeelModifier::text_stagger(interval_ms, duration_ms, slide_px)
            }
            _ => return Ok(std::ops::ControlFlow::Continue(widget)),
        };
        Ok(std::ops::ControlFlow::Break(Widget::Feel {
            spec,
            child: Box::new(widget),
        }))
    }

    fn take_alignment_ident_or_string(&mut self) -> Result<String, Diagnostic> {
        match &self.current().kind {
            TokenKind::String(value) => {
                let value = value.clone();
                self.advance();
                Ok(value)
            }
            TokenKind::Ident(_) => self.take_ident("snap alignment"),
            _ => Err(self.error_here("expected snap alignment")),
        }
    }

    fn take_ease_ident_or_string(&mut self) -> Result<String, Diagnostic> {
        match &self.current().kind {
            TokenKind::String(value) => {
                let value = value.clone();
                self.advance();
                Ok(value)
            }
            TokenKind::Ident(_) => self.take_ident("stagger easing"),
            _ => Err(self.error_here("expected stagger easing")),
        }
    }

    fn take_property_ident_or_string(&mut self) -> Result<String, Diagnostic> {
        match &self.current().kind {
            TokenKind::String(value) => {
                let value = value.clone();
                self.advance();
                Ok(value)
            }
            TokenKind::Ident(_) => self.take_ident("driven property"),
            _ => Err(self.error_here("expected driven property")),
        }
    }
}
