//! Declarative UI tree primitives.

use std::collections::HashMap;

use serde::{Deserialize, Serialize};

/// A small declarative view description that can be converted into a shared tree.
pub enum View {
    VStack(Vec<View>),
    Text(String),
    Button(ButtonView),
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

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PressEvent {
    pub x: f64,
    pub y: f64,
}

/// Rust-only callbacks attached while a declarative view is lowered.
#[derive(Default)]
pub struct ActionRegistry {
    actions: HashMap<ViewId, Box<dyn FnMut(PressEvent)>>,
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
}

pub struct BuiltView {
    pub tree: ViewTree,
    pub actions: ActionRegistry,
}

impl View {
    pub fn build(self) -> BuiltView {
        let mut next_id = 0;
        let mut actions = ActionRegistry::default();
        let root = build_node(self, &mut next_id, &mut actions);
        BuiltView {
            tree: ViewTree {
                version: ViewTree::CURRENT_VERSION,
                root,
            },
            actions,
        }
    }
}

/// A view node with an ID unique within its current tree.
///
/// IDs are assigned in preorder and are intentionally tree-local for now; they
/// are not yet suitable for retaining state across structurally changing views.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewNode {
    pub id: ViewId,
    pub kind: ViewKind,
    pub children: Vec<ViewNode>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ViewId(pub u64);

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ViewKind {
    VStack,
    Text(String),
    Button(String),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ViewTree {
    pub version: u32,
    pub root: ViewNode,
}

impl ViewTree {
    pub const CURRENT_VERSION: u32 = 1;
}

fn build_node(view: View, next_id: &mut u64, actions: &mut ActionRegistry) -> ViewNode {
    let id = ViewId(*next_id);
    *next_id += 1;
    let (kind, children) = match view {
        View::VStack(children) => (
            ViewKind::VStack,
            children
                .into_iter()
                .map(|child| build_node(child, next_id, actions))
                .collect(),
        ),
        View::Text(text) => (ViewKind::Text(text), Vec::new()),
        View::Button(mut button) => {
            if let Some(action) = button.on_press.take() {
                actions.actions.insert(id, action);
            }
            (ViewKind::Button(button.label), Vec::new())
        }
    };
    ViewNode { id, kind, children }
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
    (@children [$($built:expr,)*] ; VStack { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::view::View::VStack($crate::view!(@children [] ; $($nested)*)),] ; $($rest)*)
    };
}
