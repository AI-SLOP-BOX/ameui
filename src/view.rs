//! Declarative UI tree primitives.

use std::collections::HashMap;
use std::collections::HashSet;

use serde::{Deserialize, Serialize};

/// A small declarative view description that can be converted into a shared tree.
pub enum View {
    VStack(Vec<View>),
    ForEach(Vec<(StableKey, View)>),
    If {
        condition: bool,
        then_view: Box<View>,
        else_view: Option<Box<View>>,
    },
    Text(String),
    Button(ButtonView),
    TextField(TextFieldView),
}

#[allow(non_snake_case)]
pub fn VStack(children: impl IntoIterator<Item = View>) -> View {
    View::VStack(children.into_iter().collect())
}

#[allow(non_snake_case)]
pub fn Text(text: impl ToString) -> View {
    View::Text(text.to_string())
}

#[allow(non_snake_case)]
pub fn Button(label: impl Into<String>) -> ButtonView {
    ButtonView::new(label)
}

#[allow(non_snake_case)]
pub fn TextField(value: impl ToString, placeholder: impl Into<String>) -> TextFieldView {
    TextFieldView::new(value.to_string(), placeholder)
}

/// A stable, typed key for an element in a dynamic collection.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum StableKey {
    String(String),
    Integer(i64),
    Unsigned(u64),
}

impl From<String> for StableKey {
    fn from(value: String) -> Self {
        Self::String(value)
    }
}

impl From<&str> for StableKey {
    fn from(value: &str) -> Self {
        Self::String(value.to_owned())
    }
}

impl From<i64> for StableKey {
    fn from(value: i64) -> Self {
        Self::Integer(value)
    }
}

impl From<i32> for StableKey {
    fn from(value: i32) -> Self {
        Self::Integer(i64::from(value))
    }
}

impl From<u64> for StableKey {
    fn from(value: u64) -> Self {
        Self::Unsigned(value)
    }
}

impl From<u32> for StableKey {
    fn from(value: u32) -> Self {
        Self::Unsigned(u64::from(value))
    }
}

impl From<usize> for StableKey {
    fn from(value: usize) -> Self {
        Self::Unsigned(value as u64)
    }
}

/// A persistent structural identity path, separate from transient `ViewId`s.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct NodePath {
    pub segments: Vec<NodePathSegment>,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "snake_case")]
pub enum NodePathSegment {
    Slot(u32),
    Key(StableKey),
    Branch(ConditionalBranch),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ConditionalBranch {
    Then,
    Else,
}

impl NodePath {
    fn child_slot(&self, slot: u32) -> Self {
        let mut path = self.clone();
        path.segments.push(NodePathSegment::Slot(slot));
        path
    }

    fn child_key(&self, key: StableKey) -> Self {
        let mut path = self.clone();
        path.segments.push(NodePathSegment::Key(key));
        path
    }

    fn branch(&self, branch: ConditionalBranch) -> Self {
        let mut path = self.clone();
        path.segments.push(NodePathSegment::Branch(branch));
        path
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewBuildError {
    DuplicateKey {
        key: StableKey,
        collection: NodePath,
    },
    UnsafeIntegerKey {
        key: StableKey,
        collection: NodePath,
    },
}

impl std::fmt::Display for ViewBuildError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DuplicateKey { key, collection } => {
                write!(formatter, "duplicate ForEach key {key:?} in {collection:?}")
            }
            Self::UnsafeIntegerKey { key, collection } => write!(
                formatter,
                "ForEach key {key:?} exceeds the interoperable JSON integer range in {collection:?}"
            ),
        }
    }
}

impl std::error::Error for ViewBuildError {}

#[cfg(test)]
mod tests {
    use super::*;

    fn validate_schema(tree: &ViewTree) {
        let schema: serde_json::Value =
            serde_json::from_str(include_str!("../schemas/ame-view-tree-v2.schema.json"))
                .expect("schema JSON is valid");
        let validator = jsonschema::validator_for(&schema).expect("schema compiles");
        let serialized = serde_json::to_value(tree).expect("tree serializes");
        assert!(
            validator.is_valid(&serialized),
            "invalid tree: {serialized:#}"
        );
    }

    #[test]
    fn built_tree_matches_v2_json_schema_and_round_trips() {
        let tree = View::VStack(vec![
            View::Text("Hello".to_owned()),
            View::TextField(TextFieldView::new("draft", "Task name")),
            View::If {
                condition: true,
                then_view: Box::new(View::VStack(vec![View::Button(ButtonView::new("Save"))])),
                else_view: Some(Box::new(View::Text("Hidden".to_owned()))),
            },
            for_each(
                vec![("one", "First"), ("two", "Second")],
                |item| item.0,
                |item| View::Text(item.1.to_owned()),
            ),
        ])
        .build()
        .expect("view builds")
        .tree;

        validate_schema(&tree);
        let json = serde_json::to_string(&tree).expect("tree serializes");
        let restored: ViewTree = serde_json::from_str(&json).expect("tree deserializes");
        assert_eq!(restored, tree);
        restored.validate_version().expect("version is supported");
    }

