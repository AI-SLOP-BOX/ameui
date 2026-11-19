//! Widget modifier parsing for the Ame language.

fn supports_text_decoration(widget: &Widget) -> bool {
    matches!(
        widget,
        Widget::Text(_)
            | Widget::TextExpression(_)
            | Widget::TextSecondary(_)
            | Widget::TextExpressionSecondary(_)
            | Widget::TextAccent(_)
            | Widget::TextExpressionAccent(_)
            | Widget::Title(_)
            | Widget::Caption(_)
    )
}

fn text_role_for_decoration(widget: &Widget) -> Option<crate::view::TextRole> {
    match widget {
        Widget::Title(_) => Some(crate::view::TextRole::Title),
        Widget::Caption(_)
        | Widget::TextSecondary(_)
        | Widget::TextExpressionSecondary(_)
        | Widget::TextSecondarySized(..)
        | Widget::TextExpressionSecondarySized(..) => Some(crate::view::TextRole::Caption),
        Widget::TextAccent(_)
        | Widget::TextExpressionAccent(_)
        | Widget::TextAccentSized(..)
        | Widget::TextExpressionAccentSized(..) => Some(crate::view::TextRole::Accent),
        _ => None,
    }
}

use super::*;

impl Parser {
    pub(super) fn parse_widget(&mut self) -> Result<Widget, Diagnostic> {
        const MAX_PARSE_DEPTH: usize = 128;
        if self.recursion_depth >= MAX_PARSE_DEPTH {
            return Err(self.error_here("parser nesting exceeds the 128-level limit"));
        }
        self.recursion_depth += 1;
        let result = self.parse_widget_inner();
        self.recursion_depth -= 1;
        result
    }

