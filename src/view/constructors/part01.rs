/// Semantic status tone for [`View::confirm_dialog`] (REQ-750).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DialogTone {
    Info,
    Warning,
    Destructive,
}

use super::*;

impl View {
    /// Creates a horizontal viewport with a stable identity for synchronized scrolling.
    pub fn horizontal_scroll_view_synced(
        width: u32,
        id: impl Into<String>,
        children: impl IntoIterator<Item = View>,
    ) -> Self {
        Self::HorizontalScrollViewSynced {
            width,
            id: id.into(),
            scroll_to: None,
            children: children.into_iter().collect(),
        }
    }

    /// Synchronizes scroll offsets for matching identified viewports below this view.
    pub fn sync_scroll(
        views: impl IntoIterator<Item = impl Into<String>>,
        proportional: bool,
        child: View,
    ) -> Self {
        Self::SyncScroll {
            views: views.into_iter().map(Into::into).collect(),
            proportional,
            child: Box::new(child),
        }
    }

    /// Creates a card with optional layout and hover-feedback overrides.
    /// The hover color accepts `#RRGGBB`; strength scales the fill, border,
    /// and shadow together so the feedback remains visually balanced.
    pub fn card_styled(
        children: impl IntoIterator<Item = View>,
        padding: Option<u32>,
        spacing: Option<u32>,
        hover_color: Option<String>,
        hover_strength: Option<f32>,
    ) -> Self {
        Self::card_hover_styled(
            children,
            padding,
            spacing,
            hover_color,
            hover_strength,
            None,
        )
    }

    /// Creates a card with layout, hover color, intensity, and scale overrides.
    /// Hover scale is limited to a subtle 0.8–1.2 range and leaves layout bounds
    /// untouched while the complete painted subtree animates around its center.
    pub fn card_hover_styled(
        children: impl IntoIterator<Item = View>,
        padding: Option<u32>,
        spacing: Option<u32>,
        hover_color: Option<String>,
        hover_strength: Option<f32>,
        hover_scale: Option<f32>,
    ) -> Self {
        Self::CardStyled {
            children: children.into_iter().collect(),
            padding,
            spacing,
            hover_color,
            hover_border_color: None,
            hover_duration_ms: None,
            hover_easing: None,
            hover_elevation: None,
            hover_strength,
            hover_scale,
            background_color: None,
            border_color: None,
            radius: None,
            corner_radii: None,
            border: None,
            border_width: None,
            corner_smoothing: None,
            shadows: None,
        }
    }

    /// Creates a card with an explicit hover outline color. The outline fades
    /// with the existing hover transition; keyboard focus keeps its theme ring.
    pub fn card_hover_border_styled(
        children: impl IntoIterator<Item = View>,
        hover_color: Option<String>,
        hover_border_color: Option<String>,
    ) -> Self {
        Self::CardStyled {
            children: children.into_iter().collect(),
            padding: None,
            spacing: None,
            hover_color,
            hover_border_color,
            hover_duration_ms: None,
            hover_easing: None,
            hover_elevation: None,
            hover_strength: None,
            hover_scale: None,
            background_color: None,
            border_color: None,
            radius: None,
            corner_radii: None,
            border: None,
            border_width: None,
            corner_smoothing: None,
            shadows: None,
        }
    }

    /// Creates a card whose complete contents gently scale while hovered.
    /// The scale is applied visually around the card center and does not
    /// change the space reserved by layout.
    pub fn card_hover_scaled(children: impl IntoIterator<Item = View>, hover_scale: f32) -> Self {
        Self::card_hover_styled(children, None, None, None, None, Some(hover_scale))
    }

    /// Creates a themed static panel: no hover highlight, glow, or rising
    /// shadow is painted regardless of inner focus or pointer position.
    /// Surface is the counterpart to `card`, which keeps the interactive
    /// hover affordance. Pass `None` for both hover parameters for a quiet
    /// surface; supply values to opt back into hover feedback.
    pub fn surface(
        children: impl IntoIterator<Item = View>,
        hover_color: Option<String>,
        hover_strength: Option<f32>,
    ) -> Self {
        let hover_strength = hover_strength.or(Some(0.0));
        Self::CardStyled {
            children: children.into_iter().collect(),
            padding: None,
            spacing: None,
            hover_color,
            hover_border_color: None,
            hover_duration_ms: None,
            hover_easing: None,
            hover_elevation: Some(0.0),
            hover_strength,
            hover_scale: None,
            background_color: None,
            border_color: None,
            radius: None,
            corner_radii: None,
            border: None,
            border_width: None,
            corner_smoothing: None,
            shadows: None,
        }
    }

