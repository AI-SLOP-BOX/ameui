//! Declarative UI tree primitives.

/// A small declarative view description that can be converted into a `ViewTree`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum View {
    VStack(Vec<View>),
    Text(String),
    Button(String),
}

impl View {
    pub fn into_tree(self) -> ViewTree {
        let mut next_id = 0;
        ViewTree {
            root: build_node(self, &mut next_id),
        }
    }
}

/// A view node with an ID unique within its current tree.
///
/// IDs are assigned in preorder and are intentionally tree-local for now; they
/// are not yet suitable for retaining state across structurally changing views.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewNode {
    pub id: ViewId,
    pub kind: ViewKind,
    pub children: Vec<ViewNode>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct ViewId(pub u64);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ViewKind {
    VStack,
    Text(String),
    Button(String),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ViewTree {
    pub root: ViewNode,
}

fn build_node(view: View, next_id: &mut u64) -> ViewNode {
    let id = ViewId(*next_id);
    *next_id += 1;
    let (kind, children) = match view {
        View::VStack(children) => (
            ViewKind::VStack,
            children
                .into_iter()
                .map(|child| build_node(child, next_id))
                .collect(),
        ),
        View::Text(text) => (ViewKind::Text(text), Vec::new()),
        View::Button(label) => (ViewKind::Button(label), Vec::new()),
    };
    ViewNode { id, kind, children }
}

/// Builds a view tree from the compact `VStack` / `Text` / `Button` syntax.
///
/// ```ignore
/// let tree = ame_ui::view! {
///     VStack {
///         Text("Hello, Ame!")
///         Button("クリック")
///     }
/// }.into_tree();
/// ```
#[macro_export]
macro_rules! view {
    (VStack { $($children:tt)* }) => {
        $crate::view::View::VStack($crate::view!(@children [] ; $($children)*))
    };
    (Text($text:expr)) => {
        $crate::view::View::Text(($text).to_string())
    };
    (Button($label:expr)) => {
        $crate::view::View::Button(($label).to_string())
    };
    (@children [$($built:expr,)*] ;) => {
        vec![$($built,)*]
    };
    (@children [$($built:expr,)*] ; Text($text:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::view::View::Text(($text).to_string()),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; Button($label:expr) $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::view::View::Button(($label).to_string()),] ; $($rest)*)
    };
    (@children [$($built:expr,)*] ; VStack { $($nested:tt)* } $($rest:tt)*) => {
        $crate::view!(@children [$($built,)* $crate::view::View::VStack($crate::view!(@children [] ; $($nested)*)),] ; $($rest)*)
    };
}

