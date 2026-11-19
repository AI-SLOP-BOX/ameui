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
            border: None,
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
            border: None,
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
            border: None,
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
            border,
        }
    }

    /// Reserves a layout-backed custom drawing surface for the host app.
    /// The host receives its bounds through `App::draw_canvas` while the
    /// ordinary `.ame` or Rust tree retains ownership of layout and stacking.
    pub fn canvas(id: impl Into<String>) -> Self {
        Self::Canvas(id.into())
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

    /// Builds a full-width navigation row with a reserved icon slot, label,
    /// and the shared selected-row treatment. Keeping the icon inside its own
    /// frame and padding the content prevents it from colliding with the
    /// selection rail at the row's leading edge.
    pub fn navigation_item(
        label: impl ToString,
        icon: impl Into<View>,
        width: u32,
        selected: bool,
        group: impl Into<String>,
        key: impl Into<String>,
        action_id: impl Into<String>,
    ) -> Self {
        let icon = View::Frame {
            width: Some(20),
            height: Some(20),
            animation: None,
            child: Box::new(icon.into()),
        };
        let label_role = if selected {
            TextRole::Accent
        } else {
            TextRole::Body
        };
        let label = View::Grow {
            weight: 1,
            child: Box::new(View::TextSized {
                text: label.to_string(),
                size: 15,
                role: label_role,
                line_height: None,
            }),
        };
        let content = View::Stack {
            axis: StackAxis::Horizontal,
            spacing: 12,
            children: vec![icon, label],
        }
        .padding_insets(EdgeInsets {
            top: 0,
            right: 14,
            bottom: 0,
            left: 16,
        });
        let row = View::Frame {
            width: Some(width),
            height: Some(44),
            animation: None,
            child: Box::new(content),
        };
        Self::selection_item(row, group, key, action_id, selected)
    }

    /// Builds a backup-history or saved-search ledger pane around composed
    /// children. Paints an accent-band header (`Backup` = warm slate, `SavedSearch`
    /// = dim graphite) with a `PRE-RESTORE SAFETY` / `SAVED SEARCHES` caption
    /// on the left and the `title` on the right; rows come from the children.
    pub fn ledger(
        kind: crate::view::LedgerKind,
        title: impl Into<String>,
        children: impl IntoIterator<Item = View>,
    ) -> Self {
        Self::Ledger {
            kind,
            title: title.into(),
            children: children.into_iter().collect(),
        }
    }

    /// Creates an invisible hit area around a child subtree, giving it a
    /// screen-reader name and a press action without painting any material of
    /// its own. Use for icon-only controls that fill their region silently
    /// (e.g. collapsed navigation icons, invisible large tap targets).
    pub fn accessible_hit_area(
        child: impl Into<View>,
        role: AccessibilityRole,
        name: impl Into<String>,
        action_id: impl Into<String>,
    ) -> Self {
        Self::AccessibleHitArea {
            child: Box::new(child.into()),
            role,
            name: name.into(),
            action_id: Some(action_id.into()),
        }
    }

    /// Adds language-neutral screen-reader semantics to a view without changing
    /// its visual layout or event identity.
    pub fn accessible(
        child: impl Into<View>,
        role: AccessibilityRole,
        name: impl Into<String>,
    ) -> Self {
        Self::Accessible {
            child: Box::new(child.into()),
            properties: AccessibilityProperties {
                role: Some(role),
                name: Some(name.into()),
                description: None,
                live: None,
                reading_order: None,
            },
        }
    }

    /// Declares the explicit reading-order slot for assistive-technology
    /// traversal. Lower numbers are announced first; nodes without an order
    /// keep document order among themselves after the ordered group.
    pub fn with_reading_order(mut self, order: u32) -> Self {
        if let Self::Accessible { properties, .. } = &mut self {
            properties.reading_order = Some(order);
            self
        } else {
            Self::Accessible {
                child: Box::new(self),
                properties: AccessibilityProperties {
                    reading_order: Some(order),
                    ..Default::default()
                },
            }
        }
    }

    /// Declares the live-region level for dynamic status text so screen
    /// readers announce changes without relying on role defaults.
    pub fn with_live(mut self, live: AccessibilityLive) -> Self {
        if let Self::Accessible { properties, .. } = &mut self {
            properties.live = Some(live);
            self
        } else {
            Self::Accessible {
                child: Box::new(self),
                properties: AccessibilityProperties {
                    role: None,
                    name: None,
                    description: None,
                    live: Some(live),
                    reading_order: None,
                },
            }
        }
    }

    /// Adds a longer screen-reader description to a view.
    pub fn with_accessibility_description(mut self, description: impl Into<String>) -> Self {
        if let Self::Accessible { properties, .. } = &mut self {
            properties.description = Some(description.into());
            self
        } else {
            Self::Accessible {
                child: Box::new(self),
                properties: AccessibilityProperties {
                    role: None,
                    name: None,
                    description: Some(description.into()),
                    live: None,
                    reading_order: None,
                },
            }
        }
    }
    /// Places a modal-style foreground over a full-size base view. The
    /// foreground is wrapped in an auto-height scroll region capped at 88% of
    /// the viewport, with equal grow spacers so short dialogs center while
    /// long dialogs stay scrollable from the top.
    pub fn overlay(base: impl Into<View>, foreground: impl Into<View>) -> Self {
        Self::Overlay {
            base: Box::new(base.into()),
            foreground: Box::new(View::Center(vec![View::ScrollView {
                height: OVERLAY_AUTO_SCROLL_HEIGHT,
                follow_bottom: false,
                scroll_to: None,
                children: vec![
                    View::Grow {
                        weight: 1,
                        child: Box::new(View::Spacer),
                    },
                    foreground.into(),
                    View::Grow {
                        weight: 1,
                        child: Box::new(View::Spacer),
                    },
                ],
            }])),
            dismiss_action_id: None,
        }
    }

    /// Creates a modal overlay whose backdrop and Escape key invoke a named action.
    pub fn overlay_with_dismissal(
        base: impl Into<View>,
        foreground: impl Into<View>,
        action_id: impl Into<String>,
    ) -> Self {
        Self::Overlay {
            base: Box::new(base.into()),
            foreground: Box::new(View::Center(vec![View::ScrollView {
                height: OVERLAY_AUTO_SCROLL_HEIGHT,
                follow_bottom: false,
                scroll_to: None,
                children: vec![
                    View::Grow {
                        weight: 1,
                        child: Box::new(View::Spacer),
                    },
                    foreground.into(),
                    View::Grow {
                        weight: 1,
                        child: Box::new(View::Spacer),
                    },
                ],
            }])),
            dismiss_action_id: Some(action_id.into()),
        }
    }

    /// Embed another frontend's validated tree as a subtree in a Rust view.
    pub fn embedded_tree(tree: ViewTree) -> Self {
        Self::EmbeddedTree(tree)
    }

    #[doc(hidden)]
    pub fn frame_content(mut children: Vec<View>) -> View {
        match children.len() {
            1 => children.pop().unwrap_or(View::VStack(Vec::new())),
            _ => View::VStack(children),
        }
    }

    pub(crate) fn with_dependencies(self, dependencies: Vec<StateId>) -> Self {
        if dependencies.is_empty() {
            self
        } else {
            Self::Tracked {
                view: Box::new(self),
                dependencies,
            }
        }
    }

    /// Applies opacity to a subtree. Use [`OpacityView::animate`] to animate
    /// target changes instead of switching opacity immediately.
    pub fn opacity(self, opacity: f32) -> OpacityView {
        OpacityView::new(opacity, self)
    }

    /// Sweeps a translucent diagonal highlight across the subtree
    /// continuously. Intended for skeleton/loading placeholders; the effect
    /// is paint-only and layout-preserving.
    pub fn shimmer(self) -> Self {
        Self::Shimmer {
            duration_ms: 1_800,
            child: Box::new(self),
        }
    }

    /// Heat-haze displacement on the subtree: slow sinusoidal skew like heat rising.
    pub fn haze(self) -> Self {
        Self::Haze {
            amplitude_rad: 0.055,
            frequency_hz: 0.35,
            child: Box::new(self),
        }
    }

    /// Pulsing halo behind the subtree — a “glow breathing” emphasis wrapper.
    pub fn glow(self) -> Self {
        Self::Glow {
            child: Box::new(self),
        }
    }

    /// Oscillating drop shadow plus a subtle vertical lift — the floating-card effect.
    pub fn float(self) -> Self {
        Self::Float {
            amplitude: 1.0,
            child: Box::new(self),
        }
    }

    /// Tilt the subtree toward the pointer — a print-emulated 3D card feel.
    pub fn tilt(self) -> Self {
        Self::Tilt {
            amplitude_rad: 0.075,
            child: Box::new(self),
        }
    }

    /// Orbits the children collectively around the wrapper center — a ferris wheel
    /// of content.
    pub fn orbit(self) -> Self {
        Self::Orbit {
            revolutions_per_second: 0.35,
            child: Box::new(self),
        }
    }

    /// Children fly out from the wrapper center toward their layout slots on mount.
    pub fn radiate(self) -> Self {
        Self::Radiate {
            duration_ms: 750,
            child: Box::new(self),
        }
    }

    /// Character-by-character reveal with a blinking caret — typewriter feel.
    pub fn typewriter(self) -> Self {
        Self::Typewriter {
            chars_per_second: 45.0,
            child: Box::new(self),
        }
    }

    /// Reveals the subtree left to right, like a curtain being drawn.
    /// Ideal for text pop-ins and staggered entrances.
    pub fn reveal(self) -> Self {
        Self::Reveal {
            duration_ms: 900,
            child: Box::new(self),
        }
    }

    /// Left-to-right reveal with an explicit duration.
    pub fn reveal_with(self, duration_ms: u32) -> Self {
        Self::Reveal {
            duration_ms,
            child: Box::new(self),
        }
    }

    /// Sweeps a bright band along the rounded border of the subtree
    /// continuously. Clockwise perimeter chase.
    pub fn border_tracer(self) -> Self {
        Self::BorderTracer {
            speed: 0.6,
            child: Box::new(self),
        }
    }

    /// Swings the subtree around its top edge with damped sinusoidal motion,
    /// settling at rest like a hanging pendulum.
    pub fn pendulum(self) -> Self {
        Self::Pendulum {
            frequency_hz: 1.1,
            amplitude_rad: 0.28,
            damping_seconds: 2.4,
            child: Box::new(self),
        }
    }

    /// Renders an organic liquid surface behind the subtree. The surface
    /// slowly breathes against the panel with drifting blobs.
    pub fn liquid(self) -> Self {
        Self::Liquid {
            child: Box::new(self),
        }
    }

    /// Directional motion-blur ghost of the subtree — reads as speed.
    pub fn motion_blur(self) -> Self {
        Self::MotionBlur {
            spread: 6.0,
            child: Box::new(self),
        }
    }

    /// A corner peel on the card — page-curl hint toward the viewer.
    pub fn page_curl(self) -> Self {
        Self::PageCurl {
            peel_deg: 34.0,
            child: Box::new(self),
        }
    }

    /// Children sway phase-offset like links of a chain.
    pub fn chain(self) -> Self {
        Self::Chain {
            frequency_hz: 1.6,
            child: Box::new(self),
        }
    }

    /// Bounce a child against its container floor with squash on impact.
    pub fn collide(self) -> Self {
        Self::Collision {
            frequency_hz: 1.1,
            child: Box::new(self),
        }
    }

    /// Boids-style wandering flock of dots painted inside the wrapper.
    pub fn flock(self) -> Self {
        Self::Flocking {
            child: Box::new(self),
        }
    }

    /// Reveals the subtree top-to-bottom, ideal for accordion panels.
    pub fn height_reveal(self) -> Self {
        Self::HeightReveal {
            duration_ms: 420,
            child: Box::new(self),
        }
    }

    /// Soul-shrink the subtree into a bottom dock slot — minimize to dock.
    pub fn minimize(self) -> Self {
        Self::Minimize {
            duration_ms: 680,
            child: Box::new(self),
        }
    }

    /// Odometer-style rolling digits from `value`.
    pub fn rolling_number(self, value: i64) -> Self {
        Self::RollingNumber {
            value,
            duration_ms: 650,
            child: Box::new(self),
        }
    }

    /// A glowing polyline draws itself left-to-right.
    pub fn chart_line(self) -> Self {
        Self::ChartLine {
            duration_ms: 1_100,
            child: Box::new(self),
        }
    }

    /// Bar fills over `duration_ms` then morphs into a confirmation check.
    pub fn progress_morph(self) -> Self {
        Self::ProgressMorph {
            duration_ms: 1_400,
            child: Box::new(self),
        }
    }

    /// Sweeps a translucent diagonal highlight across the subtree
    /// continuously with an explicit duration.
    pub fn shimmer_with(self, duration_ms: u32) -> Self {
        Self::Shimmer {
            duration_ms,
            child: Box::new(self),
        }
    }

    /// Continuously magnifies the subtree based on pointer proximity.
    /// `max_scale` is the scale at the pointer position and `radius` is the
    /// falloff radius (measured in logical pixels from the node center).
    pub fn dock(self, max_scale: f32, radius: f32) -> Self {
        Self::Magnify {
            max_scale,
            radius,
            child: Box::new(self),
        }
    }

    /// Scales this subtree around its center while leaving sibling layout unchanged.
    pub fn scale(self, factor: f32) -> Self {
        Self::Scale {
            factor,
            animation: None,
            child: Box::new(self),
        }
    }

    /// Animates a center anchored scale while preserving the layout slot and hit target.
    pub fn animated_scale(self, factor: f32, duration_ms: u32, easing: Easing) -> Self {
        Self::Scale {
            factor,
            animation: Some(AnimationSpec::new(duration_ms, easing)),
            child: Box::new(self),
        }
    }

    /// Wraps this view with an animated opacity transition.
    pub fn transition(self, opacity: f32, duration_ms: u32, easing: Easing) -> OpacityView {
        OpacityView::new(opacity, self).animate(duration_ms, easing)
    }

    /// Convenience helper to smoothly fade this view in with the specified duration and easing.
    pub fn fade_in(self, duration_ms: u32, easing: Easing) -> OpacityView {
        self.transition(1.0, duration_ms, easing)
    }

    /// Convenience helper to smoothly fade this view out with the specified duration and easing.
    pub fn fade_out(self, duration_ms: u32, easing: Easing) -> OpacityView {
        self.transition(0.0, duration_ms, easing)
    }
}