    /// Declares that this subtree must persist as a fading ghost when the
    /// branch unmounts, even if the whole-app presence gate is off (REQ-357
    /// phase 2, per-node presence).
    pub fn animated_visibility(child: View) -> Self {
        Self::AnimatedVisibility {
            child: Box::new(child),
        }
    }

    /// REQ-386: opts this subtree into retained-scene reuse. The marker lowers
    /// to a real `ViewKind::Static` wrapper so the opt-in survives into the
    /// built tree rather than being a lowering no-op.
    pub fn static_subtree(child: View) -> Self {
        Self::Static {
            child: Box::new(child),
        }
    }

    /// Creates a surface with explicit colors and corner radius. Colors use `#RRGGBB`.
    /// Does not opt into hover treatment; combine with `card_styled` if you need hover.
    pub fn surface_styled(
        children: impl IntoIterator<Item = View>,
        background_color: Option<String>,
        border_color: Option<String>,
        radius: Option<f32>,
        border: Option<bool>,
    ) -> Self {
        Self::CardStyled {
            children: children.into_iter().collect(),
            padding: None,
            spacing: None,
            hover_color: None,
            hover_border_color: None,
            hover_easing: None,
            hover_elevation: Some(0.0),
            hover_strength: Some(0.0),
            hover_duration_ms: None,
            hover_scale: None,
            background_color,
            border_color,
            radius,
            corner_radii: None,
            border,
            border_width: None,
            corner_smoothing: None,
            shadows: None,
        }
    }

    /// REQ-441: a Surface with an explicit continuous-corner smoothing factor.
    /// `smoothing = 0.0` paints the ordinary circular corner; `0.6` (the pinned
    /// completion case) fills the corner into a superellipse-like G2 shape.
    /// Values outside `0.0..=1.0` are rejected by view validation.
    pub fn surface_smoothed(
        children: impl IntoIterator<Item = View>,
        background_color: Option<String>,
        border_color: Option<String>,
        radius: Option<f32>,
        smoothing: f32,
    ) -> Self {
        let mut view = Self::surface_styled(children, background_color, border_color, radius, None);
        if let Self::CardStyled {
            corner_smoothing, ..
        } = &mut view
        {
            *corner_smoothing = Some(smoothing);
        }
        view
    }

    /// REQ-441: an interactive Card with a continuous-corner smoothing factor.
    /// Keeps the `card_styled` hover contract while selecting the REQ-441
    /// corner path. `radius` is the ordinary circular corner radius.
    pub fn card_smoothed(
        children: impl IntoIterator<Item = View>,
        radius: Option<f32>,
        smoothing: f32,
    ) -> Self {
        let mut view = Self::card_styled(children, None, None, None, None);
        if let Self::CardStyled {
            radius: card_radius,
            corner_smoothing,
            ..
        } = &mut view
        {
            *card_radius = radius;
            *corner_smoothing = Some(smoothing);
        }
        view
    }

    /// REQ-449: a quiet Surface whose inside-border pixels carry an inset
    /// shadow. The shadow is painted after the surface fill and under children.
    pub fn surface_with_inner_shadow(
        children: impl IntoIterator<Item = View>,
        color: impl Into<String>,
        blur: f32,
        offset: [f32; 2],
    ) -> Self {
        let mut view = Self::surface(children, None, None);
        if let Self::CardStyled { shadows, .. } = &mut view {
            *shadows = Some(ShadowEffects {
                inner: Some(InnerShadowSpec::new(color, blur, offset)),
                soft: None,
            });
        }
        view
    }

    /// Reserves a layout-backed custom drawing surface for the host app.
    /// The host receives its bounds through `App::draw_canvas` while the
    /// ordinary `.ame` or Rust tree retains ownership of layout and stacking.
    pub fn canvas(id: impl Into<String>) -> Self {
        Self::Canvas(id.into())
    }

