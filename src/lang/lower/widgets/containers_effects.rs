use super::*;

/// Effect/motion widget arms of `lower_containers`, split out to keep the
/// dispatcher under the repository line budget (REQ-400 follow-up).
pub(crate) fn lower_containers_effects(
    widget: &Widget,
    states: &dyn StateLookup,
    components: &HashMap<String, Component>,
    component_stack: &mut Vec<String>,
) -> Result<Option<View>, String> {
    let view = match widget {
        Widget::Opacity {
            binding,
            animation,
            child,
        } => {
            let Some(Value::Float(opacity)) = states.get(binding) else {
                return Err(format!("opacity binding `{binding}` must be Float"));
            };
            View::Opacity {
                opacity: *opacity as f32,
                animation: animation.clone(),
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Cursor { name, child } => View::Cursor {
            name: name.clone(),
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::Scale {
            factor,
            animation,
            child,
        } => {
            let Value::Float(factor) = evaluate(factor, states)? else {
                return Err("Scale factor must evaluate to Float".to_owned());
            };
            if !factor.is_finite() || !(0.01..=100.0).contains(&factor) {
                return Err("Scale factor must be finite and between 0.01 and 100".to_owned());
            }
            View::Scale {
                factor: factor as f32,
                animation: animation.clone(),
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Haze {
            amplitude_rad,
            frequency_hz,
            child,
        } => {
            if !amplitude_rad.is_finite() || !(0.0..=0.6).contains(amplitude_rad) {
                return Err("Haze amplitude must be in [0, 0.6] radians".to_owned());
            }
            if !frequency_hz.is_finite() || !(0.02..=4.0).contains(frequency_hz) {
                return Err("Haze frequency must be in [0.02, 4] Hz".to_owned());
            }
            View::Haze {
                amplitude_rad: *amplitude_rad as f32,
                frequency_hz: *frequency_hz as f32,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::BackdropBlur { radius, child } => crate::view::View::backdrop_blur(
            *radius,
            lower_widget(child, states, components, component_stack)?,
        ),
        Widget::Frosted { spec, child } => crate::view::View::frosted(
            *spec,
            crate::frosted_panel::FrostedTheme::Dark,
            lower_widget(child, states, components, component_stack)?,
        ),
        Widget::Glow { child } => View::Glow {
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::Float { amplitude, child } => {
            if !amplitude.is_finite() || !(0.0..=4.0).contains(amplitude) {
                return Err("Float amplitude must be in [0, 4]".to_owned());
            }
            View::Float {
                amplitude: *amplitude as f32,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Tilt {
            amplitude_rad,
            child,
        } => {
            if !amplitude_rad.is_finite() || !(0.0..=0.3).contains(amplitude_rad) {
                return Err("Tilt amplitude must be in [0, 0.3] radians".to_owned());
            }
            View::Tilt {
                amplitude_rad: *amplitude_rad as f32,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Orbit {
            revolutions_per_second,
            child,
        } => {
            if !revolutions_per_second.is_finite() || !(0.02..=4.0).contains(revolutions_per_second)
            {
                return Err("Orbit rate must be in [0.02, 4] rev/s".to_owned());
            }
            View::Orbit {
                revolutions_per_second: *revolutions_per_second as f32,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Radiate { duration_ms, child } => {
            if *duration_ms == 0 || *duration_ms > 10_000 {
                return Err("Radiate duration must be in (0, 10000] ms".to_owned());
            }
            View::Radiate {
                duration_ms: *duration_ms,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Typewriter {
            chars_per_second,
            child,
        } => {
            if !chars_per_second.is_finite() || !(0.1..=400.0).contains(chars_per_second) {
                return Err("Typewriter speed must be in [0.1, 400] chars/s".to_owned());
            }
            View::Typewriter {
                chars_per_second: *chars_per_second as f32,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::MotionBlur { spread, child } => View::MotionBlur {
            spread: *spread as f32,
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::PageCurl { peel_deg, child } => {
            if !(0.0..=80.0).contains(peel_deg) {
                return Err("Page curl peel_deg must be in [0, 80]".to_owned());
            }
            View::PageCurl {
                peel_deg: *peel_deg as f32,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Chain {
            frequency_hz,
            child,
        } => {
            if !(0.1..=8.0).contains(frequency_hz) {
                return Err("Chain frequency must be in [0.1, 8] Hz".to_owned());
            }
            View::Chain {
                frequency_hz: *frequency_hz as f32,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Collision {
            frequency_hz,
            child,
        } => {
            if !(0.05..=8.0).contains(frequency_hz) {
                return Err("Collision frequency must be in [0.05, 8] Hz".to_owned());
            }
            View::Collision {
                frequency_hz: *frequency_hz as f32,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Flocking { child } => View::Flocking {
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::HeightReveal { duration_ms, child } => {
            if *duration_ms == 0 || *duration_ms > 10_000 {
                return Err("Height reveal duration must be in (0, 10000] ms".to_owned());
            }
            View::HeightReveal {
                duration_ms: *duration_ms,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Minimize { duration_ms, child } => {
            if *duration_ms == 0 || *duration_ms > 10_000 {
                return Err("Minimize duration must be in (0, 10000] ms".to_owned());
            }
            View::Minimize {
                duration_ms: *duration_ms,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::RollingNumber {
            value,
            duration_ms,
            child,
        } => {
            if *duration_ms == 0 || *duration_ms > 10_000 {
                return Err("Rolling number duration must be in (0, 10000] ms".to_owned());
            }
            View::RollingNumber {
                value: *value,
                duration_ms: *duration_ms,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::ChartLine { duration_ms, child } => {
            if *duration_ms == 0 || *duration_ms > 10_000 {
                return Err("Chart line duration must be in (0, 10000] ms".to_owned());
            }
            View::ChartLine {
                duration_ms: *duration_ms,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::ProgressMorph { duration_ms, child } => {
            if *duration_ms == 0 || *duration_ms > 10_000 {
                return Err("Progress morph duration must be in (0, 10000] ms".to_owned());
            }
            View::ProgressMorph {
                duration_ms: *duration_ms,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Reveal { duration_ms, child } => View::Reveal {
            duration_ms: *duration_ms,
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::BorderTracer { speed, child } => View::BorderTracer {
            speed: *speed as f32,
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::Pendulum {
            frequency_hz,
            amplitude_rad,
            damping_seconds,
            child,
        } => {
            if !frequency_hz.is_finite() || !(0.02..=8.0).contains(frequency_hz) {
                return Err("Pendulum frequency must be finite and in [0.02, 8] Hz".to_owned());
            }
            if !amplitude_rad.is_finite() || !(0.0..=1.2).contains(amplitude_rad) {
                return Err("Pendulum amplitude must be finite and in [0, 1.2] rad".to_owned());
            }
            if !damping_seconds.is_finite() || *damping_seconds <= 0.0 {
                return Err("Pendulum damping must be finite and greater than zero".to_owned());
            }
            View::Pendulum {
                frequency_hz: *frequency_hz as f32,
                amplitude_rad: *amplitude_rad as f32,
                damping_seconds: *damping_seconds as f32,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Feel { spec, child } => View::Feel {
            spec: spec.clone(),
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::PressScale { min_scale, child } => {
            if !min_scale.is_finite() || !(0.1..=2.0).contains(min_scale) {
                return Err("Press scale must be finite and in [0.1, 2.0]".to_owned());
            }
            View::PressScale {
                min_scale: *min_scale as f32,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Ripple { duration_ms, child } => {
            if *duration_ms == 0 || *duration_ms > 10_000 {
                return Err("Ripple duration must be in (0, 10000] milliseconds".to_owned());
            }
            View::Ripple {
                duration_ms: *duration_ms,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::DragInertia {
            stiffness,
            damping,
            max_offset,
            child,
        } => {
            if !stiffness.is_finite() || !(1.0..=10_000.0).contains(stiffness) {
                return Err("Drag inertia stiffness must be in [1, 10000]".to_owned());
            }
            if !damping.is_finite() || !(0.0..=1_000.0).contains(damping) {
                return Err("Drag inertia damping must be in [0, 1000]".to_owned());
            }
            if !max_offset.is_finite() || !(1.0..=4096.0).contains(max_offset) {
                return Err("Drag inertia max_offset must be in [1, 4096]".to_owned());
            }
            View::DragInertia {
                stiffness: *stiffness as f32,
                damping: *damping as f32,
                max_offset: *max_offset as f32,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Liquid { child } => View::Liquid {
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::Shimmer { duration_ms, child } => View::Shimmer {
            duration_ms: *duration_ms,
            child: Box::new(lower_widget(child, states, components, component_stack)?),
        },
        Widget::Magnify {
            max_scale,
            radius,
            child,
        } => {
            let Value::Float(max_scale) = evaluate(max_scale, states)? else {
                return Err("Magnify max_scale must evaluate to Float".to_owned());
            };
            let Value::Float(radius) = evaluate(radius, states)? else {
                return Err("Magnify radius must evaluate to Float".to_owned());
            };
            if !max_scale.is_finite() || !(1.0..=8.0).contains(&max_scale) {
                return Err("Magnify max_scale must be finite and between 1.0 and 8.0".to_owned());
            }
            if !radius.is_finite() || radius <= 0.0 || radius > 32_768.0 {
                return Err("Magnify radius must be finite and in (0, 32768]".to_owned());
            }
            View::Magnify {
                max_scale: max_scale as f32,
                radius: radius as f32,
                child: Box::new(lower_widget(child, states, components, component_stack)?),
            }
        }
        Widget::Shadow { spec, child } => {
            let child = lower_widget(child, states, components, component_stack)?;
            child.soft_shadow(spec.clone())
        }
        _ => {
            return super::containers_layout::lower_containers_layout(
                widget,
                states,
                components,
                component_stack,
            );
        }
    };
    Ok(Some(view))
}