#[allow(non_snake_case)]
pub fn VStack(children: impl IntoIterator<Item = View>) -> View {
    View::VStack(children.into_iter().collect())
}

#[allow(non_snake_case)]
pub fn HStack(children: impl IntoIterator<Item = View>) -> View {
    View::HStack(children.into_iter().collect())
}

/// Paints children on top of one another; later children appear above earlier ones.
#[allow(non_snake_case)]
pub fn ZStack(children: impl IntoIterator<Item = View>) -> View {
    View::ZStack(children.into_iter().collect())
}

/// Positions a child relative to its nearest `ZStack` using logical-pixel offsets.
#[allow(non_snake_case)]
pub fn Positioned(
    top: Option<u32>,
    right: Option<u32>,
    bottom: Option<u32>,
    left: Option<u32>,
    child: View,
) -> View {
    View::Positioned {
        top,
        right,
        bottom,
        left,
        child: Box::new(child),
    }
}

#[allow(non_snake_case)]
pub fn SplitPane(axis: StackAxis, ratio: f32, first: View, second: View) -> View {
    SplitPaneView::new(axis, ratio, first, second).into()
}

#[allow(non_snake_case)]
pub fn Center(children: impl IntoIterator<Item = View>) -> View {
    View::Center(children.into_iter().collect())
}

