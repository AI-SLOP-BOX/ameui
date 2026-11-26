//! Widget modifier parsing for the Ame language.

pub(super) fn supports_text_decoration(widget: &Widget) -> bool {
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

pub(super) fn text_role_for_decoration(widget: &Widget) -> Option<crate::view::TextRole> {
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
            widget = self.parse_modifier_tail(widget, &modifier, line, column)?;
        }
        Ok(widget)
    }
}
