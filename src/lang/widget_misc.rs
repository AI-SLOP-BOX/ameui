use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct BreadcrumbEntry {
    pub(crate) label: String,
    pub(crate) target: Option<String>,
}
pub(crate) type MenuBarSpec = Vec<(String, Vec<(String, String)>)>;

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct NamedGridAreaSpec {
    pub(crate) name: String,
    pub(crate) row_start: String,
    pub(crate) row_end: String,
    pub(crate) col_start: String,
    pub(crate) col_end: String,
}

#[derive(Debug, Clone)]
pub(crate) enum WidgetMisc {
    DynamicMaterial {
        material: String,
        intensity: Option<Expr>,
        drift: Option<Expr>,
        child: Box<Widget>,
    },
    Chip {
        label: String,
        selected: Option<Expr>,
        closable: bool,
        on_select: Option<String>,
        on_close: Option<String>,
    },
    Avatar {
        label: String,
        image: Option<String>,
        size: u32,
    },
    Breadcrumb {
        action: String,
        items: Vec<BreadcrumbEntry>,
    },
    Divider {
        thickness: u32,
    },
    AccessibleHitArea {
        role: crate::view::AccessibilityRole,
        name: String,
        action_id: String,
        child: Box<Widget>,
    },
    AccessibilityLabel {
        name: String,
        child: Box<Widget>,
    },
    SettingsSection {
        title: String,
        children: Vec<Widget>,
    },
    SettingsCard {
        title: String,
        children: Vec<Widget>,
    },
    ManagedOverlay {
        #[allow(dead_code)]
        id: String,
        #[allow(dead_code)]
        modal: bool,
        #[allow(dead_code)]
        escape_dismiss: bool,
        #[allow(dead_code)]
        focus_return: bool,
        dismiss_action: Option<String>,
        base: Box<Widget>,
        overlay: Box<Widget>,
    },
    NamedGrid {
        rows: Vec<(String, f64)>,
        columns: Vec<(String, f64)>,
        areas: Vec<NamedGridAreaSpec>,
        spacing: u32,
        children: Vec<Widget>,
    },
    GridArea {
        area: String,
        child: Box<Widget>,
    },
}
