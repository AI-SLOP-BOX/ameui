use super::*;

#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccessibilityProperties {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<AccessibilityRole>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub live: Option<AccessibilityLive>,
    /// Reading-order slot; lower sorts first, unset keeps document order.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub reading_order: Option<u32>,
    /// Lowest-priority fallback label used when neither explicit name, widget text, nor ancestor label is set.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub fallback_name: Option<String>,
    /// Named custom semantic actions exposed for compound controls (#1503).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub custom_actions: Vec<AccessibilityCustomAction>,
    /// Whether a hierarchical item (tree row) is currently expanded.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expanded: Option<bool>,
    /// Whether a selectable item is currently selected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub selected: Option<bool>,
    /// Zero-based nesting depth for hierarchical items (tree level).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub level: Option<u32>,
    /// Zero-based row index within a table/grid/tree grid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_index: Option<u32>,
    /// Zero-based column index within a table/grid/tree grid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column_index: Option<u32>,
    /// Total row count of a table/grid/tree grid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row_count: Option<u32>,
    /// Total column count of a table/grid/tree grid.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub column_count: Option<u32>,
}

/// Application-defined named semantic action exposed through accessibility trees (#1503).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AccessibilityCustomAction {
    pub name: String,
    pub action_id: String,
}

/// Live-region announcement level: `Polite` waits, `Assertive` interrupts.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum LedgerKind {
    Backup,
    SavedSearch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessibilityLive {
    Off,
    Polite,
    Assertive,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AccessibilityRole {
    Group,
    Heading,
    Button,
    Checkbox,
    RadioGroup,
    RadioButton,
    TextField,
    TextArea,
    Slider,
    Select,
    Image,
    Status,
    Table,
    Row,
    Cell,
    ColumnHeader,
    Tree,
    TreeItem,
    Dialog,
    AlertDialog,
    Alert,
    TabList,
    Tab,
    TabPanel,
    Menu,
    MenuItem,
    Tooltip,
    Link,
}

#[cfg(test)]
mod custom_action_tests {
    use super::*;

    #[test]
    fn custom_actions_round_trip_and_default_empty() {
        let empty: AccessibilityProperties = serde_json::from_str("{}").unwrap();
        assert!(empty.custom_actions.is_empty());

        let props = AccessibilityProperties {
            custom_actions: vec![
                AccessibilityCustomAction {
                    name: "Archive".into(),
                    action_id: "msg.archive".into(),
                },
                AccessibilityCustomAction {
                    name: "Delete".into(),
                    action_id: "msg.delete".into(),
                },
            ],
            ..Default::default()
        };
        let json = serde_json::to_string(&props).unwrap();
        let decoded: AccessibilityProperties = serde_json::from_str(&json).unwrap();
        assert_eq!(decoded, props);
    }
}
