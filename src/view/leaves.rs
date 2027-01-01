use super::{builder::build_node, *};

#[path = "leaves/editors.rs"]
mod editors;
#[path = "leaves/inputs.rs"]
mod inputs;

pub(super) fn build_leaves(
    view: View,
    id: ViewId,
    next_id: &mut u64,
    actions: &mut ActionRegistry,
    identity: &NodePath,
) -> Result<(ViewKind, Vec<ViewNode>), ViewBuildError> {
    let view = match editors::try_build_editor_leaf(view, id, actions)? {
        Ok(built) => return Ok(built),
        Err(view) => view,
    };
    let view = match inputs::try_build_input_leaf(view, id, next_id, actions, identity)? {
        Ok(built) => return Ok(built),
        Err(view) => view,
    };
    Ok(match view {
        View::Scale {
            factor,
            animation,
            child,
        } => {
            if !factor.is_finite() || !(0.01..=100.0).contains(&factor) {
                return Err(ViewBuildError::InvalidTree(
                    "scale factor must be finite and between 0.01 and 100".to_owned(),
                ));
            }
            (
                ViewKind::Scale { factor, animation },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::BottomSheetPanel {
            dismiss_action,
            child,
        } => (
            ViewKind::BottomSheetPanel {
                dismiss_action_id: dismiss_action,
            },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::AutoHide { child } => (
            ViewKind::AutoHide,
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::Spin { duration_ms, child } => {
            if !(100..=60_000).contains(&duration_ms) {
                return Err(ViewBuildError::InvalidTree(
                    "spin duration_ms must be between 100 and 60000".to_owned(),
                ));
            }
            (
                ViewKind::Spin { duration_ms },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Magnify {
            max_scale,
            radius,
            child,
        } => {
            if !max_scale.is_finite() || !(1.0..=8.0).contains(&max_scale) {
                return Err(ViewBuildError::InvalidTree(
                    "magnify max_scale must be finite and between 1.0 and 8.0".to_owned(),
                ));
            }
            if !radius.is_finite() || radius <= 0.0 || radius > 32_768.0 {
                return Err(ViewBuildError::InvalidTree(
                    "magnify radius must be finite and in (0, 32768]".to_owned(),
                ));
            }
            (
                ViewKind::Magnify { max_scale, radius },
                vec![build_node(
                    *child,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Padding { insets, child } => (
            ViewKind::Padding { insets },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::MaxWidth { width, child } => (
            ViewKind::MaxWidth { width },
            vec![build_node(
                *child,
                next_id,
                actions,
                &identity.child_slot(0),
            )?],
        ),
        View::LayoutLimits {
            min_width,
            max_width,
            min_height,
            max_height,
            child,
        } => (
            ViewKind::LayoutLimits {
                min_width,
                max_width,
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
        View::ForEach(children) => {
            // REQ-500: reject hostile expansions before node/ID allocation.
            if children.len() > crate::cap_policy::MAX_FOR_ENTRIES {
                return Err(ViewBuildError::InvalidTree(
                    crate::cap_policy::for_each_limit_message(children.len()),
                ));
            }
            let mut seen = HashSet::new();
            let mut nodes = Vec::with_capacity(children.len());
            for (key, child) in children {
                const MAX_SAFE_JSON_INTEGER: u64 = 9_007_199_254_740_991;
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
            (ViewKind::ForEach, nodes)
        }
        View::If {
            condition,
            then_view,
            else_view,
        } => {
            let (branch, active_view) = if condition {
                (ConditionalBranch::Then, Some(*then_view))
            } else {
                (ConditionalBranch::Else, else_view.map(|view| *view))
            };
            let children = active_view
                .map(|child| {
                    build_node(child, next_id, actions, &identity.branch(branch))
                        .map(|node| vec![node])
                })
                .transpose()?
                .unwrap_or_default();
            (ViewKind::Conditional { branch }, children)
        }
        View::Text(text) => (ViewKind::Text(text), Vec::new()),
        View::SelectableText(text) => (ViewKind::SelectableText(text), Vec::new()),
        View::Markdown(spans) => (ViewKind::Markdown { spans }, Vec::new()),
        View::Canvas(canvas_id) => {
            if canvas_id.trim().is_empty() || canvas_id.chars().count() > 128 {
                return Err(ViewBuildError::InvalidTree(
                    "canvas ID must contain 1–128 characters".to_owned(),
                ));
            }
            (ViewKind::Canvas { canvas_id }, Vec::new())
        }
        View::NativeSurface(surface_id) => {
            if surface_id.trim().is_empty() || surface_id.chars().count() > 128 {
                return Err(ViewBuildError::InvalidTree(
                    "native surface ID must contain 1–128 characters".to_owned(),
                ));
            }
            (ViewKind::NativeSurface { surface_id }, Vec::new())
        }
        View::Title(text) => (ViewKind::Title(text), Vec::new()),
        View::Caption(text) => (ViewKind::Caption(text), Vec::new()),
        View::TextSized {
            text,
            size,
            role,
            line_height,
            decoration,
            text_overflow,
            max_lines,
            color,
        } => (
            ViewKind::TextSized {
                text,
                size,
                role,
                line_height,
                decoration,
                text_overflow,
                max_lines,
                color,
            },
            Vec::new(),
        ),
        View::TextWeighted {
            text,
            size,
            role,
            weight,
            line_height,
            decoration,
            text_overflow,
            max_lines,
            color,
        } => (
            ViewKind::TextWeighted {
                text,
                size,
                role,
                weight,
                line_height,
                decoration,
                text_overflow,
                max_lines,
                color,
            },
            Vec::new(),
        ),
        View::ProgressBar(value) => (ViewKind::ProgressBar { value }, Vec::new()),
        View::Pagination(pagination) => {
            if pagination.page < 1 || pagination.page > pagination.total_pages.max(1) {
                return Err(ViewBuildError::InvalidTree(format!(
                    "pagination page {} must be within 1..={}",
                    pagination.page,
                    pagination.total_pages.max(1)
                )));
            }
            (
                ViewKind::Pagination {
                    page: pagination.page,
                    total_pages: pagination.total_pages,
                    action_id: pagination.action_id,
                },
                Vec::new(),
            )
        }
        View::Accordion(accordion) => {
            if accordion.header.trim().is_empty() || accordion.header.chars().count() > 256 {
                return Err(ViewBuildError::InvalidTree(
                    "accordion header must contain 1–256 characters".to_owned(),
                ));
            }
            (
                ViewKind::Accordion {
                    header: accordion.header,
                    expanded: accordion.expanded,
                },
                vec![build_node(
                    *accordion.body,
                    next_id,
                    actions,
                    &identity.child_slot(0),
                )?],
            )
        }
        View::Knob(knob) => super::constructors::lower_knob(knob)?,
        View::PieMenu(menu) => super::constructors::lower_pie_menu(menu)?,
        View::Badge(badge) => {
            if badge.text.trim().is_empty() || badge.text.chars().count() > 128 {
                return Err(ViewBuildError::InvalidTree(
                    "badge text must contain 1–128 characters".to_owned(),
                ));
            }
            (
                ViewKind::Badge {
                    text: badge.text,
                    tone: badge.tone,
                },
                Vec::new(),
            )
        }
        View::Diff(diff) => {
            if diff.rows.len() > 20_000 {
                return Err(ViewBuildError::InvalidTree(
                    "diffs must contain at most 20000 rows".to_owned(),
                ));
            }
            (
                ViewKind::Diff {
                    rows: diff.rows,
                    mode: diff.mode,
                },
                Vec::new(),
            )
        }
        View::Svg {
            source,
            width,
            height,
            fit,
            primary,
            secondary,
        } => {
            if width == 0 || height == 0 || width > 4096 || height > 4096 {
                return Err(ViewBuildError::InvalidSvgSize { width, height });
            }
            (
                ViewKind::Svg {
                    source,
                    width,
                    height,
                    fit,
                    primary,
                    secondary,
                },
                Vec::new(),
            )
        }
        View::Image {
            source,
            width,
            height,
            fit,
            corner_radius,
            tint,
        } => {
            if width > 4096 || height > 4096 {
                return Err(ViewBuildError::InvalidImageSize { width, height });
            }
            (
                ViewKind::Image {
                    source,
                    width,
                    height,
                    fit,
                    corner_radius,
                    tint,
                },
                Vec::new(),
            )
        }
        View::AssetImage {
            asset_id,
            revision,
            width,
            height,
            fit,
        } => {
            if asset_id.is_empty()
                || asset_id.chars().count() > 1024
                || revision > 9_007_199_254_740_991
                || width == 0
                || height == 0
                || width > 4096
                || height > 4096
            {
                return Err(ViewBuildError::InvalidTree(
                    "asset image ID or dimensions are outside the supported range".to_owned(),
                ));
            }
            (
                ViewKind::AssetImage {
                    asset_id,
                    revision,
                    width,
                    height,
                    fit,
                },
                Vec::new(),
            )
        }
        _ => {
            return Err(ViewBuildError::InvalidTree(
                "layout container was not handled before leaf construction".to_owned(),
            ));
        }
    })
}