    /// Reserves a layout slot for a host-owned native view (WebView/GeckoView).
    pub fn native_surface(id: impl Into<String>) -> Self {
        Self::NativeSurface(id.into())
    }

    /// Makes a view a drag source. Once a pointer drag crosses the platform
    /// threshold, the named action receives the stable payload string.
    pub fn drag_source(
        action_id: impl Into<String>,
        payload: impl Into<String>,
        child: View,
    ) -> Self {
        Self::DragSource {
            action_id: action_id.into(),
            payload: payload.into(),
            child: Box::new(child),
        }
    }

    /// Alias for [`Self::drop_target_for`] used by docking and workspace
    /// layouts that carry explicit accept categories.
    pub fn drop_target_with_options(
        action_id: impl Into<String>,
        accepts: Vec<DropAccept>,
        preview: DropPreview,
        child: View,
    ) -> Self {
        Self::drop_target_for(action_id, accepts, preview, child)
    }

    /// Makes a view a drop target. Its action receives the active drag payload.
    pub fn drop_target(action_id: impl Into<String>, child: View) -> Self {
        Self::DropTarget {
            action_id: action_id.into(),
            accepts: Vec::new(),
            preview: DropPreview::default(),
            child: Box::new(child),
        }
    }

    /// Claims pinch/pan gestures for its subtree: over the surface, OS
    /// pinch/pan gestures write their deltas directly into the declared
    /// `Float` bindings (`pinch` += delta, `pan_x` += delta_x, `pan_y` +=
    /// delta_y) — no Rust host needed for canvas-free zoom/pan surfaces.
    /// At least one binding is required.
    pub fn gesture_surface(
        pinch: Option<String>,
        pan_x: Option<String>,
        pan_y: Option<String>,
        child: View,
    ) -> Self {
        Self::GestureSurface {
            pinch,
            pan_x,
            pan_y,
            child: Box::new(child),
        }
    }

    /// Alias: claims both pan axes — the usual shape for pan surfaces.
    pub fn pan_surface(pan_x: impl Into<String>, pan_y: impl Into<String>, child: View) -> Self {
        Self::gesture_surface(None, Some(pan_x.into()), Some(pan_y.into()), child)
    }

    /// Alias: claims pinch only — the usual shape for a zoomable surface.
    pub fn pinch_surface(zoom: impl Into<String>, child: View) -> Self {
        Self::gesture_surface(Some(zoom.into()), None, None, child)
    }

    /// Mount a unified frosted-glass surface: a real backdrop capture/blur,
    /// the theme-resolved translucent fill, a specular border and a top
    /// highlight. `FrostedSpec` was previously pure-only; this mounts it on
    /// the same primitives the renderer already knows how to draw.
    pub fn frosted(
        spec: crate::frosted_panel::FrostedSpec,
        theme: crate::frosted_panel::FrostedTheme,
        child: View,
    ) -> Self {
        use crate::frosted_panel::FrostedTheme;
        use crate::view::{InnerShadowSpec, ShadowEffects, SoftShadowSpec};
        let resolved = spec.resolve(theme);
        let css = |c: crate::frosted_panel::Rgba| -> String {
            let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            format!(
                "#{:02x}{:02x}{:02x}{:02x}",
                byte(c.r),
                byte(c.g),
                byte(c.b),
                byte(c.a)
            )
        };
        let has_border = resolved.border.width > 0.0;
        let mut children = Vec::new();
        if resolved.highlight.strength > 0.0 {
            let highlight = crate::frosted_panel::Rgba::new(
                resolved.highlight.color.r,
                resolved.highlight.color.g,
                resolved.highlight.color.b,
                resolved.highlight.strength * 0.22,
            );
            children.push(
                View::CardStyled {
                    children: Vec::new(),
                    padding: Some(0),
                    spacing: Some(0),
                    hover_color: None,
                    hover_border_color: None,
                    hover_duration_ms: None,
                    hover_easing: None,
                    hover_elevation: None,
                    hover_strength: None,
                    hover_scale: None,
                    background_color: Some(css(highlight)),
                    border_color: None,
                    radius: Some(0.0),
                    corner_radii: None,
                    border: Some(false),
                    border_width: None,
                    corner_smoothing: None,
                    shadows: None,
                }
                .frame(None, Some(1))
                .offset(0, 1),
            );
        }
        children.push(child);
        let shell = View::CardStyled {
            children,
            padding: Some(0),
            spacing: Some(0),
            hover_color: None,
            hover_border_color: None,
            hover_duration_ms: None,
            hover_easing: None,
            hover_elevation: Some(0.0),
            hover_strength: Some(0.0),
            hover_scale: None,
            background_color: Some(css(resolved.fill)),
            border_color: has_border.then(|| css(resolved.border.color)),
            radius: Some(resolved.radius),
            corner_radii: None,
            border: Some(has_border),
            border_width: None,
            corner_smoothing: None,
            shadows: (theme != FrostedTheme::HighContrast).then(|| ShadowEffects {
                inner: Some(InnerShadowSpec::new("#ffffff1f", 8.0, [0.0, -2.0])),
                soft: Some(SoftShadowSpec::new([0.0, 14.0], 24.0, 96, 54.0, 48)),
            }),
        };
        View::backdrop_blur((resolved.blur.round() as u32).clamp(1, 128), shell)
    }

