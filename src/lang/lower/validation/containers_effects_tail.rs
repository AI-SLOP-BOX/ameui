use super::super::widget_misc::WidgetMisc;
use super::super::*;

pub(super) fn validate_containers_effects_tail(
    widget: &Widget,
    ctx: &mut WidgetValidationCtx<'_>,
) -> Result<bool, String> {
    match widget {
        Widget::Glow { child }
        | Widget::Float { child, .. }
        | Widget::Tilt { child, .. }
        | Widget::Orbit { child, .. }
        | Widget::Radiate { child, .. }
        | Widget::Typewriter { child, .. }
        | Widget::MotionBlur { child, .. }
        | Widget::PageCurl { child, .. }
        | Widget::Chain { child, .. }
        | Widget::Collision { child, .. }
        | Widget::Flocking { child, .. }
        | Widget::HeightReveal { child, .. }
        | Widget::Minimize { child, .. }
        | Widget::RollingNumber { child, .. }
        | Widget::ChartLine { child, .. }
        | Widget::ProgressMorph { child, .. } => {
            validate_widget(child, ctx)?;
        }
        Widget::BorderTracer { speed, child } => {
            if !(0.0..=16.0).contains(speed) {
                return Err("Border tracer speed must be in [0, 16] cycles per second".to_owned());
            }
            validate_widget(child, ctx)?;
        }
        Widget::Liquid { child } => {
            validate_widget(child, ctx)?;
        }
        Widget::Shadow { child, .. } => {
            validate_widget(child, ctx)?;
        }
        Widget::Feel { child, .. } => {
            validate_widget(child, ctx)?;
        }
        Widget::PressScale { min_scale, child } => {
            if !min_scale.is_finite() || !(0.1..=2.0).contains(min_scale) {
                return Err("Press scale must be finite and in [0.1, 2.0]".to_owned());
            }
            validate_widget(child, ctx)?;
        }
        Widget::Ripple { duration_ms, child } => {
            if *duration_ms == 0 || *duration_ms > 10_000 {
                return Err("Ripple duration must be in (0, 10000] milliseconds".to_owned());
            }
            validate_widget(child, ctx)?;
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
            validate_widget(child, ctx)?;
        }
        Widget::Shimmer { duration_ms, child } => {
            if *duration_ms == 0 || *duration_ms > 10_000 {
                return Err("shimmer duration must be in (0, 10000] milliseconds".to_owned());
            }
            validate_widget(child, ctx)?;
        }
        Widget::Magnify {
            max_scale,
            radius,
            child,
        } => {
            if check_expression(max_scale, ctx.state_types)? != AmeType::Float {
                return Err("Magnify max_scale must have type Float".to_owned());
            }
            if check_expression(radius, ctx.state_types)? != AmeType::Float {
                return Err("Magnify radius must have type Float".to_owned());
            }
            if matches!(max_scale, Expr::Literal(Value::Float(value)) if !value.is_finite() || !(1.0..=8.0).contains(value))
            {
                return Err("Magnify max_scale must be between 1.0 and 8.0".to_owned());
            }
            if matches!(radius, Expr::Literal(Value::Float(value)) if !value.is_finite() || *value <= 0.0 || *value > 32_768.0)
            {
                return Err("Magnify radius must be in (0, 32768]".to_owned());
            }
            validate_widget(child, ctx)?;
        }

        Widget::AlignGroup(children) => {
            if children.is_empty() {
                return Err("AlignGroup requires at least one child".to_owned());
            }
            for child in children {
                validate_widget(child, ctx)?;
            }
        }
        Widget::SettingsRow {
            label,
            label_width,
            children,
        } => {
            if label.trim().is_empty() || label.chars().count() > 256 {
                return Err("SettingsRow label must contain 1–256 characters".to_owned());
            }
            if !(48..=640).contains(label_width) {
                return Err("SettingsRow label_width must be between 48 and 640".to_owned());
            }
            for child in children {
                validate_widget(child, ctx)?;
            }
        }
        Widget::AttachedButton {
            label,
            action,
            child,
        } => {
            if label.trim().is_empty() || label.chars().count() > 128 {
                return Err("AttachedButton label must contain 1–128 characters".to_owned());
            }
            validate_template(label, ctx.state_types)?;
            if !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types) {
                return Err(format!(
                    "AttachedButton refers to unknown action `{action}`"
                ));
            }
            validate_widget(child, ctx)?;
        }
        Widget::AdaptiveGrid {
            min_item_width,
            max_item_width,
            max_columns,
            children,
            ..
        } => {
            let max_width_ok = max_item_width
                .as_ref()
                .is_none_or(|width| *width >= *min_item_width && *width <= 8192);
            if !(1..=8192).contains(min_item_width)
                || !max_width_ok
                || !(1..=32).contains(max_columns)
            {
                return Err("AdaptiveGrid parameters are outside the supported ranges".to_owned());
            }
            for child in children {
                validate_widget(child, ctx)?;
            }
        }
        Widget::Grid {
            columns,
            spacing,
            children,
        } => {
            if !(1..=16).contains(columns) || *spacing > 256 {
                return Err("Grid columns must be 1–16 and spacing at most 256".to_owned());
            }
            for child in children {
                validate_widget(child, ctx)?;
            }
        }
        Widget::GridSpan {
            column,
            row,
            columns,
            rows,
            child,
        } => {
            if !(1..=16).contains(columns)
                || !(1..=256).contains(rows)
                || column.is_some_and(|value| !(1..=16).contains(&value))
                || row.is_some_and(|value| !(1..=256).contains(&value))
            {
                return Err("GridSpan columns must be 1–16 and rows 1–256".to_owned());
            }
            validate_widget(child, ctx)?;
        }

        Widget::Misc(misc) => match misc.as_ref() {
            WidgetMisc::SettingsSection { title, children } => {
                if title.trim().is_empty() || title.chars().count() > 256 {
                    return Err("SettingsSection title must contain 1–256 characters".to_owned());
                }
                for child in children {
                    validate_widget(child, ctx)?;
                }
            }
            WidgetMisc::SettingsCard { title, children } => {
                if title.trim().is_empty() || title.chars().count() > 256 {
                    return Err("SettingsCard title must contain 1–256 characters".to_owned());
                }
                for child in children {
                    validate_widget(child, ctx)?;
                }
            }
            WidgetMisc::NamedGrid {
                rows,
                columns,
                areas,
                spacing,
                children,
            } => {
                if *spacing > 256 {
                    return Err("NamedGrid spacing must be at most 256".to_owned());
                }
                if rows.is_empty() || columns.is_empty() || areas.is_empty() {
                    return Err("NamedGrid requires non-empty rows, columns, and areas".to_owned());
                }
                if columns.len() > 16 || rows.len() > 256 {
                    return Err(
                        "NamedGrid exceeds supported dimensions (max 16 columns, 256 rows)"
                            .to_owned(),
                    );
                }
                let row_refs: Vec<(&str, f64)> =
                    rows.iter().map(|(n, w)| (n.as_str(), *w)).collect();
                let col_refs: Vec<(&str, f64)> =
                    columns.iter().map(|(n, w)| (n.as_str(), *w)).collect();
                let mut layout =
                    crate::layout::named_grid::NamedGridLayout::new(&row_refs, &col_refs)?;
                for area in areas {
                    layout
                        .define_area(
                            &area.name,
                            &area.row_start,
                            &area.row_end,
                            &area.col_start,
                            &area.col_end,
                        )
                        .map_err(|error| error.to_string())?;
                }
                for (index, child) in children.iter().enumerate() {
                    let Widget::Misc(misc) = child else {
                        return Err(
                            "every direct child of NamedGrid must use `.grid_area(\"...\")`"
                                .to_owned(),
                        );
                    };
                    let WidgetMisc::GridArea { area, child: inner } = misc.as_ref() else {
                        return Err(
                            "every direct child of NamedGrid must use `.grid_area(\"...\")`"
                                .to_owned(),
                        );
                    };
                    layout
                        .place(format!("child{index}"), area)
                        .map_err(|error| error.to_string())?;
                    validate_widget(inner, ctx)?;
                }
            }
            WidgetMisc::GridArea { .. } => {
                return Err(
                    "`.grid_area(...)` can only be used on direct children of NamedGrid".to_owned(),
                );
            }
            WidgetMisc::Breadcrumb { action, .. } => {
                if !known_action(action, ctx.actions, ctx.host_actions, ctx.state_types) {
                    return Err(format!("Breadcrumb refers to unknown action `{action}`"));
                }
            }
            WidgetMisc::AccessibleHitArea {
                action_id, child, ..
            } => {
                if !known_action(action_id, ctx.actions, ctx.host_actions, ctx.state_types) {
                    return Err(format!(
                        "AccessibleHitArea refers to unknown action `{action_id}`"
                    ));
                }
                validate_widget(child, ctx)?;
            }
            WidgetMisc::AccessibilityLabel { name, child } => {
                if name.trim().is_empty() || name.chars().count() > 256 {
                    return Err("a11y_label must contain 1–256 characters".to_owned());
                }
                validate_template(name, ctx.state_types)?;
                validate_widget(child, ctx)?;
            }
            _ => {}
        },
        _ => return Ok(false),
    }
    Ok(true)
}