    pub(super) fn parse_widget_inner(&mut self) -> Result<Widget, Diagnostic> {
        let mut widget = self.parse_widget_primary()?;
        while self.at_symbol('.') {
            let (line, column) = self.location();
            self.advance();
            let modifier = self.take_ident("modifier name")?;
            if modifier == "context_menu" {
                self.expect_symbol('(')?;
                self.expect_symbol(')')?;
                self.expect_symbol('{')?;
                let mut items: Vec<(String, String)> = Vec::new();
                while !self.at_symbol('}') {
                    let (item_line, item_column) = self.location();
                    self.expect_keyword("Item")?;
                    self.expect_symbol('(')?;
                    let label = self.take_string("context menu item label")?;
                    self.expect_symbol(',')?;
                    self.expect_keyword("action")?;
                    self.expect_symbol(':')?;
                    let action = self.take_ident("context menu action")?;
                    self.expect_symbol(')')?;
                    if label.trim().is_empty() || label.chars().count() > 256 {
                        return Err(self.error_at(
                            item_line,
                            item_column,
                            "context menu labels must contain 1–256 characters",
                        ));
                    }
                    if items.iter().any(|(_, existing)| existing == &action) {
                        return Err(self.error_at(
                            item_line,
                            item_column,
                            format!("duplicate context menu action `{action}`"),
                        ));
                    }
                    items.push((label, action));
                    if items.len() > 64 {
                        return Err(self.error_at(
                            item_line,
                            item_column,
                            "context menus support at most 64 items",
                        ));
                    }
                }
                self.expect_symbol('}')?;
                if items.is_empty() {
                    return Err(self.error_here("context_menu requires at least one Item"));
                }
                widget = Widget::ContextMenu {
                    items,
                    child: Box::new(widget),
                };
                continue;
            }
            if modifier == "dialog" {
                self.expect_symbol('(')?;
                let open = self.parse_expression()?;
                self.expect_symbol(',')?;
                self.expect_keyword("action")?;
                self.expect_symbol(':')?;
                let action = self.take_ident("dialog dismissal action")?;
                self.expect_symbol(')')?;
                let content = self.parse_widget_block()?;
                widget = Widget::Dialog {
                    open,
                    action,
                    base: Box::new(widget),
                    content: Box::new(content),
                };
                continue;
            }
            if modifier == "tooltip" {
                self.expect_symbol('(')?;
                let text = self.take_string("tooltip text")?;
                let mut shortcut = None;
                let mut delay_ms = None;
                while self.at_symbol(',') {
                    self.advance();
                    let key = self.take_ident("tooltip option")?;
                    self.expect_symbol(':')?;
                    match key.as_str() {
                        "shortcut" => {
                            shortcut = Some(self.take_string("tooltip shortcut")?);
                        }
                        "delay" | "delay_ms" => {
                            delay_ms = Some(self.take_u32("tooltip delay in milliseconds")?);
                        }
                        other => {
                            return Err(self.error_here(format!(
                                "unknown tooltip option `{other}`; expected `shortcut` or `delay`"
                            )));
                        }
                    }
                }
                self.expect_symbol(')')?;
                if text.trim().is_empty() || text.chars().count() > 512 {
                    return Err(self.error_at(
                        line,
                        column,
                        "tooltip text must contain 1–512 characters",
                    ));
                }
                match &mut widget {
                    Widget::Button { tooltip, .. } if tooltip.is_none() => {
                        *tooltip = Some(text);
                    }
                    Widget::Button { .. } => {
                        return Err(self.error_at(line, column, "button tooltip is repeated"));
                    }
                    other => {
                        *other = Widget::Tooltip {
                            text,
                            shortcut,
                            delay_ms,
                            child: Box::new(other.clone()),
                        };
                    }
                }
                continue;
            }
            if modifier == "animate" {
                self.expect_symbol('(')?;
                self.expect_keyword("duration_ms")?;
                self.expect_symbol(':')?;
                let duration_ms = self.take_u32("animation duration in milliseconds")?;
                if !(1..=10_000).contains(&duration_ms) {
                    return Err(self.error_here("animation duration must be 1–10,000 ms"));
                }
                self.expect_symbol(',')?;
                self.expect_keyword("easing")?;
                self.expect_symbol(':')?;
                let (easing_line, easing_column) = self.location();
                let easing = match self.take_ident("animation easing")?.as_str() {
                    "linear" => Easing::Linear,
                    "ease_in" => Easing::EaseIn,
                    "ease_out" => Easing::EaseOut,
                    "ease_in_out" => Easing::EaseInOut,
                    "ease_in_out_cubic" => Easing::EaseInOutCubic,
                    "ease_out_cubic" => Easing::EaseOutCubic,
                    "ease_out_back" => Easing::EaseOutBack,
                    "spring" => {
                        // Damping is attached as `spring(damping)` and parsed below.
                        Easing::Spring {
                            damping_ratio_milli: 450,
                        }
                    }
                    "spring_physics" => {
                        // Parameters are attached as `spring_physics(stiffness, damping, mass_milli)`.
                        Easing::SpringPhysics {
                            stiffness: 180,
                            damping: 22,
                            mass_milli: 1000,
                        }
                    }
                    _ => {
                        return Err(self.error_at(
                            easing_line,
                            easing_column,
                            "easing must be linear, ease_in, ease_out, ease_in_out, ease_in_out_cubic, ease_out_cubic, ease_out_back, spring(damping), or spring_physics(stiffness, damping, mass_milli)",
                        ));
                    }
                };
                let easing = if self.at_symbol('(') {
                    self.expect_symbol('(')?;
                    match &easing {
                        // spring_physics(stiffness, damping, mass_milli)
                        Easing::SpringPhysics { .. } => {
                            let stiffness = self.take_u32("spring stiffness (1–100000)")?;
                            self.expect_symbol(',')?;
                            let damping = self.take_u32("spring damping (0–100000)")?;
                            self.expect_symbol(',')?;
                            let mass_milli =
                                self.take_u32("spring mass in milli-units (1–100000)")?;
                            self.expect_symbol(')')?;
                            if !(1..=100_000).contains(&stiffness)
                                || !(0..=100_000).contains(&damping)
                                || !(1..=100_000).contains(&mass_milli)
                            {
                                return Err(self.error_here(
                                    "spring_physics parameters must be in range: stiffness 1–100000, damping 0–100000, mass_milli 1–100000",
                                ));
                            }
                            Easing::SpringPhysics {
                                stiffness,
                                damping,
                                mass_milli,
                            }
                        }
                        // spring(damping) — legacy time-normalized curve.
                        _ => {
                            let damping = self.take_u32("spring damping ratio (100–1000)")?;
                            self.expect_symbol(')')?;
                            if !(100..=1000).contains(&damping) {
                                return Err(
                                    self.error_here("spring damping must be between 100 and 1000")
                                );
                            }
                            Easing::Spring {
                                damping_ratio_milli: damping,
                            }
                        }
                    }
                } else {
                    easing
                };
                // Optional custom easing curve: keyframes: [(at_ms, value), ...]
                let delay_ms = if self.at_symbol(',')
                    && matches!(&self.tokens.get(self.cursor + 1), Some(token)
                        if matches!(&token.kind, crate::lang::parser::TokenKind::Ident(name) if name == "delay_ms"))
                    && matches!(&self.tokens.get(self.cursor + 2), Some(token)
                        if matches!(&token.kind, crate::lang::parser::TokenKind::Symbol(':')))
                {
                    self.advance(); // ','
                    self.advance(); // 'delay_ms'
                    self.expect_symbol(':')?;
                    let delay = self.take_u32("animation delay in milliseconds")?;
                    if delay > 10_000 {
                        return Err(self.error_here("animation delay must be at most 10,000 ms"));
                    }
                    Some(delay)
                } else {
                    None
                };
                let keyframes = if self.at_symbol(',') {
                    self.advance();
                    self.expect_keyword("keyframes")?;
                    self.expect_symbol(':')?;
                    self.expect_symbol('[')?;
                    let mut keys = Vec::new();
                    if !self.at_symbol(']') {
                        loop {
                            self.expect_symbol('(')?;
                            let at_ms = self.take_u32("keyframe time in milliseconds")?;
                            if at_ms > duration_ms {
                                return Err(self.error_here(format!(
                                    "keyframe time {at_ms} exceeds the animation duration {duration_ms}"
                                )));
                            }
                            self.expect_symbol(',')?;
                            let value = self.parse_expression()?;
                            let value = match value {
                                Expr::Literal(crate::lang::Value::Int(value)) => value as f32,
                                Expr::Literal(crate::lang::Value::Float(value)) => value as f32,
                                Expr::Negate(inner) => match *inner {
                                    Expr::Literal(crate::lang::Value::Int(value)) => {
                                        -(value as f32)
                                    }
                                    Expr::Literal(crate::lang::Value::Float(value)) => {
                                        -(value as f32)
                                    }
                                    _ => {
                                        return Err(self.error_here(
                                            "keyframe value must be a numeric literal",
                                        ));
                                    }
                                },
                                _ => {
                                    return Err(
                                        self.error_here("keyframe value must be a numeric literal")
                                    );
                                }
                            };
                            let key_easing = if self.at_symbol(',') {
                                self.advance();
                                match self.take_ident("keyframe easing")?.as_str() {
                                    "linear" => Some(Easing::Linear),
                                    "ease_out" => Some(Easing::EaseOut),
                                    "ease_out_cubic" => Some(Easing::EaseOutCubic),
                                    "ease_out_back" => Some(Easing::EaseOutBack),
                                    other => {
                                        return Err(self.error_here(format!(
                                            "unknown keyframe easing `{other}`"
                                        )));
                                    }
                                }
                            } else {
                                None
                            };
                            self.expect_symbol(')')?;
                            keys.push(crate::view::Keyframe {
                                at_ms,
                                value,
                                easing: key_easing,
                            });
                            if self.at_symbol(',') {
                                self.advance();
                                // trailing comma allowed before `]`
                                if self.at_symbol(']') {
                                    break;
                                }
                            } else {
                                break;
                            }
                        }
                    }
                    self.expect_symbol(']')?;
                    keys
                } else {
                    Vec::new()
                };
                self.expect_symbol(')')?;
                match &mut widget {
                    Widget::SplitPane { animation, .. } if animation.is_none() => {
                        *animation = Some(
                            AnimationSpec::with_keyframes(duration_ms, easing, keyframes.clone())
                                .with_delay_ms(delay_ms.unwrap_or(0)),
                        );
                    }
                    Widget::SplitPane { .. } => {
                        return Err(self.error_at(line, column, "`.animate(...)` is repeated"));
                    }
                    Widget::Opacity { animation, .. } if animation.is_none() => {
                        *animation = Some(
                            AnimationSpec::with_keyframes(duration_ms, easing, keyframes.clone())
                                .with_delay_ms(delay_ms.unwrap_or(0)),
                        );
                    }
                    Widget::Opacity { .. } => {
                        return Err(self.error_at(line, column, "`.animate(...)` is repeated"));
                    }
                    Widget::Scale { animation, .. } if animation.is_none() => {
                        *animation = Some(
                            AnimationSpec::with_keyframes(duration_ms, easing, keyframes.clone())
                                .with_delay_ms(delay_ms.unwrap_or(0)),
                        );
                    }
                    Widget::Scale { .. } => {
                        return Err(self.error_at(line, column, "`.animate(...)` is repeated"));
                    }
                    Widget::Frame { animation, .. } if animation.is_none() => {
                        *animation = Some(
                            AnimationSpec::with_keyframes(duration_ms, easing, keyframes.clone())
                                .with_delay_ms(delay_ms.unwrap_or(0)),
                        );
                    }
                    Widget::Frame { .. } => {
                        return Err(self.error_at(line, column, "`.animate(...)` is repeated"));
                    }
                    _ => {
                        return Err(self.error_at(
                            line,
                            column,
                            "`.animate(...)` currently applies to SplitPane, opacity, scale, or frame",
                        ));
                    }
                }
                continue;
            }
            if modifier == "scale" {
                self.expect_symbol('(')?;
                let factor = self.parse_expression()?;
                self.expect_symbol(')')?;
                widget = Widget::Scale {
                    factor,
                    animation: None,
                    child: Box::new(widget),
                };
                continue;
            }
            if modifier == "haze" {
                self.expect_symbol('(')?;
                self.expect_symbol(')')?;
                widget = Widget::Haze {
                    amplitude_rad: 0.055,
                    frequency_hz: 0.35,
                    child: Box::new(widget),
                };
                continue;
            }
            if modifier == "backdrop_blur" {
                // Frosted panel surface for the wrapped subtree. The radius
                // bounds 1..=128 logical pixels; `.backdrop_blur()` defaults
                // to 12 (a typical macOS-style frosted panel). Accepts a
                // bare pixel value (`.backdrop_blur(8)`), an option bag
                // (`.backdrop_blur(radius: 24)`), or nothing.
                self.expect_symbol('(')?;
                let radius = if self.at_symbol(')') {
                    self.advance();
                    12
                } else if matches!(&self.current().kind, TokenKind::Ident(name) if name == "radius")
                {
                    let _ = self.take_ident("backdrop blur option")?;
                    self.expect_symbol(':')?;
                    let value = self.take_u32("backdrop blur radius")?;
                    if value == 0 || value > 128 {
                        return Err(
                            self.error_here("backdrop blur radius must be in 1..=128 pixels")
                        );
                    }
                    self.expect_symbol(')')?;
                    value
                } else {
                    let value = self.take_u32("backdrop blur radius")?;
                    if value == 0 || value > 128 {
                        return Err(
                            self.error_here("backdrop blur radius must be in 1..=128 pixels")
                        );
                    }
                    self.expect_symbol(')')?;
                    value
                };
                widget = Widget::BackdropBlur {
                    radius,
                    child: Box::new(widget),
                };
                continue;
            }
            if modifier == "glow" {
                self.expect_symbol('(')?;
                self.expect_symbol(')')?;
                widget = Widget::Glow {
                    child: Box::new(widget),
                };
                continue;
            }
            if modifier == "float" {
                self.expect_symbol('(')?;
                self.expect_symbol(')')?;
                widget = Widget::Float {
                    amplitude: 1.0,
                    child: Box::new(widget),
                };
                continue;
            }
            if modifier == "tilt" {
                self.expect_symbol('(')?;
                self.expect_symbol(')')?;
                widget = Widget::Tilt {
                    amplitude_rad: 0.075,
                    child: Box::new(widget),
                };
                continue;
            }
            if modifier == "orbit" {
                self.expect_symbol('(')?;
                self.expect_symbol(')')?;
                widget = Widget::Orbit {
                    revolutions_per_second: 0.35,
                    child: Box::new(widget),
                };
                continue;
            }
            if modifier == "radiate" {
                self.expect_symbol('(')?;
                self.expect_symbol(')')?;
                widget = Widget::Radiate {
                    duration_ms: 750,
                    child: Box::new(widget),
                };
                continue;
            }
            if modifier == "typewriter" {
                self.expect_symbol('(')?;
                self.expect_symbol(')')?;
                widget = Widget::Typewriter {
                    chars_per_second: 45.0,
                    child: Box::new(widget),
                };
                continue;
            }
            if matches!(
                modifier.as_str(),
                "motion_blur" | "page_curl" | "chain" | "collide" | "flock"
            ) {
                self.expect_symbol('(')?;
                self.expect_symbol(')')?;
                widget = match modifier.as_str() {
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
                continue;
            }
            if matches!(
                modifier.as_str(),
                "height_reveal" | "minimize" | "progress_morph" | "chart_line"
            ) {
                let default_ms = match modifier.as_str() {
                    "height_reveal" => 420,
                    "minimize" => 680,
                    "progress_morph" => 1_400,
                    "chart_line" => 1_100,
                    other => unreachable!("{other}"),
                };
                let duration_ms = self.optional_duration_ms(modifier.as_str(), default_ms)?;
                widget = match modifier.as_str() {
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
                continue;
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
                        self.take_u32("rolling number target value")? as i64
                    }
                } else {
                    0
                };
                widget = Widget::RollingNumber {
                    value,
                    duration_ms: 650,
                    child: Box::new(widget),
                };
                continue;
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
                    return Err(
                        self.error_here("reveal duration must be in (0, 10000] milliseconds")
                    );
                }
                widget = Widget::Reveal {
                    duration_ms,
                    child: Box::new(widget),
                };
                continue;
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
                                return Err(self
                                    .error_here("border tracer speed must be a numeric literal"));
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
                continue;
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
                continue;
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
                continue;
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
                            return Err(self.error_here(
                                "shimmer duration must be in (0, 10000] milliseconds",
                            ));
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
                continue;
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
                continue;
            }
            self.expect_symbol('(')?;
            match modifier.as_str() {
                "italic" | "underline" => {
                    self.expect_symbol(')')?;
                    let style = if modifier == "italic" {
                        crate::view::TextSpanStyle::Emphasis
                    } else {
                        crate::view::TextSpanStyle::Underline
                    };
                    if let Widget::TextDecoration { style: current, .. } = &mut widget {
                        // Keep italics and underlining independently composable so modifier order
                        // does not discard one of the requested text treatments.
                        *current = Some(match (*current, style) {
                            (None, style) => style,
                            (
                                Some(crate::view::TextSpanStyle::Emphasis),
                                crate::view::TextSpanStyle::Underline,
                            )
                            | (
                                Some(crate::view::TextSpanStyle::Underline),
                                crate::view::TextSpanStyle::Emphasis,
                            ) => crate::view::TextSpanStyle::EmphasisUnderline,
                            _ => {
                                return Err(self.error_at(
                                    line,
                                    column,
                                    "italic or underline is already specified",
                                ));
                            }
                        });
                    } else if supports_text_decoration(&widget) {
                        widget = Widget::TextDecoration {
                            style: Some(style),
                            letter_spacing: None,
                            font_family: None,
                            role: text_role_for_decoration(&widget),
                            child: Box::new(widget),
                        };
                    } else {
                        return Err(self.error_at(
                            line,
                            column,
                            format!("`.{modifier}()` can only modify plain Text"),
                        ));
                    }
                }
                "letter_spacing" => {
                    let spacing = self.take_i32("letter spacing")?;
                    self.expect_symbol(')')?;
                    if !(-10..=100).contains(&spacing) {
                        return Err(self.error_at(
                            line,
                            column,
                            "letter spacing must be between -10 and 100 logical pixels",
                        ));
                    }
                    if let Widget::TextDecoration { letter_spacing, .. } = &mut widget {
                        if letter_spacing.is_some() {
                            return Err(self.error_at(
                                line,
                                column,
                                "letter spacing is already specified",
                            ));
                        }
                        *letter_spacing = Some(spacing as i16);
                    } else if supports_text_decoration(&widget) {
                        widget = Widget::TextDecoration {
                            style: None,
                            letter_spacing: Some(spacing as i16),
                            font_family: None,
                            role: text_role_for_decoration(&widget),
                            child: Box::new(widget),
                        };
                    } else {
                        return Err(self.error_at(
                            line,
                            column,
                            "`.letter_spacing()` can only modify plain Text",
                        ));
                    }
                }
                "font_family" => {
                    let family = self.take_string("font family")?;
                    self.expect_symbol(')')?;
                    if family.trim().is_empty()
                        || family.len() > 128
                        || family.chars().any(char::is_control)
                    {
                        return Err(self.error_at(
                            line,
                            column,
                            "font family must be a non-empty name of at most 128 bytes",
                        ));
                    }
                    if let Widget::TextDecoration { font_family, .. } = &mut widget {
                        if font_family.is_some() {
                            return Err(self.error_at(
                                line,
                                column,
                                "font family is already specified",
                            ));
                        }
                        *font_family = Some(family);
                    } else if supports_text_decoration(&widget) {
                        widget = Widget::TextDecoration {
                            style: None,
                            letter_spacing: None,
                            font_family: Some(family),
                            role: text_role_for_decoration(&widget),
                            child: Box::new(widget),
                        };
                    } else {
                        return Err(self.error_at(
                            line,
                            column,
                            "`.font_family()` can only modify plain Text",
                        ));
                    }
                }
                "card" => {
                    self.expect_symbol(')')?;
                    widget = Widget::Card(vec![widget]);
                }
                "padding" => {
                    let (horizontal, vertical) = self.parse_padding_values()?;
                    self.expect_symbol(')')?;
                    widget = Widget::PaddingXY {
                        horizontal,
                        vertical,
                        child: Box::new(widget),
                    };
                }
                "max_width" => {
                    let width = self.take_u32("maximum width")?;
                    self.expect_symbol(')')?;
                    widget = Widget::MaxWidth {
                        width,
                        child: Box::new(widget),
                    };
                }
                "frame" => {
                    let mut width = None;
                    let mut height = None;
                    while !self.at_symbol(')') {
                        let (field_line, field_column) = self.location();
                        let field = self.take_ident("frame dimension (width or height)")?;
                        self.expect_symbol(':')?;
                        let dimension = self.take_u32("frame dimension")?;
                        let slot = match field.as_str() {
                            "width" => &mut width,
                            "height" => &mut height,
                            _ => {
                                return Err(self.error_at(
                                    field_line,
                                    field_column,
                                    "frame only accepts `width` and `height`",
                                ));
                            }
                        };
                        if slot.replace(dimension).is_some() {
                            return Err(self.error_at(
                                field_line,
                                field_column,
                                format!("duplicate frame dimension `{field}`"),
                            ));
                        }
                        if !self.at_symbol(')') {
                            self.expect_symbol(',')?;
                        }
                    }
                    if width.is_none() && height.is_none() {
                        return Err(self.error_at(line, column, "frame requires width or height"));
                    }
                    self.expect_symbol(')')?;
                    widget = Widget::Frame {
                        width,
                        height,
                        animation: None,
                        child: Box::new(widget),
                    };
                }
                "relative_width" => {
                    let mut width = None;
                    let mut min_width = None;
                    let mut max_width = None;
                    while !self.at_symbol(')') {
                        let (field_line, field_column) = self.location();
                        let field = self.take_ident("relative width dimension or width bound")?;
                        self.expect_symbol(':')?;
                        match field.as_str() {
                            "width" => {
                                if width.replace(self.parse_expression()?).is_some() {
                                    return Err(self.error_at(
                                        field_line,
                                        field_column,
                                        "duplicate relative width dimension `width`",
                                    ));
                                }
                            }
                            "min_width" | "max_width" => {
                                let value = self.take_u32("relative width bound")?;
                                let slot = if field == "min_width" {
                                    &mut min_width
                                } else {
                                    &mut max_width
                                };
                                if slot.replace(value).is_some() {
                                    return Err(self.error_at(
                                        field_line,
                                        field_column,
                                        format!("duplicate relative width `{field}`"),
                                    ));
                                }
                            }
                            _ => {
                                return Err(self.error_at(
                                    field_line,
                                    field_column,
                                    "relative_width currently accepts `width`, `min_width`, and `max_width`",
                                ));
                            }
                        }
                        if !self.at_symbol(')') {
                            self.expect_symbol(',')?;
                        }
                    }
                    let Some(width) = width else {
                        return Err(self.error_at(line, column, "relative_width requires `width`"));
                    };
                    if min_width.is_some_and(|value| value == 0 || value > 32_768)
                        || max_width.is_some_and(|value| value == 0 || value > 32_768)
                        || matches!((min_width, max_width), (Some(min), Some(max)) if min > max)
                    {
                        return Err(self.error_at(
                            line,
                            column,
                            "relative_width bounds must be 1..=32768 and min_width must not exceed max_width",
                        ));
                    }
                    self.expect_symbol(')')?;
                    widget = Widget::RelativeWidth {
                        width,
                        min_width,
                        max_width,
                        child: Box::new(widget),
                    };
                }
                "relative_frame" => {
                    let mut height = None;
                    let mut min_height = None;
                    let mut max_height = None;
                    while !self.at_symbol(')') {
                        let (field_line, field_column) = self.location();
                        let field = self.take_ident("relative frame dimension or height bound")?;
                        self.expect_symbol(':')?;
                        match field.as_str() {
                            "height" => {
                                if height.replace(self.parse_expression()?).is_some() {
                                    return Err(self.error_at(
                                        field_line,
                                        field_column,
                                        "duplicate relative frame dimension `height`",
                                    ));
                                }
                            }
                            "min_height" | "max_height" => {
                                let value = self.take_u32("relative frame height bound")?;
                                let slot = if field == "min_height" {
                                    &mut min_height
                                } else {
                                    &mut max_height
                                };
                                if slot.replace(value).is_some() {
                                    return Err(self.error_at(
                                        field_line,
                                        field_column,
                                        format!("duplicate relative frame `{field}`"),
                                    ));
                                }
                            }
                            _ => {
                                return Err(self.error_at(
                                    field_line,
                                    field_column,
                                    "relative_frame currently accepts `height`, `min_height`, and `max_height`",
                                ));
                            }
                        }
                        if !self.at_symbol(')') {
                            self.expect_symbol(',')?;
                        }
                    }
                    let Some(height) = height else {
                        return Err(self.error_at(
                            line,
                            column,
                            "relative_frame requires `height`",
                        ));
                    };
                    if min_height.is_some_and(|value| value == 0 || value > 32_768)
                        || max_height.is_some_and(|value| value == 0 || value > 32_768)
                        || matches!((min_height, max_height), (Some(min), Some(max)) if min > max)
                    {
                        return Err(self.error_at(
                            line,
                            column,
                            "relative_frame height bounds must be 1..=32768 and min_height must not exceed max_height",
                        ));
                    }
                    self.expect_symbol(')')?;
                    widget = Widget::RelativeFrame {
                        height,
                        min_height,
                        max_height,
                        child: Box::new(widget),
                    };
                }
                "opacity" => {
                    let binding = self.take_ident("opacity Float binding")?;
                    self.expect_symbol(')')?;
                    widget = Widget::Opacity {
                        binding,
                        animation: None,
                        child: Box::new(widget),
                    };
                }
                "cursor" => {
                    let name = self.take_string("cursor name")?;
                    self.expect_symbol(')')?;
                    if name.is_empty()
                        || name.chars().count() > 64
                        || !name
                            .chars()
                            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
                    {
                        return Err(self.error_here(format!(
                            "cursor name `{name}` must be 1-64 chars of [a-zA-Z0-9_-]"
                        )));
                    }
                    widget = Widget::Cursor {
                        name,
                        child: Box::new(widget),
                    };
                }
                "min_width" => {
                    let width = self.take_u32("minimum width")?;
                    self.expect_symbol(')')?;
                    widget = Widget::MinWidth {
                        width,
                        child: Box::new(widget),
                    };
                }
                "grow" => {
                    let weight = self.take_u32("grow weight")?;
                    self.expect_symbol(')')?;
                    widget = Widget::Grow {
                        weight,
                        child: Box::new(widget),
                    };
                }
                "align" => {
                    let alignment = match self.take_ident("alignment")?.as_str() {
                        "start" => CrossAlignment::Start,
                        "center" => CrossAlignment::Center,
                        "end" => CrossAlignment::End,
                        "stretch" => CrossAlignment::Stretch,
                        "baseline" => CrossAlignment::Baseline,
                        other => {
                            return Err(self.error_at(
                                line,
                                column,
                                format!("unknown alignment `{other}`"),
                            ));
                        }
                    };
                    self.expect_symbol(')')?;
                    widget = Widget::Align {
                        alignment,
                        child: Box::new(widget),
                    };
                }
                "font_size" => {
                    let size = self.take_u32("font size")?;
                    self.expect_symbol(')')?;
                    widget = match widget {
                        Widget::Text(template) => Widget::TextSized { template, size },
                        Widget::TextSized { template, .. } => Widget::TextSized { template, size },
                        Widget::TextExpression(expression) => {
                            Widget::TextExpressionSized { expression, size }
                        }
                        Widget::TextExpressionSized { expression, .. } => {
                            Widget::TextExpressionSized { expression, size }
                        }
                        Widget::TextSecondary(text) | Widget::TextSecondarySized(text, _) => {
                            Widget::TextSecondarySized(text, size)
                        }
                        Widget::TextExpressionSecondary(expression)
                        | Widget::TextExpressionSecondarySized(expression, _) => {
                            Widget::TextExpressionSecondarySized(expression, size)
                        }
                        Widget::TextAccent(text) | Widget::TextAccentSized(text, _) => {
                            Widget::TextAccentSized(text, size)
                        }
                        Widget::TextExpressionAccent(expression)
                        | Widget::TextExpressionAccentSized(expression, _) => {
                            Widget::TextExpressionAccentSized(expression, size)
                        }
                        _ => {
                            return Err(self.error_at(
                                line,
                                column,
                                "`.font_size(...)` can only modify Text",
                            ));
                        }
                    };
                }
                "weight" => {
                    let weight = match self.take_ident("font weight")?.as_str() {
                        "regular" => TextWeight::Regular,
                        "medium" => TextWeight::Medium,
                        "semibold" => TextWeight::Semibold,
                        "bold" => TextWeight::Bold,
                        other => return Err(self.error_at(line, column, format!("unknown text weight `{other}`; expected regular, medium, semibold, or bold"))),
                    };
                    self.expect_symbol(')')?;
                    if !matches!(
                        widget,
                        Widget::Text(_)
                            | Widget::TextSized { .. }
                            | Widget::TextSecondary(_)
                            | Widget::TextSecondarySized(..)
                            | Widget::TextAccent(_)
                            | Widget::TextAccentSized(..)
                            | Widget::TextExpression(_)
                            | Widget::TextExpressionSized { .. }
                            | Widget::TextExpressionSecondary(_)
                            | Widget::TextExpressionSecondarySized(..)
                            | Widget::TextExpressionAccent(_)
                            | Widget::TextExpressionAccentSized(..)
                            | Widget::TextContrast { .. }
                    ) {
                        return Err(self.error_at(
                            line,
                            column,
                            "`.weight(...)` can only modify Text",
                        ));
                    }
                    // Keep weight as an explicit AST wrapper so the lowering
                    // path preserves the original text role and interpolation.
                    widget = Widget::TextWeight {
                        weight,
                        child: Box::new(widget),
                    };
                }
                "line_height" => {
                    let height = self.take_u32("line height in logical pixels")?;
                    self.expect_symbol(')')?;
                    if height == 0 || height > 512 {
                        return Err(self.error_here(format!(
                            "line_height must be between 1 and 512, got `{height}`"
                        )));
                    }
                    // Wrap: lowering applies the override to text views
                    // transparently.
                    widget = Widget::LineHeight {
                        height,
                        child: Box::new(widget),
                    };
                }
                "contrast" => {
                    let contrast =
                        match self.take_ident("text contrast")?.as_str() {
                            "high" => TextContrast::High,
                            "medium" => TextContrast::Medium,
                            "low" => TextContrast::Low,
                            other => return Err(self.error_at(
                                line,
                                column,
                                format!(
                                    "unknown text contrast `{other}`; expected high, medium, or low"
                                ),
                            )),
                        };
                    self.expect_symbol(')')?;
                    if !matches!(
                        widget,
                        Widget::Text(_)
                            | Widget::TextSized { .. }
                            | Widget::TextSecondary(_)
                            | Widget::TextSecondarySized(..)
                            | Widget::TextAccent(_)
                            | Widget::TextAccentSized(..)
                            | Widget::TextExpression(_)
                            | Widget::TextExpressionSized { .. }
                            | Widget::TextExpressionSecondary(_)
                            | Widget::TextExpressionSecondarySized(..)
                            | Widget::TextExpressionAccent(_)
                            | Widget::TextExpressionAccentSized(..)
                            | Widget::TextWeight { .. }
                    ) {
                        return Err(self.error_at(
                            line,
                            column,
                            "`.contrast(...)` can only modify Text",
                        ));
                    }
                    widget = Widget::TextContrast {
                        contrast,
                        child: Box::new(widget),
                    };
                }
                "secondary" => {
                    self.expect_symbol(')')?;
                    widget = match widget {
                        Widget::TextDecoration {
                            style,
                            letter_spacing,
                            font_family,
                            child,
                            ..
                        } => Widget::TextDecoration {
                            style,
                            letter_spacing,
                            font_family,
                            // The semantic role must survive whether it appears
                            // before or after the inline text decorations.
                            role: Some(crate::view::TextRole::Caption),
                            child,
                        },
                        Widget::Text(text) | Widget::TextSecondary(text) => {
                            Widget::TextSecondary(text)
                        }
                        Widget::TextSized { template, size }
                        | Widget::TextSecondarySized(template, size) => {
                            Widget::TextSecondarySized(template, size)
                        }
                        Widget::TextExpression(expression)
                        | Widget::TextExpressionSecondary(expression) => {
                            Widget::TextExpressionSecondary(expression)
                        }
                        Widget::TextExpressionSized { expression, size }
                        | Widget::TextExpressionSecondarySized(expression, size) => {
                            Widget::TextExpressionSecondarySized(expression, size)
                        }
                        _ => {
                            return Err(self.error_at(
                                line,
                                column,
                                "`.secondary()` can only modify Text",
                            ));
                        }
                    };
                }
                "accent" => {
                    self.expect_symbol(')')?;
                    widget = match widget {
                        Widget::TextDecoration {
                            style,
                            letter_spacing,
                            font_family,
                            child,
                            ..
                        } => Widget::TextDecoration {
                            style,
                            letter_spacing,
                            font_family,
                            // Preserve the accent role across modifier order.
                            role: Some(crate::view::TextRole::Accent),
                            child,
                        },
                        Widget::Text(text) | Widget::TextAccent(text) => Widget::TextAccent(text),
                        Widget::TextSized { template, size }
                        | Widget::TextAccentSized(template, size) => {
                            Widget::TextAccentSized(template, size)
                        }
                        Widget::TextExpression(expression)
                        | Widget::TextExpressionAccent(expression) => {
                            Widget::TextExpressionAccent(expression)
                        }
                        Widget::TextExpressionSized { expression, size }
                        | Widget::TextExpressionAccentSized(expression, size) => {
                            Widget::TextExpressionAccentSized(expression, size)
                        }
                        _ => {
                            return Err(self.error_at(
                                line,
                                column,
                                "`.accent()` can only modify Text",
                            ));
                        }
                    };
                }

                "focus_scope" => {
                    let mut trap = false;
                    while !self.at_symbol(')') {
                        let key = self.take_ident("focus_scope option")?;
                        self.expect_symbol(':')?;
                        match key.as_str() {
                            "trap" => {
                                trap = self.take_bool("focus trap boolean")?;
                            }
                            other => {
                                return Err(self.error_here(format!(
                                    "unknown focus_scope option `{other}`; expected `trap`"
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
                    widget = Widget::FocusScope {
                        trap,
                        child: Box::new(widget),
                    };
                }
                "shared_element" => {
                    let key = self.take_string("shared element key")?;
                    self.expect_symbol(')')?;
                    widget = Widget::SharedElement {
                        key,
                        child: Box::new(widget),
                    };
                }
                "material" => {
                    let mat_name = self.take_ident("material name")?;
                    self.expect_symbol(')')?;
                    widget = Widget::Material {
                        material: mat_name,
                        child: Box::new(widget),
                    };
                }
                "offset" => {
                    let x = self.parse_expression()?;
                    self.expect_symbol(',')?;
                    let y = self.parse_expression()?;
                    self.expect_symbol(')')?;
                    widget = Widget::Offset {
                        x,
                        y,
                        child: Box::new(widget),
                    };
                }
                "on_hover" => {
                    let mut enter_action = None;
                    let mut exit_action = None;
                    let mut exit_delay_ms = 0;
                    let mut hover_group = None;
                    let mut seen = HashSet::new();
                    while !self.at_symbol(')') {
                        let (line, column) = self.location();
                        let option = self.take_ident("hover option")?;
                        self.expect_symbol(':')?;
                        if !seen.insert(option.clone()) {
                            return Err(self.error_at(
                                line,
                                column,
                                format!("hover option `{option}` is repeated"),
                            ));
                        }
                        match option.as_str() {
                            "enter" => enter_action = Some(self.take_ident("enter action")?),
                            "exit" => exit_action = Some(self.take_ident("exit action")?),
                            "exit_delay_ms" => exit_delay_ms = self.take_u32("exit_delay_ms")?,
                            "group" => hover_group = Some(self.take_ident("hover group")?),
                            _ => {
                                return Err(self.error_at(
                                    line,
                                    column,
                                    "hover options are `enter`, `exit`, `exit_delay_ms`, and `group`".to_owned(),
                                ));
                            }
                        }
                        if self.at_symbol(',') {
                            self.advance();
                        }
                    }
                    self.expect_symbol(')')?;
                    widget = Widget::HoverAction {
                        enter_action,
                        exit_action,
                        exit_delay_ms,
                        hover_group,
                        child: Box::new(widget),
                    };
                }
                "pointer_lighting" => {
                    let enabled = if self.at_symbol(')') {
                        true
                    } else {
                        self.take_bool("pointer_lighting enabled")?
                    };
                    self.expect_symbol(')')?;
                    widget = Widget::PointerLighting {
                        enabled,
                        child: Box::new(widget),
                    };
                }
                "transformable" => {
                    let mut handles = Vec::new();
                    let mut preserve_aspect = false;
                    let mut snap_grid = None;
                    while !self.at_symbol(')') {
                        let prop = self.take_ident(
                            "transformable option (handles, preserve_aspect, snap_grid)",
                        )?;
                        self.expect_symbol(':')?;
                        match prop.as_str() {
                            "handles" => {
                                self.expect_symbol('[')?;
                                while !self.at_symbol(']') {
                                    handles.push(self.take_ident("handle type")?);
                                    if self.at_symbol(',') {
                                        self.advance();
                                    } else {
                                        break;
                                    }
                                }
                                self.expect_symbol(']')?;
                            }
                            "aspect_ratio" | "preserve_aspect" => {
                                preserve_aspect = true;
                                if matches!(&self.current().kind, TokenKind::Ident(w) if w == "preserve")
                                {
                                    self.advance();
                                }
                            }
                            "snap" | "snap_grid" => {
                                snap_grid = Some(self.take_u32("snap grid size")?);
                            }
                            other => {
                                return Err(self.error_here(format!(
                                    "unknown transformable option `{other}`"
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
                    widget = Widget::Transformable {
                        handles,
                        preserve_aspect,
                        snap_grid,
                        child: Box::new(widget),
                    };
                }
                "toast" | "notification" => {
                    let mut on_success = None;
                    let mut on_failure = None;
                    let mut priority = None;
                    let mut retry_action = None;
                    let mut cancel_action = None;
                    while !self.at_symbol(')') {
                        let prop = self.take_ident(
                            "notification option (on_success, on_failure, priority, retry, cancel)",
                        )?;
                        self.expect_symbol(':')?;
                        match prop.as_str() {
                            "on_success" => {
                                on_success = Some(self.take_string("success toast message")?)
                            }
                            "on_failure" => {
                                on_failure = Some(self.take_string("failure alert message")?)
                            }
                            "retry" | "retry_action" => {
                                let (value_line, value_column) = self.location();
                                let ident = self.take_ident("retry action name")?;
                                if ident.is_empty() {
                                    return Err(self.error_at(
                                        value_line,
                                        value_column,
                                        "retry action must be a non-empty action name",
                                    ));
                                }
                                retry_action = Some(ident);
                            }
                            "cancel" | "cancel_action" => {
                                let (value_line, value_column) = self.location();
                                let ident = self.take_ident("cancel action name")?;
                                if ident.is_empty() {
                                    return Err(self.error_at(
                                        value_line,
                                        value_column,
                                        "cancel action must be a non-empty action name",
                                    ));
                                }
                                cancel_action = Some(ident);
                            }
                            "priority" => {
                                let (value_line, value_column) = self.location();
                                let ident = self
                                    .take_ident("toast priority (low, normal, high, critical)")?;
                                priority = Some(match ident.as_str() {
                                    "low" => crate::notification::ToastPriority::Low,
                                    "normal" => crate::notification::ToastPriority::Normal,
                                    "high" => crate::notification::ToastPriority::High,
                                    "critical" => crate::notification::ToastPriority::Critical,
                                    other => {
                                        return Err(self.error_at(
                                            value_line,
                                            value_column,
                                            format!(
                                                "unknown toast priority `{other}` (expected low, normal, high, critical)"
                                            ),
                                        ));
                                    }
                                });
                            }
                            other => {
                                return Err(self
                                    .error_here(format!("unknown notification option `{other}`")));
                            }
                        }
                        if self.at_symbol(',') {
                            self.advance();
                        } else {
                            break;
                        }
                    }
                    self.expect_symbol(')')?;
                    widget = Widget::NotificationToast {
                        on_success,
                        on_failure,
                        priority,
                        retry_action,
                        cancel_action,
                        child: Box::new(widget),
                    };
                }
                _ => {
                    return Err(self.error_at(
                        line,
                        column,
                        format!("unknown modifier `.{modifier}`"),
                    ));
                }
            }
        }
        Ok(widget)
    }
}
