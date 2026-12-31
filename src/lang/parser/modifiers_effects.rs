use super::*;

impl Parser {
    pub(super) fn parse_effect_modifier(
        &mut self,
        mut widget: Widget,
        modifier: &str,
    ) -> Result<std::ops::ControlFlow<Widget, Widget>, Diagnostic> {
        if modifier == "backdrop_blur" {
            // Frosted surface: radius 1..=128, default 12; accepts a bare
            // value, an option bag, or nothing.
            self.expect_symbol('(')?;
            let radius = if self.at_symbol(')') {
                self.advance();
                12
            } else if matches!(&self.current().kind, TokenKind::Ident(name) if name == "radius") {
                let _ = self.take_ident("backdrop blur option")?;
                self.expect_symbol(':')?;
                let value = self.take_u32("backdrop blur radius")?;
                if value == 0 || value > 128 {
                    return Err(self.error_here("backdrop blur radius must be in 1..=128 pixels"));
                }
                self.expect_symbol(')')?;
                value
            } else {
                let value = self.take_u32("backdrop blur radius")?;
                if value == 0 || value > 128 {
                    return Err(self.error_here("backdrop blur radius must be in 1..=128 pixels"));
                }
                self.expect_symbol(')')?;
                value
            };
            widget = Widget::BackdropBlur {
                radius,
                child: Box::new(widget),
            };
            return Ok(std::ops::ControlFlow::Break(widget));
        }
        if modifier == "frosted" {
            // `.frosted(blur: 28, alpha: 0.8, radius: 14, border: 1,
            // highlight: 0.45)` mounts the unified FrostedSpec. Unknown
            // keys and non-finite values are rejected at parse time.
            self.expect_symbol('(')?;
            let mut spec = crate::frosted_panel::FrostedSpec::default();
            while !self.at_symbol(')') {
                let key = self.take_ident("frosted option")?;
                self.expect_symbol(':')?;
                let value = self.take_f64("frosted value")? as f32;
                if !value.is_finite() {
                    return Err(self.error_here("frosted values must be finite"));
                }
                match key.as_str() {
                    "blur" => spec.blur = value,
                    "alpha" => spec.alpha = value,
                    "radius" => spec.radius = value,
                    "border" => spec.border = value,
                    "highlight" => spec.highlight = value,
                    other => {
                        return Err(self.error_here(format!("unknown frosted option `{other}`")));
                    }
                }
                if self.at_symbol(',') {
                    self.advance();
                } else {
                    break;
                }
            }
            self.expect_symbol(')')?;
            widget = Widget::Frosted {
                spec,
                child: Box::new(widget),
            };
            return Ok(std::ops::ControlFlow::Break(widget));
        }
        if modifier == "glow" {
            self.expect_symbol('(')?;
            self.expect_symbol(')')?;
            widget = Widget::Glow {
                child: Box::new(widget),
            };
            return Ok(std::ops::ControlFlow::Break(widget));
        }
        if modifier == "float" {
            self.expect_symbol('(')?;
            self.expect_symbol(')')?;
            widget = Widget::Float {
                amplitude: 1.0,
                child: Box::new(widget),
            };
            return Ok(std::ops::ControlFlow::Break(widget));
        }
        if modifier == "tilt" {
            self.expect_symbol('(')?;
            self.expect_symbol(')')?;
            widget = Widget::Tilt {
                amplitude_rad: 0.075,
                child: Box::new(widget),
            };
            return Ok(std::ops::ControlFlow::Break(widget));
        }
        if modifier == "orbit" {
            self.expect_symbol('(')?;
            self.expect_symbol(')')?;
            widget = Widget::Orbit {
                revolutions_per_second: 0.35,
                child: Box::new(widget),
            };
            return Ok(std::ops::ControlFlow::Break(widget));
        }
        if modifier == "radiate" {
            self.expect_symbol('(')?;
            self.expect_symbol(')')?;
            widget = Widget::Radiate {
                duration_ms: 750,
                child: Box::new(widget),
            };
            return Ok(std::ops::ControlFlow::Break(widget));
        }
        if modifier == "typewriter" {
            self.expect_symbol('(')?;
            self.expect_symbol(')')?;
            widget = Widget::Typewriter {
                chars_per_second: 45.0,
                child: Box::new(widget),
            };
            return Ok(std::ops::ControlFlow::Break(widget));
        }
        if matches!(
            modifier,
            "motion_blur" | "page_curl" | "chain" | "collide" | "flock"
        ) {
            self.expect_symbol('(')?;
            self.expect_symbol(')')?;
            widget = match modifier {
                "motion_blur" => Widget::MotionBlur {
                    spread: 6.0,
                    child: Box::new(widget),
                },
                "page_curl" => Widget::PageCurl {
                    peel_deg: 34.0,
                    child: Box::new(widget),
                },
                "chain" => Widget::Chain {
                    frequency_hz: 1.6,
                    child: Box::new(widget),
                },
                "collide" => Widget::Collision {
                    frequency_hz: 1.1,
                    child: Box::new(widget),
                },
                "flock" => Widget::Flocking {
                    child: Box::new(widget),
                },
                other => unreachable!("{other}"),
            };
            return Ok(std::ops::ControlFlow::Break(widget));
        }
        if matches!(
            modifier,
            "height_reveal" | "minimize" | "progress_morph" | "chart_line"
        ) {
            let default_ms = match modifier {
                "height_reveal" => 420,
                "minimize" => 680,
                "progress_morph" => 1_400,
                "chart_line" => 1_100,
                other => unreachable!("{other}"),
            };
            let duration_ms = self.optional_duration_ms(modifier, default_ms)?;
            widget = match modifier {
                "height_reveal" => Widget::HeightReveal {
                    duration_ms,
                    child: Box::new(widget),
                },
                "minimize" => Widget::Minimize {
                    duration_ms,
                    child: Box::new(widget),
                },
                "progress_morph" => Widget::ProgressMorph {
                    duration_ms,
                    child: Box::new(widget),
                },
                "chart_line" => Widget::ChartLine {
                    duration_ms,
                    child: Box::new(widget),
                },
                other => unreachable!("{other}"),
            };
            return Ok(std::ops::ControlFlow::Break(widget));
        }
        if modifier == "rolling_number" {
            // `.rolling_number()` or `.rolling_number(value: 1999)` — the
            // count-up target is fixed per view; there is no binding to a
            // live counter yet.
            let value = if self.at_symbol('(') {
                self.advance();
                if self.at_symbol(')') {
                    self.advance();
                    0_i64
                } else {
                    self.expect_keyword("value")?;
                    self.expect_symbol(':')?;
                    let value = self.take_u32("rolling number target value")? as i64;
                    self.expect_symbol(')')?;
                    value
                }
            } else {
                0
            };
            widget = Widget::RollingNumber {
                value,
                duration_ms: 650,
                child: Box::new(widget),
            };
            return Ok(std::ops::ControlFlow::Break(widget));
        }
        if modifier == "reveal" {
            // Left-to-right reveal: `.reveal()` draws the subtree in 900 ms;
            // `.reveal(duration_ms: 600)` sets the sweep explicitly.
            let duration_ms = if self.at_symbol('(') {
                self.advance();
                if self.at_symbol(')') {
                    self.advance();
                    900
                } else {
                    self.expect_keyword("duration_ms")?;
                    self.expect_symbol(':')?;
                    let value = self.take_u32("reveal duration in milliseconds")?;
                    self.expect_symbol(')')?;
                    value
                }
            } else {
                900
            };
            if duration_ms == 0 || duration_ms > 10_000 {
                return Err(self.error_here("reveal duration must be in (0, 10000] milliseconds"));
            }
            widget = Widget::Reveal {
                duration_ms,
                child: Box::new(widget),
            };
            return Ok(std::ops::ControlFlow::Break(widget));
        }
        if modifier == "border_tracer" {
            // A bright band that chases the rounded border. `.border_tracer()`
            // uses speed 0.6; `.border_tracer(speed: 1.4)` sets it in cycles/sec.
            let speed = if self.at_symbol('(') {
                self.advance();
                if self.at_symbol(')') {
                    self.advance();
                    0.6_f64
                } else {
                    self.expect_keyword("speed")?;
                    self.expect_symbol(':')?;
                    let value = match self.parse_expression()? {
                        Expr::Literal(crate::lang::Value::Int(value)) => value as f64,
                        Expr::Literal(crate::lang::Value::Float(value)) => value,
                        _ => {
                            return Err(
                                self.error_here("border tracer speed must be a numeric literal")
                            );
                        }
                    };
                    self.expect_symbol(')')?;
                    value
                }
            } else {
                0.6_f64
            };
            if !speed.is_finite() || !(0.0..=16.0).contains(&speed) {
                return Err(self.error_here("border tracer speed must be in [0, 16]"));
            }
            widget = Widget::BorderTracer {
                speed,
                child: Box::new(widget),
            };
            return Ok(std::ops::ControlFlow::Break(widget));
        }
        if modifier == "pendulum" {
            // Swings the subtree around its top edge with damped sinusoidal
            // motion, settling at rest. `.pendulum()` applies defaults;
            // `.pendulum(frequency_hz: 1.4, amplitude_rad: 0.3, damping_seconds: 2.0)`
            // tunes the motion.
            let mut frequency_hz = 1.1_f64;
            let mut amplitude_rad = 0.28_f64;
            let mut damping_seconds = 2.4_f64;
            if self.at_symbol('(') {
                self.advance();
                while !self.at_symbol(')') {
                    let field = self.take_ident("pendulum option")?;
                    self.expect_symbol(':')?;
                    let value = match self.parse_expression()? {
                        Expr::Literal(crate::lang::Value::Int(value)) => value as f64,
                        Expr::Literal(crate::lang::Value::Float(value)) => value,
                        _ => {
                            return Err(
                                self.error_here("pendulum options must be numeric literals")
                            );
                        }
                    };
                    match field.as_str() {
                        "frequency_hz" => frequency_hz = value,
                        "amplitude_rad" => amplitude_rad = value,
                        "damping_seconds" => damping_seconds = value,
                        other => {
                            return Err(
                                self.error_here(format!("unknown pendulum option `{other}`"))
                            );
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    } else {
                        break;
                    }
                }
                self.expect_symbol(')')?;
            }
            widget = Widget::Pendulum {
                frequency_hz,
                amplitude_rad,
                damping_seconds,
                child: Box::new(widget),
            };
            return Ok(std::ops::ControlFlow::Break(widget));
        }
        if modifier == "liquid" {
            // Animated gooey surface behind the subtree. Renders three
            // blurred blobs of the same hue that fuse visually as they
            // drift. `.liquid()` takes no arguments.
            self.expect_symbol('(')?;
            self.expect_symbol(')')?;
            widget = Widget::Liquid {
                child: Box::new(widget),
            };
            return Ok(std::ops::ControlFlow::Break(widget));
        }
        if modifier == "shimmer" {
            // Skeleton loading placeholder band. `.shimmer()` sweeps a
            // highlight down-right; `.shimmer(duration_ms: 1800)` sets
            // the sweep cycle in milliseconds.
            let duration_ms = if self.at_symbol('(') {
                self.advance();
                if self.at_symbol(')') {
                    self.advance();
                    1_800
                } else {
                    self.expect_keyword("duration_ms")?;
                    self.expect_symbol(':')?;
                    let value = self.take_u32("shimmer duration in milliseconds")?;
                    self.expect_symbol(')')?;
                    if value == 0 || value > 10_000 {
                        return Err(
                            self.error_here("shimmer duration must be in (0, 10000] milliseconds")
                        );
                    }
                    value
                }
            } else {
                1_800
            };
            widget = Widget::Shimmer {
                duration_ms,
                child: Box::new(widget),
            };
            return Ok(std::ops::ControlFlow::Break(widget));
        }
        if modifier == "shadow" {
            // Soft two-layer elevation shadow for Surface/Card (or any
            // subtree). `.shadow()` uses defaults; `.shadow(blur: 24, y: 6,
            // alpha: 0.25)` sets the ambient blur radius, downward y-offset,
            // and opacity tint; `.shadow(8)` is an elevation shorthand.
            self.expect_symbol('(')?;
            let (blur, y, alpha) = if self.at_symbol(')') {
                (24.0_f32, 6.0_f32, 0.25_f32)
            } else if matches!(&self.current().kind, TokenKind::Ident(_)) {
                let mut blur = 24.0_f32;
                let mut y = 6.0_f32;
                let mut alpha = 0.25_f32;
                while !self.at_symbol(')') {
                    let key = self.take_ident("shadow option")?;
                    self.expect_symbol(':')?;
                    let value = self.take_f64("shadow value")? as f32;
                    if !value.is_finite() {
                        return Err(self.error_here("shadow values must be finite"));
                    }
                    match key.as_str() {
                        "blur" => blur = value,
                        "y" => y = value,
                        "alpha" => alpha = value,
                        other => {
                            return Err(self.error_here(format!(
                                "unknown shadow option `{other}`; expected blur, y, or alpha"
                            )));
                        }
                    }
                    if self.at_symbol(',') {
                        self.advance();
                    } else {
                        break;
                    }
                }
                (blur, y, alpha)
            } else {
                let elevation = self.take_f64("shadow elevation")? as f32;
                if !elevation.is_finite() || !(0.0..=32.0).contains(&elevation) {
                    return Err(self.error_here("shadow elevation must be between 0 and 32"));
                }
                (
                    elevation * 3.0,
                    elevation * 0.75,
                    (0.08 + elevation * 0.015).min(0.4),
                )
            };
            self.expect_symbol(')')?;
            if !(0.0..=128.0).contains(&blur) {
                return Err(self.error_here("shadow blur must be between 0 and 128"));
            }
            if !(-64.0..=64.0).contains(&y) {
                return Err(self.error_here("shadow y must be between -64 and 64"));
            }
            if !(0.0..=1.0).contains(&alpha) {
                return Err(self.error_here("shadow alpha must be between 0.0 and 1.0"));
            }
            let spec = crate::view::SoftShadowSpec::new(
                [0.0, y],
                (blur * 0.5).max(0.0),
                (alpha * 0.8 * 255.0).round().clamp(0.0, 255.0) as u8,
                blur,
                (alpha * 0.5 * 255.0).round().clamp(0.0, 255.0) as u8,
            );
            widget = Widget::Shadow {
                spec,
                child: Box::new(widget),
            };
            return Ok(std::ops::ControlFlow::Break(widget));
        }
        if modifier == "press_scale" {
            self.expect_symbol('(')?;
            let min_scale = if self.at_symbol(')') {
                crate::tactile::DEFAULT_PRESS_SCALE as f64
            } else {
                let value = match self.parse_expression()? {
                    Expr::Literal(crate::lang::Value::Int(value)) => value as f64,
                    Expr::Literal(crate::lang::Value::Float(value)) => value,
                    Expr::Negate(inner) => match *inner {
                        Expr::Literal(crate::lang::Value::Int(value)) => -(value as f64),
                        Expr::Literal(crate::lang::Value::Float(value)) => -value,
                        _ => {
                            return Err(
                                self.error_here("press_scale minimum must be a numeric literal")
                            );
                        }
                    },
                    _ => {
                        return Err(
                            self.error_here("press_scale minimum must be a numeric literal")
                        );
                    }
                };
                self.expect_symbol(')')?;
                value
            };
            if !min_scale.is_finite() || !(0.1..=2.0).contains(&min_scale) {
                return Err(self.error_here("press_scale must be finite and in [0.1, 2.0]"));
            }
            widget = Widget::PressScale {
                min_scale,
                child: Box::new(widget),
            };
            return Ok(std::ops::ControlFlow::Break(widget));
        }
        if modifier == "ripple" {
            self.expect_symbol('(')?;
            let duration_ms = if self.at_symbol(')') {
                crate::tactile::DEFAULT_RIPPLE_DURATION_MS
            } else {
                self.expect_keyword("duration_ms")?;
                self.expect_symbol(':')?;
                self.take_u32("ripple duration in milliseconds")?
            };
            self.expect_symbol(')')?;
            if duration_ms == 0 || duration_ms > 10_000 {
                return Err(self.error_here("ripple duration must be in (0, 10000] milliseconds"));
            }
            widget = Widget::Ripple {
                duration_ms,
                child: Box::new(widget),
            };
            return Ok(std::ops::ControlFlow::Break(widget));
        }
        if matches!(modifier, "drag_inertia" | "spring_back") {
            let mut stiffness = crate::tactile::DEFAULT_DRAG_STIFFNESS as f64;
            let mut damping = crate::tactile::DEFAULT_DRAG_DAMPING as f64;
            let mut max_offset = crate::tactile::DEFAULT_DRAG_MAX_OFFSET as f64;
            self.expect_symbol('(')?;
            while !self.at_symbol(')') {
                let field = self.take_ident("drag_inertia option")?;
                self.expect_symbol(':')?;
                let value = match self.parse_expression()? {
                    Expr::Literal(crate::lang::Value::Int(value)) => value as f64,
                    Expr::Literal(crate::lang::Value::Float(value)) => value,
                    _ => {
                        return Err(
                            self.error_here("drag_inertia options must be numeric literals")
                        );
                    }
                };
                match field.as_str() {
                    "stiffness" => stiffness = value,
                    "damping" => damping = value,
                    "max_offset" => max_offset = value,
                    other => {
                        return Err(
                            self.error_here(format!("unknown drag_inertia option `{other}`"))
                        );
                    }
                }
                if self.at_symbol(',') {
                    self.advance();
                } else {
                    break;
                }
            }
            self.expect_symbol(')')?;
            if !stiffness.is_finite() || !(1.0..=10_000.0).contains(&stiffness) {
                return Err(self.error_here("drag_inertia stiffness must be in [1, 10000]"));
            }
            if !damping.is_finite() || !(0.0..=1_000.0).contains(&damping) {
                return Err(self.error_here("drag_inertia damping must be in [0, 1000]"));
            }
            if !max_offset.is_finite() || !(1.0..=4096.0).contains(&max_offset) {
                return Err(self.error_here("drag_inertia max_offset must be in [1, 4096]"));
            }
            widget = Widget::DragInertia {
                stiffness,
                damping,
                max_offset,
                child: Box::new(widget),
            };
            return Ok(std::ops::ControlFlow::Break(widget));
        }
        if modifier == "dock" {
            // Dock-style magnification: the subtree grows as the pointer
            // approaches its center, like the macOS Dock. Signature:
            //   .dock(max_scale: Float, radius: Float)
            // `max_scale` is the zoomed size at the pointer position;
            // `radius` is the proximity falloff radius around the node.
            self.expect_symbol('(')?;
            self.expect_keyword("max_scale")?;
            self.expect_symbol(':')?;
            let max_scale = self.parse_expression()?;
            self.expect_symbol(',')?;
            self.expect_keyword("radius")?;
            self.expect_symbol(':')?;
            let radius = self.parse_expression()?;
            self.expect_symbol(')')?;
            widget = Widget::Magnify {
                max_scale,
                radius,
                child: Box::new(widget),
            };
            return Ok(std::ops::ControlFlow::Break(widget));
        }
        Ok(std::ops::ControlFlow::Continue(widget))
    }
}