    #[test]
    fn unsupported_tree_versions_are_rejected() {
        let mut tree = View::Text("hello".to_owned()).build().unwrap().tree;
        tree.version += 1;
        assert_eq!(
            tree.validate_version(),
            Err(UnsupportedViewTreeVersion {
                found: 3,
                supported: 2,
            })
        );
    }

    #[test]
    fn duplicate_and_unsafe_numeric_keys_fail_tree_build() {
        let duplicate = View::ForEach(vec![
            (StableKey::from("same"), View::Text("a".to_owned())),
            (StableKey::from("same"), View::Text("b".to_owned())),
        ])
        .build();
        assert!(matches!(
            duplicate,
            Err(ViewBuildError::DuplicateKey { .. })
        ));

        let unsafe_key = for_each(
            [9_007_199_254_740_992_u64],
            |value| *value,
            |value| View::Text(value.to_string()),
        )
        .build();
        assert!(matches!(
            unsafe_key,
            Err(ViewBuildError::UnsafeIntegerKey { .. })
        ));
    }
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

/// A Rust button declaration. Its callback stays outside the shared UI tree.
pub struct ButtonView {
    label: String,
    on_press: Option<Box<dyn FnMut(PressEvent)>>,
}

impl ButtonView {
    pub fn new(label: impl Into<String>) -> Self {
        Self {
            label: label.into(),
            on_press: None,
        }
    }

    pub fn on_press(mut self, action: impl FnMut(PressEvent) + 'static) -> Self {
        self.on_press = Some(Box::new(action));
        self
    }
}

impl From<ButtonView> for View {
    fn from(button: ButtonView) -> Self {
        Self::Button(button)
    }
}

/// A controlled single-line text input declaration.
pub struct TextFieldView {
    value: String,
    placeholder: String,
    on_change: Option<Box<dyn FnMut(String)>>,
}

impl TextFieldView {
    pub fn new(value: impl Into<String>, placeholder: impl Into<String>) -> Self {
        Self {
            value: value.into(),
            placeholder: placeholder.into(),
            on_change: None,
        }
    }

    pub fn on_change(mut self, action: impl FnMut(String) + 'static) -> Self {
        self.on_change = Some(Box::new(action));
        self
    }
}

impl From<TextFieldView> for View {
    fn from(field: TextFieldView) -> Self {
        Self::TextField(field)
    }
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PressEvent {
    pub x: f64,
    pub y: f64,
}

/// Rust-only callbacks attached while a declarative view is lowered.
#[derive(Default)]
pub struct ActionRegistry {
    actions: HashMap<ViewId, Box<dyn FnMut(PressEvent)>>,
    text_changes: HashMap<ViewId, Box<dyn FnMut(String)>>,
}

impl ActionRegistry {
    pub fn invoke(&mut self, id: ViewId, event: PressEvent) -> bool {
        if let Some(action) = self.actions.get_mut(&id) {
            action(event);
            true
        } else {
            false
        }
    }

