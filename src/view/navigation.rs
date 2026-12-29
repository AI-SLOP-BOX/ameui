use super::*;

/// Caption painted in place of the leading/middle items when a breadcrumb is
/// elided. It is always the first child of the breadcrumb HStack and is hidden
/// by the renderer while every item fits.
pub(crate) const BREADCRUMB_ELLIPSIS: &str = "…";
/// Separator between two breadcrumb items.
pub(crate) const BREADCRUMB_SEPARATOR: &str = "/";

/// Pure, width-aware breadcrumb elision policy (REQ-480).
///
/// Returns the item indices that should remain visible for the measured item
/// widths and the width available to the breadcrumb container. The last item
/// (the current page) is always retained. Earlier items are kept from the
/// front for as long as they fit alongside a reserved ellipsis + separator
/// budget; everything between the last kept leading item and the current page
/// is omitted and represented by a leading ellipsis. When `available` is large
/// enough for the whole trail, every index is returned unchanged.
///
/// This is deliberately a pure function so the policy can be pinned without a
/// renderer; the renderer wires it to the measured parent width in
/// `WidgetRenderer::finalize_responsive_branches`.
pub fn breadcrumb_visible_indices(item_widths: &[f32], available: f32) -> Vec<usize> {
    let count = item_widths.len();
    if count <= 1 {
        return (0..count).collect();
    }
    // Separator + gap allowance between adjacent visible items.
    const GAP: f32 = 24.0;
    // Extra allowance for the leading ellipsis and its separator when eliding.
    const ELLIPSIS: f32 = 24.0;

    let last = count - 1;
    let total: f32 = item_widths.iter().sum::<f32>() + GAP * (count - 1) as f32;
    if total <= available {
        return (0..count).collect();
    }

    let mut budget = (available - item_widths[last] - ELLIPSIS - GAP).max(0.0);
    let mut visible = Vec::new();
    for (index, &width) in item_widths[..last].iter().enumerate() {
        let cost = width + GAP;
        if budget >= cost {
            budget -= cost;
            visible.push(index);
        } else {
            break;
        }
    }
    visible.push(last);
    visible
}

/// One breadcrumb destination. `target` is returned as the button action value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BreadcrumbItem {
    pub label: String,
    pub target: String,
}

impl BreadcrumbItem {
    pub fn new(label: impl Into<String>, target: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            target: target.into(),
        }
    }
}

/// Builds an accessible breadcrumb trail from standard composable views.
/// Earlier entries are navigable ghost buttons; the last item is non-interactive text.
#[allow(non_snake_case)]
pub fn Breadcrumb(
    items: impl IntoIterator<Item = BreadcrumbItem>,
    action_id: impl Into<String>,
) -> View {
    let items = items.into_iter().collect::<Vec<_>>();
    let action_id = action_id.into();
    let last = items.len().saturating_sub(1);
    let mut children = Vec::with_capacity(items.len().saturating_mul(2) + 1);
    // Leading ellipsis. The renderer hides it while every item fits and shows
    // it in place of the omitted leading/middle items on a narrow parent.
    children.push(View::Caption(BREADCRUMB_ELLIPSIS.to_owned()));
    for (index, item) in items.into_iter().enumerate() {
        if index > 0 {
            children.push(View::Caption(BREADCRUMB_SEPARATOR.to_owned()));
        }
        if index == last {
            children.push(View::Text(item.label));
        } else {
            children.push(View::Button(
                ButtonView::new(item.label)
                    .small()
                    .secondary()
                    .action_id(&action_id)
                    .action_value(item.target),
            ));
        }
    }
    View::accessible(
        View::HStack(children),
        AccessibilityRole::Group,
        "Breadcrumb",
    )
}

/// An action item for the `AppHeroLauncher`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeroAction {
    pub label: String,
    pub action_id: String,
    pub primary: bool,
}

impl HeroAction {
    pub fn primary(label: impl Into<String>, action_id: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            action_id: action_id.into(),
            primary: true,
        }
    }

    pub fn secondary(label: impl Into<String>, action_id: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            action_id: action_id.into(),
            primary: false,
        }
    }
}

