use super::super::*;
use super::build_node;

pub(super) fn try_build_wrapper(
    view: View,
    id: ViewId,
    next_id: &mut u64,
    actions: &mut ActionRegistry,
    identity: &NodePath,
) -> Result<Result<(ViewKind, Vec<ViewNode>), View>, ViewBuildError> {
    let built = match view {
        View::DragSource {
            action_id,
            payload,
            child,
        } => {
            if action_id.is_empty() || payload.len() > 4096 {
                return Err(ViewBuildError::InvalidTree(
                    "drag source needs a non-empty action ID and payload up to 4096 bytes"
                        .to_owned(),
                ));
            }
            (
                ViewKind::DragSource { action_id, payload },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::DropTarget {
            action_id,
            accepts,
            preview,
            child,
        } => {
            if action_id.is_empty() {
                return Err(ViewBuildError::InvalidTree(
                    "drop target action ID must not be empty".to_owned(),
                ));
            }
            (
                ViewKind::DropTarget {
                    action_id,
                    accepts,
                    preview,
                },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::BackdropBlur { radius, child } => {
            let radius = radius.clamp(1, 128);
            (
                ViewKind::BackdropBlur { radius },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::PaintEffect { spec, child } => {
            spec.validate().map_err(ViewBuildError::InvalidTree)?;
            (
                ViewKind::PaintEffect { spec },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Lottie { spec, child } => {
            spec.validate().map_err(ViewBuildError::InvalidTree)?;
            (
                ViewKind::Lottie { spec },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::LevelMeter { spec, child } => {
            spec.validate().map_err(ViewBuildError::InvalidTree)?;
            (
                ViewKind::LevelMeter { spec },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::GestureSurface {
            pinch,
            pan_x,
            pan_y,
            child,
        } => {
            if pinch.is_none() && pan_x.is_none() && pan_y.is_none() {
                return Err(ViewBuildError::InvalidTree(
                    "gesture surface requires at least one binding (pinch, pan_x or pan_y)"
                        .to_owned(),
                ));
            }
            if pinch
                .iter()
                .chain(pan_x.iter())
                .chain(pan_y.iter())
                .any(|name| name.trim().is_empty())
            {
                return Err(ViewBuildError::InvalidTree(
                    "gesture surface binding names must not be empty".to_owned(),
                ));
            }
            (
                ViewKind::GestureSurface {
                    pinch,
                    pan_x,
                    pan_y,
                },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::ContextMenu { items, child } => (
            ViewKind::ContextMenu {
                items: std::sync::Arc::new(items),
            },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::SelectionItem {
            group,
            key,
            action_id,
            selected,
            child,
        } => {
            if group.is_empty()
                || group.chars().count() > 128
                || key.is_empty()
                || key.chars().count() > 1024
                || action_id.is_empty()
            {
                return Err(ViewBuildError::InvalidTree(
                    "selection item requires a valid group, key, and action ID".to_owned(),
                ));
            }
            (
                ViewKind::SelectionItem {
                    group,
                    key,
                    action_id,
                    selected,
                },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::SplitPane {
            axis,
            ratio,
            animation,
            action_id,
            mut on_change,
            first,
            second,
        } => {
            if !ratio.is_finite() || !(0.05..=0.95).contains(&ratio) {
                return Err(ViewBuildError::InvalidTree(
                    "split pane ratio must be finite and between 0.05 and 0.95".to_owned(),
                ));
            }
            if action_id.as_ref().is_some_and(String::is_empty) {
                return Err(ViewBuildError::InvalidTree(
                    "split pane action ID must not be empty".to_owned(),
                ));
            }
            if let Some(action) = on_change.take() {
                actions.split_pane_changes.insert(id, action);
            }
            let children = vec![
                build_node(*first, next_id, actions, &identity.child_slot(0))?,
                build_node(*second, next_id, actions, &identity.child_slot(1))?,
            ];
            (
                ViewKind::SplitPane {
                    axis,
                    ratio,
                    animation,
                    action_id,
                },
                children,
            )
        }
        View::Opacity {
            opacity,
            animation,
            child,
        } => {
            if !opacity.is_finite() || !(0.0..=1.0).contains(&opacity) {
                return Err(ViewBuildError::InvalidTree(
                    "opacity must be finite and between 0 and 1".to_owned(),
                ));
            }
            (
                ViewKind::Opacity { opacity, animation },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::KeepAlive { selected, children } => {
            if children.is_empty() {
                return Err(ViewBuildError::InvalidTree(
                    "keep-alive container requires at least one child".to_owned(),
                ));
            }
            if (selected as usize) >= children.len() {
                return Err(ViewBuildError::InvalidTree(format!(
                    "keep-alive selected index {selected} out of range ({} children)",
                    children.len()
                )));
            }
            (
                ViewKind::KeepAlive { selected },
                children
                    .into_iter()
                    .enumerate()
                    .map(|(slot, child)| {
                        build_node(child, next_id, actions, &identity.child_slot(slot as u32))
                    })
                    .collect::<Result<Vec<_>, _>>()?,
            )
        }
        View::Cursor { name, child } => {
            if name.is_empty()
                || name.chars().count() > 64
                || !name
                    .chars()
                    .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
            {
                return Err(ViewBuildError::InvalidTree(
                    "cursor name must be 1-64 chars of [a-zA-Z0-9_-]".to_owned(),
                ));
            }
            (
                ViewKind::Cursor { name },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Tooltip {
            text,
            shortcut,
            delay_ms,
            child,
        } => (
            ViewKind::Tooltip {
                text,
                shortcut,
                delay_ms,
            },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::Offset { x, y, child } => (
            ViewKind::Offset { x, y },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::HoverAction {
            enter_action_id,
            exit_action_id,
            exit_delay_ms,
            hover_group_id,
            child,
        } => (
            ViewKind::HoverAction {
                enter_action_id,
                exit_action_id,
                exit_delay_ms,
                hover_group_id,
            },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::Material { spec, child } => {
            if !spec.is_valid() {
                return Err(ViewBuildError::InvalidTree(
                    "material parameters are outside the supported ranges".to_owned(),
                ));
            }
            if !spec.is_render_supported() {
                return Err(ViewBuildError::InvalidTree(
                    "material requests effects the renderer does not implement yet".to_owned(),
                ));
            }
            (
                ViewKind::Material { spec },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::PointerLighting { enabled, child } => (
            ViewKind::PointerLighting { enabled },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::Shimmer { duration_ms, child } => (
            ViewKind::Shimmer { duration_ms },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::Liquid { child } => (
            ViewKind::Liquid {},
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::MotionBlur { spread, child } => (
            ViewKind::MotionBlur { spread },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::PageCurl { peel_deg, child } => {
            if !peel_deg.is_finite() || !(0.0..=80.0).contains(&peel_deg) {
                return Err(ViewBuildError::InvalidTree(
                    "page curl peel_deg must be in [0, 80]".to_owned(),
                ));
            }
            (
                ViewKind::PageCurl { peel_deg },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Chain {
            frequency_hz,
            child,
        } => {
            if !frequency_hz.is_finite() || !(0.1..=8.0).contains(&frequency_hz) {
                return Err(ViewBuildError::InvalidTree(
                    "chain frequency must be finite and in [0.1, 8] Hz".to_owned(),
                ));
            }
            (
                ViewKind::Chain { frequency_hz },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Skeleton {
            width,
            height,
            radius,
        } => (
            ViewKind::Skeleton {
                width,
                height,
                radius,
            },
            Vec::new(),
        ),
        other => return Ok(Err(other)),
    };
    Ok(Ok(built))
}