#[allow(non_snake_case)]
pub fn Card(children: impl IntoIterator<Item = View>) -> View {
    View::Card(children.into_iter().collect())
}

/// Expands along its parent stack's main axis to push neighboring content apart.
#[allow(non_snake_case)]
pub fn Spacer() -> View {
    View::Spacer
}

/// A full-width horizontal separator line rendered in the theme's border
/// color. The line is visual-only (it carries no layout beyond its 1-logical-
/// pixel height) and intended for separating dashboard sections and table
/// regions in VStack-like containers.
#[allow(non_snake_case)]
pub fn Divider() -> View {
    DividerWithThickness(1)
}

/// Full-width horizontal separator with an explicit thickness in logical pixels.
/// `thickness` is clamped to `1..=16`.
#[allow(non_snake_case)]
pub fn DividerWithThickness(thickness: u32) -> View {
    let thickness = thickness.clamp(1, 16);
    View::Frame {
        width: None,
        height: Some(thickness),
        animation: None,
        child: Box::new(View::Card(Vec::new())),
    }
}

/// Constrains a child to the available width up to a maximum logical-pixel width.
#[allow(non_snake_case)]
pub fn MaxWidth(width: u32, child: View) -> View {
    child.max_width(width)
}

/// Shares remaining stack space in proportion to this weight (1–64).
#[allow(non_snake_case)]
pub fn Grow(weight: u32, child: View) -> View {
    child.grow(weight)
}

