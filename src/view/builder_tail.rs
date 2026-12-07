use super::builder::build_node;
use super::*;

const MAX_SAFE_JSON_INTEGER: u64 = 9_007_199_254_740_991;

/// Tail of `build_node`'s kind/children dispatch table (800-line budget).
/// Returns the original `View` when it does not handle the variant.
pub(crate) fn build_node_tail(
    view: View,
    id: ViewId,
    next_id: &mut u64,
    actions: &mut ActionRegistry,
    identity: &NodePath,
) -> Result<Result<(ViewKind, Vec<ViewNode>), View>, ViewBuildError> {
    let result = match view {
        View::Collision {
            frequency_hz,
            child,
        } => {
            if !frequency_hz.is_finite() || !(0.05..=8.0).contains(&frequency_hz) {
                return Err(ViewBuildError::InvalidTree(
                    "collision frequency must be finite and in [0.05, 8] Hz".to_owned(),
                ));
            }
            (
                ViewKind::Collision { frequency_hz },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Flocking { child } => (
            ViewKind::Flocking {},
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::HeightReveal { duration_ms, child } => {
            if duration_ms == 0 || duration_ms > 10_000 {
                return Err(ViewBuildError::InvalidTree(
                    "height reveal must be in (0, 10000] milliseconds".to_owned(),
                ));
            }
            (
                ViewKind::HeightReveal { duration_ms },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Minimize { duration_ms, child } => {
            if duration_ms == 0 || duration_ms > 10_000 {
                return Err(ViewBuildError::InvalidTree(
                    "minimize duration must be in (0, 10000] milliseconds".to_owned(),
                ));
            }
            (
                ViewKind::Minimize { duration_ms },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::RollingNumber {
            value,
            duration_ms,
            child,
        } => {
            if duration_ms == 0 || duration_ms > 10_000 {
                return Err(ViewBuildError::InvalidTree(
                    "rolling number duration must be in (0, 10000] milliseconds".to_owned(),
                ));
            }
            (
                ViewKind::RollingNumber { value, duration_ms },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::ChartLine { duration_ms, child } => {
            if duration_ms == 0 || duration_ms > 10_000 {
                return Err(ViewBuildError::InvalidTree(
                    "chart line duration must be in (0, 10000] milliseconds".to_owned(),
                ));
            }
            (
                ViewKind::ChartLine { duration_ms },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::ProgressMorph { duration_ms, child } => {
            if duration_ms == 0 || duration_ms > 10_000 {
                return Err(ViewBuildError::InvalidTree(
                    "progress morph duration must be in (0, 10000] milliseconds".to_owned(),
                ));
            }
            (
                ViewKind::ProgressMorph { duration_ms },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Haze {
            amplitude_rad,
            frequency_hz,
            child,
        } => {
            if !amplitude_rad.is_finite() || !(0.0..=0.6).contains(&amplitude_rad) {
                return Err(ViewBuildError::InvalidTree(
                    "haze amplitude must be finite and in [0, 0.6] radians".to_owned(),
                ));
            }
            if !frequency_hz.is_finite() || !(0.02..=4.0).contains(&frequency_hz) {
                return Err(ViewBuildError::InvalidTree(
                    "haze frequency must be finite and in [0.02, 4] Hz".to_owned(),
                ));
            }
            (
                ViewKind::Haze {
                    amplitude_rad,
                    frequency_hz,
                },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Glow { child } => (
            ViewKind::Glow {},
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::Float { amplitude, child } => {
            if !amplitude.is_finite() || !(0.0..=4.0).contains(&amplitude) {
                return Err(ViewBuildError::InvalidTree(
                    "float amplitude must be finite and in [0, 4]".to_owned(),
                ));
            }
            (
                ViewKind::Float { amplitude },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Tilt {
            amplitude_rad,
            child,
        } => {
            if !amplitude_rad.is_finite() || !(0.0..=0.3).contains(&amplitude_rad) {
                return Err(ViewBuildError::InvalidTree(
                    "tilt amplitude must be finite and in [0, 0.3] radians".to_owned(),
                ));
            }
            (
                ViewKind::Tilt { amplitude_rad },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Orbit {
            revolutions_per_second,
            child,
        } => {
            if !revolutions_per_second.is_finite()
                || !(0.02..=4.0).contains(&revolutions_per_second)
            {
                return Err(ViewBuildError::InvalidTree(
                    "orbit rate must be finite and in [0.02, 4] rev/s".to_owned(),
                ));
            }
            (
                ViewKind::Orbit {
                    revolutions_per_second,
                },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Radiate { duration_ms, child } => {
            if duration_ms == 0 || duration_ms > 10_000 {
                return Err(ViewBuildError::InvalidTree(
                    "radiate duration must be in (0, 10000] milliseconds".to_owned(),
                ));
            }
            (
                ViewKind::Radiate { duration_ms },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Typewriter {
            chars_per_second,
            child,
        } => {
            if !chars_per_second.is_finite() || !(0.1..=400.0).contains(&chars_per_second) {
                return Err(ViewBuildError::InvalidTree(
                    "typewriter speed must be finite and in [0.1, 400] chars/s".to_owned(),
                ));
            }
            (
                ViewKind::Typewriter { chars_per_second },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Reveal { duration_ms, child } => (
            ViewKind::Reveal { duration_ms },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::BorderTracer { speed, child } => (
            ViewKind::BorderTracer { speed },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::Pendulum {
            frequency_hz,
            amplitude_rad,
            damping_seconds,
            child,
        } => {
            if !frequency_hz.is_finite() || !(0.02..=8.0).contains(&frequency_hz) {
                return Err(ViewBuildError::InvalidTree(
                    "pendulum frequency must be finite and between 0.02 and 8 Hz".to_owned(),
                ));
            }
            if !amplitude_rad.is_finite() || !(0.0..=1.2).contains(&amplitude_rad) {
                return Err(ViewBuildError::InvalidTree(
                    "pendulum amplitude must be finite and between 0 and 1.2 radians".to_owned(),
                ));
            }
            if !damping_seconds.is_finite() || damping_seconds <= 0.0 {
                return Err(ViewBuildError::InvalidTree(
                    "pendulum damping must be finite and greater than zero".to_owned(),
                ));
            }
            (
                ViewKind::Pendulum {
                    frequency_hz,
                    amplitude_rad,
                    damping_seconds,
                },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::AdaptiveGrid { spec, children } => {
            if !spec.is_valid() {
                return Err(ViewBuildError::InvalidTree(
                    "adaptive grid parameters are outside the supported ranges".to_owned(),
                ));
            }
            (
                ViewKind::AdaptiveGrid { spec },
                children
                    .into_iter()
                    .enumerate()
                    .map(|(slot, child)| {
                        build_node(child, next_id, actions, &identity.child_slot(slot as u32))
                    })
                    .collect::<Result<Vec<_>, _>>()?,
            )
        }
        View::Grid {
            columns,
            spacing,
            children,
        } => (
            ViewKind::Grid { columns, spacing },
            children
                .into_iter()
                .enumerate()
                .map(|(slot, child)| {
                    build_node(child, next_id, actions, &identity.child_slot(slot as u32))
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        View::Responsive {
            breakpoint,
            regular_breakpoint,
            compact,
            regular,
            wide,
        } => {
            let has_compact = compact.is_some();
            let has_regular = regular.is_some();
            if breakpoint == 0 || regular_breakpoint.is_some_and(|regular| regular <= breakpoint) {
                return Err(ViewBuildError::InvalidTree(
                    "responsive breakpoints must be positive and strictly increasing".to_owned(),
                ));
            }
            let mut children =
                Vec::with_capacity(1 + usize::from(has_compact) + usize::from(has_regular));
            if let Some(compact) = compact {
                children.push(build_node(
                    *compact,
                    next_id,
                    actions,
                    &identity.child_slot(children.len() as u32),
                )?);
            }
            if let Some(regular) = regular {
                children.push(build_node(
                    *regular,
                    next_id,
                    actions,
                    &identity.child_slot(children.len() as u32),
                )?);
            }
            children.push(build_node(
                *wide,
                next_id,
                actions,
                &identity.child_slot(children.len() as u32),
            )?);
            (
                ViewKind::Responsive {
                    breakpoint,
                    regular_breakpoint,
                    has_compact,
                    has_regular,
                },
                children,
            )
        }
        View::GridSpan {
            column,
            row,
            columns,
            rows,
            child,
        } => (
            ViewKind::GridSpan {
                column,
                row,
                columns,
                rows,
            },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::HorizontalVirtualList {
            width,
            height,
            item_width,
            variable_width,
            overscan,
            total_count,
            start_index,
            source_id,
            children,
        } => {
            let mut seen = HashSet::new();
            let mut nodes = Vec::with_capacity(children.len());
            for (key, child) in children {
                let safe_integer = match &key {
                    StableKey::Integer(value) => value.unsigned_abs() <= MAX_SAFE_JSON_INTEGER,
                    StableKey::Unsigned(value) => *value <= MAX_SAFE_JSON_INTEGER,
                    StableKey::String(_) => true,
                };
                if !safe_integer {
                    return Err(ViewBuildError::UnsafeIntegerKey {
                        key,
                        collection: identity.clone(),
                    });
                }
                if !seen.insert(key.clone()) {
                    return Err(ViewBuildError::DuplicateKey {
                        key,
                        collection: identity.clone(),
                    });
                }
                nodes.push(build_node(
                    child,
                    next_id,
                    actions,
                    &identity.child_key(key),
                )?);
            }
            (
                ViewKind::HorizontalVirtualList {
                    width,
                    height,
                    item_width,
                    variable_width,
                    overscan,
                    total_count,
                    start_index,
                    source_id,
                },
                nodes,
            )
        }
        View::VirtualList {
            height,
            row_height,
            overscan,
            total_count,
            start_index,
            source_id,
            grid,
            variable_height,
            children,
        } => {
            let mut seen = HashSet::new();
            let mut nodes = Vec::with_capacity(children.len());
            for (key, child) in children {
                let safe_integer = match &key {
                    StableKey::Integer(value) => value.unsigned_abs() <= MAX_SAFE_JSON_INTEGER,
                    StableKey::Unsigned(value) => *value <= MAX_SAFE_JSON_INTEGER,
                    StableKey::String(_) => true,
                };
                if !safe_integer {
                    return Err(ViewBuildError::UnsafeIntegerKey {
                        key,
                        collection: identity.clone(),
                    });
                }
                if !seen.insert(key.clone()) {
                    return Err(ViewBuildError::DuplicateKey {
                        key,
                        collection: identity.clone(),
                    });
                }
                nodes.push(build_node(
                    child,
                    next_id,
                    actions,
                    &identity.child_key(key),
                )?);
            }
            (
                ViewKind::VirtualList {
                    height,
                    row_height,
                    overscan,
                    total_count,
                    start_index,
                    source_id,
                    grid,
                    variable_height,
                },
                nodes,
            )
        }
        View::Center(children) => (
            ViewKind::Center,
            children
                .into_iter()
                .enumerate()
                .map(|(slot, child)| {
                    build_node(child, next_id, actions, &identity.child_slot(slot as u32))
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        View::Overlay {
            base,
            foreground,
            dismiss_action_id,
        } => (
            ViewKind::Overlay { dismiss_action_id },
            vec![
                build_node(*base, next_id, actions, &identity.child_slot(0))?,
                build_node(*foreground, next_id, actions, &identity.child_slot(1))?,
            ],
        ),
        View::Card(children) => (
            ViewKind::Card,
            children
                .into_iter()
                .enumerate()
                .map(|(slot, child)| {
                    build_node(child, next_id, actions, &identity.child_slot(slot as u32))
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        View::CardStyled {
            children,
            padding,
            spacing,
            hover_color,
            hover_border_color,
            hover_duration_ms,
            hover_easing,
            hover_elevation,
            hover_strength,
            hover_scale,
            background_color,
            border_color,
            radius,
            border,
            corner_smoothing,
            shadows,
        } => (
            ViewKind::CardStyled {
                padding,
                spacing,
                hover_color,
                hover_border_color,
                hover_duration_ms,
                hover_easing,
                hover_elevation,
                hover_strength,
                hover_scale,
                background_color,
                border_color,
                radius,
                border,
                corner_smoothing,
                shadows,
            },
            children
                .into_iter()
                .enumerate()
                .map(|(slot, child)| {
                    build_node(child, next_id, actions, &identity.child_slot(slot as u32))
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        View::Spacer => (ViewKind::Spacer, Vec::new()),
        View::ScrollView {
            height,
            follow_bottom,
            scroll_to,
            children,
        } => (
            ViewKind::ScrollView {
                height: if height == u32::MAX { 1 } else { height },
                auto_height: height == u32::MAX,
                follow_bottom,
                scroll_to,
                scrollbar: ScrollbarVisibility::Auto,
            },
            children
                .into_iter()
                .enumerate()
                .map(|(slot, child)| {
                    build_node(child, next_id, actions, &identity.child_slot(slot as u32))
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        View::HorizontalScrollView { width, children } => (
            ViewKind::HorizontalScrollView { width, id: None, scrollbar: ScrollbarVisibility::Auto },
            children
                .into_iter()
                .enumerate()
                .map(|(slot, child)| {
                    build_node(child, next_id, actions, &identity.child_slot(slot as u32))
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        View::HorizontalScrollViewSynced {
            width,
            id,
            children,
        } => (
            ViewKind::HorizontalScrollView {
                width,
                id: Some(id),
                scrollbar: ScrollbarVisibility::Auto,
            },
            children
                .into_iter()
                .enumerate()
                .map(|(slot, child)| {
                    build_node(child, next_id, actions, &identity.child_slot(slot as u32))
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        View::ScrollbarPolicy { visibility, child } => {
            let mut node = build_node(*child, next_id, actions, identity)?;
            match &mut node.kind {
                ViewKind::ScrollView { scrollbar, .. }
                | ViewKind::HorizontalScrollView { scrollbar, .. } => {
                    *scrollbar = visibility;
                }
                _ => {}
            }
            (node.kind, node.children)
        }
        View::SyncScroll {
            views,
            proportional,
            child,
        } => (
            ViewKind::SyncScroll {
                views,
                proportional,
            },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::TableColumnTrack {
            index,
            width,
            header,
            child,
        } => (
            ViewKind::TableColumnTrack {
                index,
                width,
                header,
            },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::Frame {
            width,
            height,
            animation,
            child,
        } => (
            ViewKind::Frame {
                width,
                height,
                animation,
            },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::AnimatedVisibility { child } => (
            ViewKind::AnimatedVisibility,
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::Static { child } => (
            ViewKind::Static,
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::RelativeWidth {
            width,
            min_width,
            max_width,
            child,
        } => (
            ViewKind::RelativeWidth {
                width,
                min_width,
                max_width,
            },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::RelativeFrame {
            height,
            min_height,
            max_height,
            child,
        } => (
            ViewKind::RelativeFrame {
                height,
                min_height,
                max_height,
            },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::Grow { weight, child } => (
            ViewKind::Grow { weight },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::Aligned { alignment, child } => (
            ViewKind::Aligned { alignment },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::ZoomLod { min_scale, max_scale, detail, simplified } => {
            if !min_scale.is_finite() || !max_scale.is_finite() || min_scale < 0.0 || min_scale > max_scale {
                return Err(ViewBuildError::InvalidTree(
                    "ZoomLOD bounds must be finite, non-negative and min_scale <= max_scale".to_owned(),
                ));
            }
            let children = [detail, simplified].into_iter().enumerate()
                .map(|(slot, child)| build_node(*child, next_id, actions, &identity.child_slot(slot as u32)))
                .collect::<Result<Vec<_>, _>>()?;
            (ViewKind::ZoomLod { min_scale, max_scale }, children)
        }
        view => return Ok(Err(view)),
    };
    let _ = (id, next_id, actions, identity);
    Ok(Ok(result))
}