/// A secondary link item for the `AppHeroLauncher`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HeroLink {
    pub label: String,
    pub action_id: String,
}

impl HeroLink {
    pub fn new(label: impl Into<String>, action_id: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            action_id: action_id.into(),
        }
    }
}

/// Minimal responsive hero launcher pattern for creative and studio apps (REQ-338).
/// Centers title, subtitle, prominent action buttons, and secondary link without manual coordinates.
#[allow(non_snake_case)]
pub fn AppHeroLauncher(
    title: impl Into<String>,
    subtitle: impl Into<String>,
    actions: impl IntoIterator<Item = HeroAction>,
    links: impl IntoIterator<Item = HeroLink>,
) -> View {
    let action_buttons: Vec<View> = actions
        .into_iter()
        .map(|act| {
            let button = ButtonView::new(act.label).action_id(act.action_id);
            View::Button(if act.primary {
                button.primary()
            } else {
                button.secondary()
            })
        })
        .collect();

    let link_views: Vec<View> = links
        .into_iter()
        .map(|link| {
            View::Button(
                ButtonView::new(link.label)
                    .small()
                    .secondary()
                    .action_id(link.action_id),
            )
        })
        .collect();

    let mut content = vec![
        View::Text(title.into()),
        View::Caption(subtitle.into()),
        View::HStack(action_buttons),
    ];
    if !link_views.is_empty() {
        content.push(View::HStack(link_views));
    }

    View::accessible(
        View::Center(vec![View::VStack(content)]),
        AccessibilityRole::Group,
        "AppHeroLauncher",
    )
}

/// A menu item for a menu bar popup.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuBarItem {
    pub label: String,
    pub action_id: String,
    pub shortcut: Option<String>,
    pub disabled: bool,
}

impl MenuBarItem {
    pub fn new(label: impl Into<String>, action_id: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            action_id: action_id.into(),
            shortcut: None,
            disabled: false,
        }
    }

    pub fn shortcut(mut self, shortcut: impl Into<String>) -> Self {
        self.shortcut = Some(shortcut.into());
        self
    }

    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// A top-level menu dropdown in a menu bar (e.g. `ファイル(F)`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MenuBarMenu {
    pub label: String,
    pub access_key: Option<char>,
    pub items: Vec<MenuBarItem>,
}

impl MenuBarMenu {
    pub fn new(label: impl Into<String>, items: Vec<MenuBarItem>) -> Self {
        let label = label.into();
        let access_key = parse_access_key(&label);
        Self {
            label,
            access_key,
            items,
        }
    }
}

fn parse_access_key(label: &str) -> Option<char> {
    // Looks for patterns like "ファイル(F)" or "&File"
    if let Some(amp_idx) = label.find('&') {
        return label[amp_idx + 1..]
            .chars()
            .next()
            .map(|c| c.to_ascii_uppercase());
    }
    if let Some(open) = label.rfind('(')
        && let Some(close) = label.rfind(')')
        && close > open + 1
    {
        let inside = &label[open + 1..close];
        if inside.chars().count() == 1 {
            return inside.chars().next().map(|c| c.to_ascii_uppercase());
        }
    }
    None
}

/// Desktop MenuBar component with access-key and popup support (REQ-341).
/// Composes horizontal menu headers that open context menu dropdowns on click.
#[allow(non_snake_case)]
pub fn MenuBar(menus: impl IntoIterator<Item = MenuBarMenu>) -> View {
    let buttons = menus
        .into_iter()
        .map(|menu| {
            let context_items = menu
                .items
                .into_iter()
                .map(|item| {
                    let mut display_label = item.label;
                    if let Some(shortcut) = item.shortcut {
                        display_label.push_str("    ");
                        display_label.push_str(&shortcut);
                    }
                    ContextMenuItem::new(item.action_id, display_label).disabled(item.disabled)
                })
                .collect::<Vec<_>>();

            let button = ButtonView::new(menu.label).small().secondary();
            View::context_menu(View::Button(button), context_items)
        })
        .collect::<Vec<_>>();

    View::accessible(View::HStack(buttons), AccessibilityRole::Group, "MenuBar")
}

