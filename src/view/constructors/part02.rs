use super::*;

impl View {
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
                decoration: None,
                text_overflow: None,
                max_lines: None,
                color: None,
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

    /// Builds an iOS-style deck/card switcher around card children.
    pub fn deck_switcher(
        config: crate::deck_switcher::DeckConfig,
        children: impl IntoIterator<Item = View>,
    ) -> Self {
        Self::DeckSwitcher {
            config,
            header: false,
            dots: false,
            dismiss_action: None,
            change_action: None,
            children: children.into_iter().collect(),
        }
    }

    /// Enables the live preview header slot (mini icon + title above each card).
    pub fn deck_header(mut self, enabled: bool) -> Self {
        if let Self::DeckSwitcher { header, .. } = &mut self {
            *header = enabled;
        }
        self
    }

    /// Enables the page indicator dots below the card deck.
    pub fn deck_dots(mut self, enabled: bool) -> Self {
        if let Self::DeckSwitcher { dots, .. } = &mut self {
            *dots = enabled;
        }
        self
    }

    /// Sets the action invoked when a card is swiped off the deck.
    pub fn deck_dismiss_action(mut self, action: impl Into<String>) -> Self {
        if let Self::DeckSwitcher { dismiss_action, .. } = &mut self {
            *dismiss_action = Some(action.into());
        }
        self
    }

    /// Sets the action invoked when paging changes the active card.
    pub fn deck_change_action(mut self, action: impl Into<String>) -> Self {
        if let Self::DeckSwitcher { change_action, .. } = &mut self {
            *change_action = Some(action.into());
        }
        self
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
                ..Default::default()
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
                    live: Some(live),
                    ..Default::default()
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
                    description: Some(description.into()),
                    ..Default::default()
                },
            }
        }
    }

    /// Attaches an explicit accessible name/label to a view (for sliders, checkboxes, etc.).
    pub fn with_accessibility_name(mut self, name: impl Into<String>) -> Self {
        match &mut self {
            Self::Accessible { properties, .. } => {
                properties.name = Some(name.into());
                self
            }
            Self::AccessibleHitArea { name: hit_name, .. } => {
                *hit_name = name.into();
                self
            }
            _ => Self::Accessible {
                child: Box::new(self),
                properties: AccessibilityProperties {
                    name: Some(name.into()),
                    ..Default::default()
                },
            },
        }
    }

    /// Attaches a fallback accessible name used only when no explicit or inherited label exists.
    pub fn with_fallback_accessibility_name(mut self, name: impl Into<String>) -> Self {
        if let Self::Accessible { properties, .. } = &mut self {
            properties.fallback_name = Some(name.into());
            self
        } else {
            Self::Accessible {
                child: Box::new(self),
                properties: AccessibilityProperties {
                    fallback_name: Some(name.into()),
                    ..Default::default()
                },
            }
        }
    }
    /// Registers a named custom semantic action exposed through assistive tech.
    pub fn with_custom_accessibility_action(
        mut self,
        name: impl Into<String>,
        action_id: impl Into<String>,
    ) -> Self {
        let action = AccessibilityCustomAction {
            name: name.into(),
            action_id: action_id.into(),
        };
        if let Self::Accessible { properties, .. } = &mut self {
            properties.custom_actions.push(action);
            self
        } else {
            Self::Accessible {
                child: Box::new(self),
                properties: AccessibilityProperties {
                    custom_actions: vec![action],
                    ..Default::default()
                },
            }
        }
    }

    /// Marks a hierarchical item as expanded/collapsed for assistive tech.
    pub fn with_accessibility_expanded(mut self, expanded: bool) -> Self {
        if let Self::Accessible { properties, .. } = &mut self {
            properties.expanded = Some(expanded);
            self
        } else {
            Self::Accessible {
                child: Box::new(self),
                properties: AccessibilityProperties {
                    expanded: Some(expanded),
                    ..Default::default()
                },
            }
        }
    }

    /// Marks a selectable item as selected/unselected for assistive tech.
    pub fn with_accessibility_selected(mut self, selected: bool) -> Self {
        if let Self::Accessible { properties, .. } = &mut self {
            properties.selected = Some(selected);
            self
        } else {
            Self::Accessible {
                child: Box::new(self),
                properties: AccessibilityProperties {
                    selected: Some(selected),
                    ..Default::default()
                },
            }
        }
    }

    /// Declares the zero-based nesting level of a tree item.
    pub fn with_accessibility_level(mut self, level: u32) -> Self {
        if let Self::Accessible { properties, .. } = &mut self {
            properties.level = Some(level);
            self
        } else {
            Self::Accessible {
                child: Box::new(self),
                properties: AccessibilityProperties {
                    level: Some(level),
                    ..Default::default()
                },
            }
        }
    }

    /// Declares the zero-based table row and column coordinates of a cell or row.
    pub fn with_accessibility_cell(mut self, row_index: u32, column_index: u32) -> Self {
        if let Self::Accessible { properties, .. } = &mut self {
            properties.row_index = Some(row_index);
            properties.column_index = Some(column_index);
            self
        } else {
            Self::Accessible {
                child: Box::new(self),
                properties: AccessibilityProperties {
                    row_index: Some(row_index),
                    column_index: Some(column_index),
                    ..Default::default()
                },
            }
        }
    }

    /// Declares the zero-based row index of a table row.
    pub fn with_accessibility_row_index(mut self, row_index: u32) -> Self {
        if let Self::Accessible { properties, .. } = &mut self {
            properties.row_index = Some(row_index);
            self
        } else {
            Self::Accessible {
                child: Box::new(self),
                properties: AccessibilityProperties {
                    row_index: Some(row_index),
                    ..Default::default()
                },
            }
        }
    }

    /// Declares total table/grid row and column counts for a container.
    pub fn with_accessibility_table_counts(mut self, row_count: u32, column_count: u32) -> Self {
        if let Self::Accessible { properties, .. } = &mut self {
            properties.row_count = Some(row_count);
            properties.column_count = Some(column_count);
            self
        } else {
            Self::Accessible {
                child: Box::new(self),
                properties: AccessibilityProperties {
                    row_count: Some(row_count),
                    column_count: Some(column_count),
                    ..Default::default()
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

    pub fn with_dependencies(self, dependencies: Vec<StateId>) -> Self {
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
}