#[allow(non_snake_case)]
pub fn ScrollView(height: u32, children: impl IntoIterator<Item = View>) -> View {
    View::ScrollView {
        height,
        follow_bottom: false,
        scroll_to: None,
        children: children.into_iter().collect(),
    }
}

/// Builds a vertical scroll view that can follow new content and accept
/// one-shot offset requests. `scroll_to == -1` requests the current bottom;
/// any non-negative value requests a logical-pixel offset. Change the request
/// value to issue another command.
pub fn controlled_scroll_view(
    height: u32,
    follow_bottom: bool,
    scroll_to: Option<i64>,
    children: impl IntoIterator<Item = View>,
) -> View {
    View::ScrollView {
        height,
        follow_bottom,
        scroll_to,
        children: children.into_iter().collect(),
    }
}

#[allow(non_snake_case)]
pub fn HorizontalScrollView(width: u32, children: impl IntoIterator<Item = View>) -> View {
    View::HorizontalScrollView {
        width,
        children: children.into_iter().collect(),
    }
}

#[allow(non_snake_case)]
pub fn Text(text: impl ToString) -> View {
    View::Text(text.to_string())
}

/// Renders a label whose contents can be selected with the pointer and copied.
#[allow(non_snake_case)]
pub fn SelectableText(text: impl ToString) -> View {
    View::SelectableText(text.to_string())
}