/// A node in a hierarchical tree view (REQ-263).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TreeNode {
    pub id: String,
    pub label: String,
    pub children: Vec<TreeNode>,
    pub icon: Option<String>,
}

impl TreeNode {
    pub fn leaf(id: impl Into<String>, label: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            children: Vec::new(),
            icon: None,
        }
    }

    pub fn branch(
        id: impl Into<String>,
        label: impl Into<String>,
        children: impl IntoIterator<Item = TreeNode>,
    ) -> Self {
        Self {
            id: id.into(),
            label: label.into(),
            children: children.into_iter().collect(),
            icon: None,
        }
    }

    pub fn icon(mut self, icon: impl Into<String>) -> Self {
        self.icon = Some(icon.into());
        self
    }
}

/// Flattened row representation of a tree node for virtualized display.
struct FlattenedTreeRow {
    id: String,
    label: String,
    depth: usize,
    has_children: bool,
    expanded: bool,
    icon: Option<String>,
}

fn flatten_tree_nodes(
    nodes: &[TreeNode],
    expanded_ids: &HashSet<String>,
    depth: usize,
    output: &mut Vec<FlattenedTreeRow>,
) {
    for node in nodes {
        let has_children = !node.children.is_empty();
        let expanded = has_children && expanded_ids.contains(&node.id);
        output.push(FlattenedTreeRow {
            id: node.id.clone(),
            label: node.label.clone(),
            depth,
            has_children,
            expanded,
            icon: node.icon.clone(),
        });
        if expanded {
            flatten_tree_nodes(&node.children, expanded_ids, depth + 1, output);
        }
    }
}

/// Builds a virtualized hierarchical tree view (REQ-263).
///
/// Hierarchical tree structures (file explorer, layer tree, scene graph)
/// are flattened into a bounded-memory `virtual_list` with indentation,
/// toggle disclosure controls, node selection, and expand actions.
#[allow(non_snake_case)]
pub fn TreeView(
    nodes: impl IntoIterator<Item = TreeNode>,
    expanded_ids: impl IntoIterator<Item = impl Into<String>>,
    height: u32,
    row_height: u32,
    toggle_action_id: impl Into<String>,
    select_action_id: impl Into<String>,
) -> View {
    let nodes: Vec<TreeNode> = nodes.into_iter().collect();
    let expanded_set: HashSet<String> = expanded_ids.into_iter().map(Into::into).collect();
    let toggle_action = toggle_action_id.into();
    let select_action = select_action_id.into();

    let mut flattened = Vec::new();
    flatten_tree_nodes(&nodes, &expanded_set, 0, &mut flattened);

    let rows = flattened.into_iter().map(|item| {
        let key = StableKey::String(item.id.clone());
        let label = item.label.clone();
        let depth = item.depth;
        let has_children = item.has_children;
        let expanded = item.expanded;
        let indent_width = (item.depth as u32) * 16;

        let mut row_items = Vec::new();
        if indent_width > 0 {
            row_items.push(View::Spacer.frame(Some(indent_width), None));
        }

        if item.has_children {
            let disclosure_symbol = if item.expanded { "v" } else { "›" };
            row_items.push(View::Button(
                ButtonView::new(disclosure_symbol)
                    .small()
                    .secondary()
                    .action_id(&toggle_action)
                    .action_value(item.id.clone()),
            ));
        } else {
            row_items.push(View::Caption("  ".to_string()));
        }

        if let Some(icon) = item.icon {
            row_items.push(View::Caption(icon));
        }

        let select_button = ButtonView::new(item.label)
            .small()
            .secondary()
            .action_id(&select_action)
            .action_value(item.id);
        row_items.push(View::Button(select_button));

        let mut row = View::accessible(
            View::HStack(row_items),
            AccessibilityRole::TreeItem,
            label,
        )
        .with_accessibility_level(depth as u32);
        if has_children {
            row = row.with_accessibility_expanded(expanded);
        }
        (key, row)
    });

    let virtual_body = View::virtual_list(height, row_height, 2, rows);
    View::accessible(virtual_body, AccessibilityRole::Tree, "TreeView")
}
