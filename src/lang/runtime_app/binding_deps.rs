//! Per-view binding dependency index, refined by [`crate::diff_update`].
//!
//! `AmeRuntime` already keeps a flat set of binding names read by the most
//! recent tree build. That is enough to decide *whether* anything changed, but
//! not *which* views are affected. This module gathers the dependency
//! declarations carried by the built [`ViewTree`] itself (each tracked node
//! records the state cells it read), maps those cells back to their binding
//! names, and feeds the rows to [`crate::diff_update::affected_views`]. The
//! nested-field rule in [`crate::diff_update::binding_dep_matches`] then keeps
//! unrelated views out of the affected set.
//!
//! Lowering paths that do not attach per-node dependencies keep their existing
//! conservative behaviour: the flat binding set is still consulted by the
//! invalidation entry point, so this refinement can only narrow the decision,
//! never miss an invalidation.

use std::collections::BTreeSet;

use crate::lang::AmeRuntime;
#[cfg(test)]
use crate::state::binding_invalidation::register_binding_name;
use crate::state::binding_invalidation::with_binding_names;
use crate::view::{ViewNode, ViewTree};

/// Collects `(view id, declared binding names)` rows from a built tree.
///
/// Keys are the transient `ViewId.0` values; `affected_views` needs `Ord`, and
/// the numeric id is stable for the lifetime of the snapshot being inspected.
#[allow(dead_code)]
pub fn view_binding_rows(tree: &ViewTree) -> Vec<(u64, Vec<String>)> {
    fn walk(
        node: &ViewNode,
        registry: &std::collections::HashMap<crate::state::StateId, String>,
        rows: &mut Vec<(u64, Vec<String>)>,
    ) {
        if !node.dependencies.is_empty() {
            let declared: Vec<String> = node
                .dependencies
                .iter()
                .filter_map(|id| registry.get(id).cloned())
                .collect();
            if !declared.is_empty() {
                rows.push((node.id.0, declared));
            }
        }
        for child in &node.children {
            walk(child, registry, rows);
        }
    }
    let mut rows = Vec::new();
    with_binding_names(|registry| walk(&tree.root, registry, &mut rows));
    rows
}

/// Ids of views whose declared bindings are touched by `changed`.
///
/// Walks the tree under a single registry lock and matches borrowed `&str`
/// dependency names directly, avoiding per-node `Vec<String>` allocations and
/// `String` clones on every binding update (#724).
pub fn affected_views_in_tree(tree: &ViewTree, changed: &[String]) -> BTreeSet<u64> {
    fn walk(
        node: &ViewNode,
        registry: &std::collections::HashMap<crate::state::StateId, String>,
        changed: &[String],
        affected: &mut BTreeSet<u64>,
    ) {
        if !node.dependencies.is_empty() {
            let hit = node.dependencies.iter().any(|id| {
                registry.get(id).is_some_and(|dep| {
                    changed
                        .iter()
                        .any(|c| crate::diff_update::binding_dep_matches(dep, c))
                })
            });
            if hit {
                affected.insert(node.id.0);
            }
        }
        for child in &node.children {
            walk(child, registry, changed, affected);
        }
    }
    if changed.is_empty() {
        return BTreeSet::new();
    }
    let mut affected = BTreeSet::new();
    with_binding_names(|registry| walk(&tree.root, registry, changed, &mut affected));
    affected
}

/// Returns `true` as soon as any view in `tree` depends on one of `changed`.
///
/// Mirrors [`affected_views_in_tree`] under a single registry lock, but
/// short-circuits on the first matching node without allocating a `BTreeSet` (#724).
pub fn any_view_affected_in_tree(tree: &ViewTree, changed: &[String]) -> bool {
    fn walk(
        node: &ViewNode,
        registry: &std::collections::HashMap<crate::state::StateId, String>,
        changed: &[String],
    ) -> bool {
        if !node.dependencies.is_empty()
            && node.dependencies.iter().any(|id| {
                registry.get(id).is_some_and(|dep| {
                    changed
                        .iter()
                        .any(|c| crate::diff_update::binding_dep_matches(dep, c))
                })
            })
        {
            return true;
        }
        node.children
            .iter()
            .any(|child| walk(child, registry, changed))
    }
    if changed.is_empty() {
        return false;
    }
    with_binding_names(|registry| walk(&tree.root, registry, changed))
}