    /// Frosted panel marker: the renderer blurs the scene painted behind
    /// this panel (radius in logical pixels at 1x, `1..=128`) and paints
    /// the blurred content clipped to this subtree's bounds before children.
    /// `radius` values outside `1..=128` are clamped at lower time.
    pub fn backdrop_blur(radius: u32, child: View) -> Self {
        Self::BackdropBlur {
            radius,
            child: Box::new(child),
        }
    }

    /// Makes a drop target that only accepts the listed payload categories and
    /// shows `preview` while a compatible drag hovers over it. An empty
    /// `accepts` list accepts everything.
    pub fn drop_target_for(
        action_id: impl Into<String>,
        accepts: impl IntoIterator<Item = DropAccept>,
        preview: DropPreview,
        child: View,
    ) -> Self {
        Self::DropTarget {
            action_id: action_id.into(),
            accepts: accepts.into_iter().collect(),
            preview,
            child: Box::new(child),
        }
    }

    /// Adds a native-feeling, keyboard-dismissible context menu to a view.
    /// Each item's action ID is delivered through `AmeEvent::ActionInvoked`.
    pub fn context_menu(child: impl Into<View>, items: Vec<ContextMenuItem>) -> Self {
        Self::ContextMenu {
            items,
            child: Box::new(child.into()),
        }
    }

    /// Lays out children in rows, wrapping them when the available width is full.
    pub fn wrap(item_spacing: u32, line_spacing: u32, children: Vec<View>) -> Self {
        Self::Wrap {
            item_spacing,
            line_spacing,
            children,
        }
    }