#[allow(non_snake_case)]
pub fn Title(text: impl ToString) -> View {
    View::Title(text.to_string())
}

#[allow(non_snake_case)]
pub fn Caption(text: impl ToString) -> View {
    View::Caption(text.to_string())
}

/// Displays a non-interactive progress indicator. Values are clamped to 0–100.
#[allow(non_snake_case)]
pub fn ProgressBar(percent: u8) -> View {
    View::ProgressBar(percent.min(100))
}

/// Creates a compact status badge.
#[allow(non_snake_case)]
pub fn Badge(text: impl Into<String>) -> BadgeView {
    BadgeView::new(text)
}

/// Creates a controlled color picker.
#[allow(non_snake_case)]
pub fn ColorPicker(color: impl Into<String>) -> ColorPickerView {
    ColorPickerView::new(color)
}

/// Creates a controlled pagination control.
#[allow(non_snake_case)]
pub fn Pagination(page: i64, total_pages: i64) -> PaginationView {
    PaginationView::new(page, total_pages)
}

/// Creates a collapsible section.
#[allow(non_snake_case)]
pub fn Accordion(header: impl Into<String>, body: impl Into<View>) -> AccordionView {
    AccordionView::new(header, body)
}

/// Creates a numeric stepper.
#[allow(non_snake_case)]
pub fn Stepper(value: f32, step: f32, min: f32, max: f32) -> StepperView {
    StepperView::new(value, step, min, max)
}

/// Creates a controlled date picker.
#[allow(non_snake_case)]
pub fn DatePicker(date: impl Into<String>) -> DatePickerView {
    DatePickerView::new(date)
}

/// Creates a controlled slider for the supplied inclusive range.
#[allow(non_snake_case)]
pub fn Slider(value: f32, range: std::ops::RangeInclusive<f32>) -> SliderView {
    SliderView::new(value, *range.start(), *range.end())
}

/// Creates a numeric editor with pointer scrubbing for the supplied range.
#[allow(non_snake_case)]
pub fn DragValue(value: f32, range: std::ops::RangeInclusive<f32>) -> DragValueView {
    DragValueView::new(value, *range.start(), *range.end())
}

/// Displays SVG markup at a fixed logical-pixel size.
#[allow(non_snake_case)]
pub fn Svg(source: impl Into<String>, width: u32, height: u32) -> View {
    View::Svg {
        source: source.into(),
        width,
        height,
        fit: ImageFit::Contain,
    }
}