impl AmeRuntime {
    /// Views in the cached tree affected by a set of binding changes.
    ///
    /// Returns an empty set when no tree has been built yet. Unrelated changes
    /// leave the set empty, so hosts can use it as a precise invalidation hint.
    pub fn affected_views_for_bindings(&self, changed: &[String]) -> BTreeSet<u64> {
        let guard = self.cached_view_tree.borrow();
        let Some(tree) = guard.as_ref() else {
            return BTreeSet::new();
        };
        affected_views_in_tree(tree, changed)
    }

    /// Zero-allocation short-circuit check matching [`Self::affected_views_for_bindings`].
    pub(crate) fn has_affected_views_for_bindings(&self, changed: &[String]) -> bool {
        let guard = self.cached_view_tree.borrow();
        let Some(tree) = guard.as_ref() else {
            return false;
        };
        any_view_affected_in_tree(tree, changed)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::compile;
    use crate::state::StateContext;
    use crate::view::{View, ViewKind};
    use std::sync::Arc;

    const PROBE: &str = r#"
app BindingDepProbe {
  window { title: "T" size: 320, 240 min_size: 240, 160 }
  bind probe: Int = 0;
  view { Text("{probe}") }
}
"#;

    fn tracked(id: crate::state::StateId, text: &str) -> View {
        View::Tracked {
            view: Box::new(View::Text(text.to_owned())),
            dependencies: vec![id],
        }
    }

    fn text_ids(node: &ViewNode, text: &str, out: &mut Vec<u64>) {
        if matches!(&node.kind, ViewKind::Text(value) if value == text) {
            out.push(node.id.0);
        }
        for child in &node.children {
            text_ids(child, text, out);
        }
    }

    #[test]
    fn binding_change_marks_exactly_the_dependent_views() {
        let context = StateContext::default();
        let name = context.state(0);
        let age = context.state(0);
        let username = context.state(0);
        register_binding_name(name.id(), "user.name");
        register_binding_name(age.id(), "user.age");
        register_binding_name(username.id(), "username");

        let tree = View::VStack(vec![
            tracked(name.id(), "name-view"),
            tracked(age.id(), "age-view"),
            tracked(username.id(), "username-view"),
            View::Text("static-view".to_owned()),
        ])
        .build()
        .expect("tracked tree builds")
        .tree;

        let mut ids = Vec::new();
        text_ids(&tree.root, "name-view", &mut ids);
        let name_id = ids[0];
        ids.clear();
        text_ids(&tree.root, "age-view", &mut ids);
        let age_id = ids[0];
        ids.clear();
        text_ids(&tree.root, "username-view", &mut ids);
        let username_id = ids[0];

        let runtime = compile("binding_dep_probe.ame", PROBE).expect("probe compiles");
        *runtime.cached_view_tree.borrow_mut() = Some(Arc::new(tree));

        // A leaf change affects only the view that declared that exact path.
        assert_eq!(
            runtime.affected_views_for_bindings(&["user.name".to_owned()]),
            [name_id].into_iter().collect()
        );
        // An ancestor change reaches both nested-field views, but never the
        // plain `username` binding (no dot boundary).
        assert_eq!(
            runtime.affected_views_for_bindings(&["user".to_owned()]),
            [name_id, age_id].into_iter().collect()
        );
        assert_eq!(
            runtime.affected_views_for_bindings(&["nothing".to_owned()]),
            BTreeSet::new()
        );

        assert!(!runtime.has_affected_views_for_bindings(&["nothing".to_owned()]));
        assert!(runtime.has_affected_views_for_bindings(&["user.name".to_owned()]));
        assert!(runtime.has_affected_views_for_bindings(&["user".to_owned()]));

        // The same computation drives real invalidation on a binding update.
        runtime.invalidate_view_tree_for_bindings(&["nothing".to_owned()]);
        assert!(
            runtime.cached_view_tree.borrow().is_some(),
            "unrelated binding must keep the cached tree"
        );
        runtime.invalidate_view_tree_for_bindings(&["user.name".to_owned()]);
        assert!(
            runtime.cached_view_tree.borrow().is_none(),
            "dependent binding must invalidate the cached tree"
        );
        let _ = username_id;
    }
}