    pub fn invoke_text_change(&mut self, id: ViewId, value: String) -> bool {
        if let Some(action) = self.text_changes.get_mut(&id) {
            action(value);
            true
        } else {
            false
        }
    }
}

pub struct BuiltView {
    pub tree: ViewTree,
    pub actions: ActionRegistry,
}

impl View {
    pub fn build(self) -> Result<BuiltView, ViewBuildError> {
        let mut next_id = 0;
        let mut actions = ActionRegistry::default();
        let root = build_node(self, &mut next_id, &mut actions, &NodePath::default())?;
        Ok(BuiltView {
            tree: ViewTree {
                version: ViewTree::CURRENT_VERSION,
                root,
            },
            actions,
        })
    }
}

/// A tree node with a transient event ID and a structural state identity.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewNode {
    /// Preorder ID used to route events in this particular built tree.
    pub id: ViewId,
    /// Structural identity used to retain view-local state across rebuilds.
    pub identity: NodePath,
    pub kind: ViewKind,
    pub children: Vec<ViewNode>,
}

/// Transient ID. Use `ViewNode::identity` for state associated with a view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ViewId(pub u64);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum ViewKind {
    VStack,
    ForEach,
    Conditional { branch: ConditionalBranch },
    Text(String),
    Button(String),
    TextField { value: String, placeholder: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewTree {
    pub version: u32,
    pub root: ViewNode,
}

impl ViewTree {
    pub const CURRENT_VERSION: u32 = 2;

    pub fn validate_version(&self) -> Result<(), UnsupportedViewTreeVersion> {
        if self.version == Self::CURRENT_VERSION {
            Ok(())
        } else {
            Err(UnsupportedViewTreeVersion {
                found: self.version,
                supported: Self::CURRENT_VERSION,
            })
        }
    }

    pub fn node_paths(&self) -> impl Iterator<Item = &NodePath> {
        fn collect<'a>(node: &'a ViewNode, paths: &mut Vec<&'a NodePath>) {
            paths.push(&node.identity);
            for child in &node.children {
                collect(child, paths);
            }
        }

        let mut paths = Vec::new();
        collect(&self.root, &mut paths);
        paths.into_iter()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct UnsupportedViewTreeVersion {
    pub found: u32,
    pub supported: u32,
}

impl std::fmt::Display for UnsupportedViewTreeVersion {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            formatter,
            "unsupported Ame UI tree version {}; this runtime supports version {}",
            self.found, self.supported
        )
    }
}

impl std::error::Error for UnsupportedViewTreeVersion {}

fn build_node(
    view: View,
    next_id: &mut u64,
    actions: &mut ActionRegistry,
    identity: &NodePath,
) -> Result<ViewNode, ViewBuildError> {
    let id = ViewId(*next_id);
    *next_id += 1;
    let (kind, children) = match view {
        View::VStack(children) => (
            ViewKind::VStack,
            children
                .into_iter()
                .enumerate()
                .map(|(slot, child)| {
                    build_node(child, next_id, actions, &identity.child_slot(slot as u32))
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        View::ForEach(children) => {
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
        View::Button(mut button) => {
            if let Some(action) = button.on_press.take() {
                actions.actions.insert(id, action);
            }
            (ViewKind::Button(button.label), Vec::new())
        }
        View::TextField(mut field) => {
            if let Some(action) = field.on_change.take() {
                actions.text_changes.insert(id, action);
            }
            (
                ViewKind::TextField {
                    value: field.value,
                    placeholder: field.placeholder,
                },
                Vec::new(),
            )
        }
    };
    Ok(ViewNode {
        id,
        identity: identity.clone(),
        kind,
        children,
    })
}

/// Builds a view tree from the compact `VStack` / `Text` / `Button` syntax.
///
/// ```ignore
/// let tree = ame_ui::view! {
///     VStack {
///         Text("Hello, Ame!")
///         Button("クリック").on_press(|_| println!("clicked"))
///     }
/// }.build();
/// ```
#[macro_export]
macro_rules! view {
    (VStack { $($children:tt)* }) => {
        $crate::view::View::VStack($crate::view!(@children [] ; $($children)*))
    };
    (Text($text:expr)) => {
        $crate::view::View::Text(($text).to_string())
    };
    (Button($($label:tt)*) . on_press ($($action:tt)*)) => {
        $crate::view::View::Button($crate::view::ButtonView::new($($label)*).on_press($($action)*))
    };
    (Button($($label:tt)*)) => {
        $crate::view::View::Button($crate::view::ButtonView::new($($label)*))
    };
    (TextField($value:expr, $placeholder:expr) . on_change ($($action:tt)*)) => {
        $crate::view::View::TextField($crate::view::TextFieldView::new($value, $placeholder).on_change($($action)*))
    };
    (TextField($value:expr, $placeholder:expr)) => {
        $crate::view::View::TextField($crate::view::TextFieldView::new($value, $placeholder))
    };
    (@children [$($built:expr,)*] ;) => {
        vec![$($built,)*]
    };
    (@children [$($built:expr,)*] ; Text($text:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::view::View::Text(($text).to_string()),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) . on_press ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::view::View::Button($crate::view::ButtonView::new($($label)*).on_press($($action)*)),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($($label:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::view::View::Button($crate::view::ButtonView::new($($label)*)),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; TextField($value:expr, $placeholder:expr) . on_change ($($action:tt)*) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::view::View::TextField($crate::view::TextFieldView::new($value, $placeholder).on_change($($action)*)),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; TextField($value:expr, $placeholder:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::view::View::TextField($crate::view::TextFieldView::new($value, $placeholder)),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; ForEach($items:expr, $key:expr, $content:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::view::for_each($items, $key, $content),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; VStack { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::view::View::VStack($crate::view!(@children [] ; $($nested)*)),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; If($($condition:tt)*) { $($then:tt)* } else { $($otherwise:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::view::View::If {
            condition: ($($condition)*),
            then_view: Box::new($crate::view::View::VStack($crate::view!(@children [] ; $($then)*))),
            else_view: Some(Box::new($crate::view::View::VStack($crate::view!(@children [] ; $($otherwise)*)))),
        },] ; $($rest)*)
    };
}