/// Creates a crisp icon from Ame's built-in SVG icon set.
///
/// The resulting tree contains an ordinary SVG node, so the icon remains
/// portable through the shared view-tree format.
#[allow(non_snake_case)]
pub fn Icon(name: &str, size: u32) -> Result<View, String> {
    if !(8..=256).contains(&size) {
        return Err("icon size must be between 8 and 256".to_owned());
    }
    let source =
        crate::icons::svg(name, size).ok_or_else(|| format!("unknown Ame icon `{name}`"))?;
    Ok(View::Svg {
        source,
        width: size,
        height: size,
        fit: ImageFit::Contain,
    })
}

/// Creates a built-in SVG icon with a per-instance monochrome color override.
/// Color must be an RGB hex value such as `"#57A6FF"`.
#[allow(non_snake_case)]
pub fn IconWithColor(name: &str, size: u32, color: &str) -> Result<View, String> {
    if !(8..=256).contains(&size) {
        return Err("icon size must be between 8 and 256".to_owned());
    }
    let source = crate::icons::svg_with_color(name, size, color)?;
    Ok(View::Svg {
        source,
        width: size,
        height: size,
        fit: ImageFit::Contain,
    })
}

/// Displays SVG markup with an explicit aspect-ratio fitting mode.
#[allow(non_snake_case)]
pub fn SvgWithFit(source: impl Into<String>, width: u32, height: u32, fit: ImageFit) -> View {
    View::Svg {
        source: source.into(),
        width,
        height,
        fit,
    }
}

/// Displays an embedded PNG, JPEG, or WebP data URI at a fixed logical-pixel size.
#[allow(non_snake_case)]
pub fn Image(source: impl Into<String>, width: u32, height: u32) -> View {
    View::Image {
        source: source.into(),
        width,
        height,
        fit: ImageFit::Contain,
    }
}

/// Displays a raster image with an explicit aspect-ratio fitting mode.
#[allow(non_snake_case)]
pub fn ImageWithFit(source: impl Into<String>, width: u32, height: u32, fit: ImageFit) -> View {
    View::Image {
        source: source.into(),
        width,
        height,
        fit,
    }
}

/// Displays app-managed image data by stable asset ID and revision.
#[allow(non_snake_case)]
pub fn AssetImageWithFit(
    asset_id: impl Into<String>,
    revision: u64,
    width: u32,
    height: u32,
    fit: ImageFit,
) -> View {
    View::AssetImage {
        asset_id: asset_id.into(),
        revision,
        width,
        height,
        fit,
    }
}

#[allow(non_snake_case)]
pub fn Button(label: impl Into<String>) -> ButtonView {
    ButtonView::new(label)
}

/// Builds a compact star rating from ordinary accessible buttons.
///
/// Each star invokes `action_id` with its one-based rating as a string. The
/// host owns the value and rebuilds this view after accepting a change; zero
/// means unrated and `max` is capped so accidental input cannot grow an
/// unbounded button row.
#[allow(non_snake_case)]
pub fn Rating(value: u8, max: u8, action_id: impl Into<String>) -> View {
    let max = max.clamp(1, 10);
    let value = value.min(max);
    let action_id = action_id.into();
    let stars = (1..=max)
        .map(|rating| {
            let selected = rating <= value;
            let description = if selected {
                format!("Rate {rating} of {max} stars; current rating")
            } else {
                format!("Rate {rating} of {max} stars")
            };
            let button = ButtonView::new(if selected { "★" } else { "☆" })
                .small()
                .action_id(action_id.clone())
                .action_value(rating.to_string())
                .tooltip(description.clone());
            View::accessible(
                View::Button(if selected {
                    button.primary()
                } else {
                    button.secondary()
                }),
                AccessibilityRole::Button,
                description,
            )
        })
        .collect();
    View::accessible(View::HStack(stars), AccessibilityRole::Group, "Rating")
}

/// Creates keyed dynamic children. Keys must be unique within this collection.
pub fn for_each<T, K, I, V>(items: I, key: impl Fn(&T) -> K, content: impl Fn(T) -> V) -> View
where
    I: IntoIterator<Item = T>,
    K: Into<StableKey>,
    V: Into<View>,
{
    View::ForEach(
        items
            .into_iter()
            .map(|item| (key(&item).into(), content(item).into()))
            .collect(),
    )
}