    /// Builds a standard confirmation dialog with a status icon, bold title,
    /// description, horizontal divider, and left/right separated footer actions
    /// (REQ-750).
    #[allow(clippy::too_many_arguments)]
    pub fn confirm_dialog(
        tone: DialogTone,
        title: impl Into<String>,
        description: impl Into<String>,
        cancel_label: impl Into<String>,
        cancel_action: impl Into<String>,
        confirm_label: impl Into<String>,
        confirm_action: impl Into<String>,
        secondary_action: Option<(String, String)>,
    ) -> Self {
        use crate::view::{
            ButtonView, Divider, ImageFit, ShadowEffects, SoftShadowSpec, TextRole, TextWeight,
        };
        let (icon_name, icon_color, is_destructive) = match tone {
            DialogTone::Info => ("info", "#60A5FA", false),
            DialogTone::Warning => ("warning", "#FBBF24", false),
            DialogTone::Destructive => ("trash", "#F87171", true),
        };
        let mut footer_children = Vec::new();
        if let Some((sec_label, sec_action)) = secondary_action {
            footer_children.push(View::Button(
                ButtonView::new(sec_label)
                    .action_id(sec_action)
                    .destructive(),
            ));
        }
        footer_children.push(View::Spacer);
        footer_children.push(View::Button(
            ButtonView::new(cancel_label.into())
                .action_id(cancel_action.into())
                .secondary(),
        ));
        let confirm_btn = ButtonView::new(confirm_label.into()).action_id(confirm_action.into());
        footer_children.push(View::Button(if is_destructive {
            confirm_btn.destructive()
        } else {
            confirm_btn.primary()
        }));
        let mut header_children = Vec::new();
        if let Ok(svg_source) = crate::icons::svg_with_color(icon_name, 20, icon_color) {
            header_children.push(View::Svg {
                source: svg_source,
                width: 20,
                height: 20,
                fit: ImageFit::Contain,
                primary: None,
                secondary: None,
            });
        }
        header_children.push(View::TextWeighted {
            text: title.into(),
            size: 16,
            role: TextRole::Title,
            weight: TextWeight::Bold,
            line_height: None,
            decoration: None,
            text_overflow: None,
            max_lines: Some(1),
            color: None,
        });
        let body = View::VStack(vec![
            View::HStack(header_children),
            View::Caption(description.into()),
            Divider(),
            View::HStack(footer_children),
        ]);
        View::CardStyled {
            children: vec![body],
            padding: Some(20),
            spacing: Some(14),
            hover_color: None,
            hover_border_color: None,
            hover_duration_ms: None,
            hover_easing: None,
            hover_elevation: Some(0.0),
            hover_strength: Some(0.0),
            hover_scale: None,
            background_color: None,
            border_color: None,
            radius: Some(14.0),
            corner_radii: None,
            border: Some(true),
            border_width: None,
            corner_smoothing: Some(0.6),
            shadows: Some(ShadowEffects {
                soft: Some(SoftShadowSpec::new([0.0, 8.0], 24.0, 96, 48.0, 48)),
                inner: None,
            }),
        }
    }

    /// Makes an arbitrary row or compound view respond to multi-selection.
    pub fn selection_item(
        child: impl Into<View>,
        group: impl Into<String>,
        key: impl Into<String>,
        action_id: impl Into<String>,
        selected: bool,
    ) -> Self {
        Self::SelectionItem {
            group: group.into(),
            key: key.into(),
            action_id: action_id.into(),
            selected,
            child: Box::new(child.into()),
        }
    }
}

#[cfg(test)]
mod frosted_mount_tests {
    use super::*;
    use crate::frosted_panel::{FrostedSpec, FrostedTheme};

    #[test]
    fn frosted_spec_mounts_a_real_blur_shell() {
        let view = View::frosted(
            FrostedSpec::new(36.0, 0.58, 28.0, 1.0, 0.55),
            FrostedTheme::Dark,
            View::Card(Vec::new()),
        );
        let View::BackdropBlur { radius, child } = view else {
            panic!("frosted surface must mount a backdrop blur");
        };
        assert_eq!(radius, 36);
        let View::CardStyled {
            background_color,
            border,
            radius: card_radius,
            shadows,
            ..
        } = *child
        else {
            panic!("frosted shell must be a styled card");
        };
        assert!(background_color.is_some());
        assert_eq!(border, Some(true));
        assert_eq!(card_radius, Some(28.0));
        assert!(shadows.is_some());
    }

    #[test]
    fn confirm_dialog_builds_header_divider_and_separated_footer() {
        let dialog = View::confirm_dialog(
            DialogTone::Warning,
            "未保存の変更があります",
            "終了前に保存するか変更を破棄してください。",
            "キャンセル",
            "cancel",
            "保存して終了",
            "save_and_quit",
            Some(("保存せずに終了".to_owned(), "discard_and_quit".to_owned())),
        );
        let View::CardStyled {
            children,
            padding,
            radius,
            border,
            shadows,
            ..
        } = dialog
        else {
            panic!("confirm_dialog must return CardStyled");
        };
        assert_eq!(padding, Some(20));
        assert_eq!(radius, Some(14.0));
        assert_eq!(border, Some(true));
        assert!(shadows.is_some());
        let View::VStack(rows) = &children[0] else {
            panic!("dialog body must be VStack");
        };
        assert_eq!(rows.len(), 4);
        assert!(matches!(
            rows[2],
            View::Frame {
                height: Some(1),
                ..
            }
        ));
        let View::HStack(footer) = &rows[3] else {
            panic!("dialog footer must be HStack");
        };
        assert_eq!(footer.len(), 4);
        assert!(matches!(footer[1], View::Spacer));
    }
}
