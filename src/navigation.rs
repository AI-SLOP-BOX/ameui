//! Route history for multi-screen desktop applications.
//!
//! `NavigationStack` owns only route values. Applications can keep it in
//! `State<NavigationStack<Route>>` and use the current route to build their
//! declarative view tree.

/// A back/forward history with browser-like push and replace semantics.
///
/// Navigating after going back discards the forward branch. Route values are
/// generic so an application can use an enum instead of stringly typed paths.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NavigationStack<Route> {
    routes: Vec<Route>,
    entry_identities: Vec<u64>,
    current: usize,
    direction: PageTransitionDirection,
    transition_from: Option<usize>,
    next_entry_identity: u64,
}

/// Horizontal page travel direction for the latest history change.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PageTransitionDirection {
    /// The new page enters from the right; the old page exits to the left.
    #[default]
    Forward,
    /// The new page enters from the left; the old page exits to the right.
    Backward,
}

impl PageTransitionDirection {
    /// Returns `(outgoing_page_offset, incoming_page_offset)` for a forward
    /// or backward horizontal page transition.
    pub fn offsets(self, page_width: u32) -> (i32, i32) {
        let width = page_width.min(32_768) as i32;
        match self {
            Self::Forward => (-width, width),
            Self::Backward => (width, -width),
        }
    }
}

impl<Route> NavigationStack<Route> {
    /// Starts history at `initial`.
    pub fn new(initial: Route) -> Self {
        Self {
            routes: vec![initial],
            entry_identities: vec![0],
            current: 0,
            direction: PageTransitionDirection::Forward,
            transition_from: None,
            next_entry_identity: 1,
        }
    }

    /// The currently displayed route.
    pub fn current(&self) -> &Route {
        &self.routes[self.current]
    }

    /// Direction to use when animating the most recent history change.
    pub fn transition_direction(&self) -> PageTransitionDirection {
        self.direction
    }

    /// The current route and every route before it, suitable for breadcrumbs.
    pub fn breadcrumbs(&self) -> &[Route] {
        &self.routes[..=self.current]
    }

    /// All routes in history, including the forward branch when one exists.
    /// This is useful when keeping page views mounted for animated transitions.
    pub fn routes(&self) -> &[Route] {
        &self.routes
    }

    /// Index of the current route in [`Self::routes`].
    pub fn current_index(&self) -> usize {
        self.current
    }

    /// Stable identity of a history entry, independent of its route value.
    /// Two entries may contain equal routes while still representing distinct
    /// pages with independent view state and transition identities.
    pub fn entry_identity(&self, index: usize) -> Option<u64> {
        self.entry_identities.get(index).copied()
    }

    /// Previous current-route index before the latest successful navigation.
    pub fn transition_from_index(&self) -> Option<usize> {
        self.transition_from
    }

    /// Whether a previous route is available.
    pub fn can_go_back(&self) -> bool {
        self.current > 0
    }

    /// Whether a route in the discarded-future branch is available.
    pub fn can_go_forward(&self) -> bool {
        self.current + 1 < self.routes.len()
    }

    /// Pushes a route and discards any forward history.
    pub fn push(&mut self, route: Route) {
        let identity = self.allocate_entry_identity();
        self.transition_from = Some(self.current);
        self.routes.truncate(self.current + 1);
        self.entry_identities.truncate(self.current + 1);
        self.routes.push(route);
        self.entry_identities.push(identity);
        self.current = self.routes.len() - 1;
        self.direction = PageTransitionDirection::Forward;
    }

    /// Replaces the current route without adding a history entry.
    pub fn replace(&mut self, route: Route) {
        let identity = self.allocate_entry_identity();
        self.routes[self.current] = route;
        self.entry_identities[self.current] = identity;
        self.transition_from = None;
    }

    /// Moves to the previous route. Returns `false` when already at the start.
    pub fn back(&mut self) -> bool {
        if !self.can_go_back() {
            return false;
        }
        self.current -= 1;
        self.transition_from = Some(self.current + 1);
        self.direction = PageTransitionDirection::Backward;
        true
    }

    /// Moves to the next route. Returns `false` when already at the end.
    pub fn forward(&mut self) -> bool {
        if !self.can_go_forward() {
            return false;
        }
        self.current += 1;
        self.transition_from = Some(self.current - 1);
        self.direction = PageTransitionDirection::Forward;
        true
    }

    /// Navigates to an earlier breadcrumb without creating a new history entry.
    pub fn pop_to(&mut self, index: usize) -> bool {
        if index >= self.current {
            return false;
        }
        self.transition_from = Some(self.current);
        self.current = index;
        self.direction = PageTransitionDirection::Backward;
        true
    }

    /// Stable identity of the currently displayed history entry.
    pub fn current_entry_identity(&self) -> u64 {
        self.entry_identities[self.current]
    }

    /// Finds the history index matching a stable entry identity, if retained.
    pub fn index_of_identity(&self, identity: u64) -> Option<usize> {
        self.entry_identities
            .iter()
            .position(|&entry_id| entry_id == identity)
    }

    /// Pops back to an earlier entry identified by its stable entry identity.
    pub fn pop_to_identity(&mut self, identity: u64) -> bool {
        let Some(index) = self.index_of_identity(identity) else {
            return false;
        };
        self.pop_to(index)
    }

    /// Exports routes and the active index for bounded state restoration.
    pub fn snapshot(&self) -> (Vec<Route>, usize)
    where
        Route: Clone,
    {
        (self.routes.clone(), self.current)
    }

    /// Restores a stack from a persisted snapshot, rejecting empty or
    /// out-of-bounds payloads cleanly.
    pub fn restore_snapshot(routes: Vec<Route>, current: usize) -> Option<Self> {
        if routes.is_empty() || current >= routes.len() {
            return None;
        }
        let len = routes.len();
        let entry_identities: Vec<u64> = (0..len as u64).collect();
        Some(Self {
            routes,
            entry_identities,
            current,
            direction: PageTransitionDirection::Forward,
            transition_from: None,
            next_entry_identity: len as u64,
        })
    }

    /// Clears history and makes `route` the only current entry.
    pub fn reset(&mut self, route: Route) {
        let identity = self.allocate_entry_identity();
        self.routes.clear();
        self.routes.push(route);
        self.entry_identities.clear();
        self.entry_identities.push(identity);
        self.current = 0;
        self.direction = PageTransitionDirection::Forward;
        self.transition_from = None;
    }

    /// Discards routes before the current route while keeping the current
    /// route and any forward history intact.
    ///
    /// This is useful when an application wants to release old page state
    /// without resetting the route currently shown to the user. The current
    /// route becomes the first entry, so `can_go_back()` returns `false`.
    pub fn discard_back_history(&mut self) {
        if self.current == 0 {
            return;
        }
        let discarded = self.current;
        self.routes.drain(..discarded);
        self.entry_identities.drain(..discarded);
        // A back transition points into the retained forward branch. Rebase
        // that index along with the route arrays so the outgoing page remains
        // mounted until the view's existing transition animation settles.
        let transition_from = self
            .transition_from
            .and_then(|index| index.checked_sub(discarded));
        self.current = 0;
        self.transition_from = transition_from;
        if self.transition_from.is_none() {
            self.direction = PageTransitionDirection::Forward;
        }
    }

    /// Number of routes in the current history, including any forward branch.
    pub fn history_len(&self) -> usize {
        self.routes.len()
    }

    fn allocate_entry_identity(&mut self) -> u64 {
        let identity = self.next_entry_identity;
        self.next_entry_identity = self.next_entry_identity.wrapping_add(1);
        identity
    }
}

#[cfg(test)]
mod tests {
    use super::NavigationStack;

    #[test]
    fn back_forward_and_breadcrumbs_track_the_current_route() {
        let mut navigation = NavigationStack::new("home");
        navigation.push("projects");
        navigation.push("project/ame");

        assert_eq!(
            navigation.breadcrumbs(),
            &["home", "projects", "project/ame"]
        );
        assert!(navigation.back());
        assert_eq!(navigation.current(), &"projects");
        assert!(navigation.can_go_forward());
        assert_eq!(navigation.breadcrumbs(), &["home", "projects"]);
        assert!(navigation.forward());
        assert_eq!(navigation.current(), &"project/ame");
        assert!(!navigation.forward());
    }

    #[test]
    fn pushing_after_back_discards_the_forward_branch() {
        let mut navigation = NavigationStack::new("home");
        navigation.push("projects");
        navigation.push("project/ame");
        assert!(navigation.back());

        navigation.push("settings");

        assert_eq!(navigation.current(), &"settings");
        assert_eq!(navigation.history_len(), 3);
        assert!(!navigation.can_go_forward());
        assert!(navigation.back());
        assert_eq!(navigation.current(), &"projects");
    }

    #[test]
    fn replace_pop_to_and_reset_keep_history_invariants() {
        let mut navigation = NavigationStack::new("home");
        navigation.push("projects");
        navigation.push("project/ame");
        navigation.replace("project/kagari");
        assert_eq!(navigation.current(), &"project/kagari");

        assert!(navigation.pop_to(0));
        assert_eq!(navigation.breadcrumbs(), &["home"]);
        assert!(!navigation.pop_to(2));
        assert!(!navigation.can_go_back());
        assert!(navigation.can_go_forward());

        navigation.reset("welcome");
        assert_eq!(navigation.current(), &"welcome");
        assert_eq!(navigation.history_len(), 1);
        assert!(!navigation.can_go_back());
        assert!(!navigation.can_go_forward());
    }

    #[test]
    fn navigation_direction_provides_opposite_page_offsets() {
        let mut navigation = NavigationStack::new("home");
        assert_eq!(navigation.transition_direction().offsets(800), (-800, 800));
        navigation.push("details");
        assert_eq!(navigation.transition_direction().offsets(800), (-800, 800));
        navigation.back();
        assert_eq!(navigation.transition_direction().offsets(800), (800, -800));
        assert_eq!(navigation.transition_from_index(), Some(1));
        assert_eq!(navigation.routes(), &["home", "details"]);
        assert_eq!(navigation.current_index(), 0);
    }

    #[test]
    fn equal_routes_have_distinct_entry_identities_across_branches_and_replacements() {
        let mut navigation = NavigationStack::new("same");
        let initial = navigation.entry_identity(0).unwrap();
        navigation.push("same");
        let second = navigation.entry_identity(1).unwrap();
        assert_ne!(initial, second);

        assert!(navigation.back());
        navigation.push("same");
        let branch = navigation.entry_identity(1).unwrap();
        assert_ne!(second, branch, "a discarded branch must not reuse its key");

        navigation.replace("same");
        let replaced = navigation.entry_identity(1).unwrap();
        assert_ne!(branch, replaced, "replacement represents a new page state");
        assert!(navigation.entry_identity(2).is_none());
        assert_eq!(navigation.routes(), &["same", "same"]);
    }

    #[test]
    fn deep_history_and_repeated_self_routes_keep_indices_and_breadcrumbs_valid() {
        let mut navigation = NavigationStack::new("same".to_owned());
        for _ in 0..10_000 {
            navigation.push("same".to_owned());
        }

        assert_eq!(navigation.history_len(), 10_001);
        assert_eq!(navigation.current_index(), 10_000);
        assert_eq!(navigation.breadcrumbs().len(), 10_001);
        assert!(navigation.back());
        assert_eq!(navigation.current_index(), 9_999);
        assert!(navigation.forward());
        assert_eq!(navigation.current_index(), 10_000);

        for _ in 0..5_000 {
            assert!(navigation.back());
        }
        assert_eq!(navigation.current_index(), 5_000);
        assert_eq!(navigation.breadcrumbs().len(), 5_001);
        navigation.push("branch".to_owned());

        assert_eq!(navigation.current(), "branch");
        assert_eq!(navigation.history_len(), 5_002);
        assert_eq!(navigation.current_index(), 5_001);
        assert!(!navigation.can_go_forward());
        assert_eq!(
            navigation.breadcrumbs().last().map(String::as_str),
            Some("branch")
        );
    }

    #[test]
    fn replace_after_back_keeps_future_history_but_updates_current_breadcrumb() {
        let mut navigation = NavigationStack::new("home");
        navigation.push("projects");
        navigation.push("details");
        assert!(navigation.back());
        navigation.replace("settings");

        assert_eq!(navigation.current(), &"settings");
        assert_eq!(navigation.breadcrumbs(), &["home", "settings"]);
        assert_eq!(navigation.routes(), &["home", "settings", "details"]);
        assert!(navigation.can_go_forward());
        assert!(navigation.forward());
        assert_eq!(navigation.current(), &"details");
    }

    #[test]
    fn discarding_back_history_keeps_current_and_forward_routes() {
        let mut navigation = NavigationStack::new("home");
        navigation.push("projects");
        navigation.push("details");
        navigation.push("settings");
        assert!(navigation.back());

        navigation.discard_back_history();

        assert_eq!(navigation.current(), &"details");
        assert_eq!(navigation.routes(), &["details", "settings"]);
        assert_eq!(navigation.breadcrumbs(), &["details"]);
        assert_eq!(navigation.current_index(), 0);
        assert_eq!(navigation.history_len(), 2);
        assert!(!navigation.can_go_back());
        assert!(navigation.can_go_forward());
        assert_eq!(navigation.transition_from_index(), Some(1));
        assert_eq!(
            navigation.transition_direction(),
            super::PageTransitionDirection::Backward
        );
        assert_eq!(
            navigation.routes()[navigation.transition_from_index().unwrap()],
            "settings"
        );
        assert!(!navigation.back());
        assert!(navigation.forward());
        assert_eq!(navigation.current(), &"settings");
    }

    #[test]
    fn discarding_history_rebases_a_retained_outgoing_page_and_drops_removed_sources() {
        let mut navigation = NavigationStack::new("home");
        navigation.push("projects");
        navigation.push("details");
        navigation.push("settings");
        assert!(navigation.back());
        assert!(navigation.back());
        assert_eq!(navigation.current(), &"projects");
        assert_eq!(navigation.transition_from_index(), Some(2));

        navigation.discard_back_history();

        assert_eq!(navigation.routes(), &["projects", "details", "settings"]);
        assert_eq!(navigation.transition_from_index(), Some(1));
        assert_eq!(navigation.routes()[1], "details");
        assert_eq!(
            navigation.transition_direction(),
            super::PageTransitionDirection::Backward
        );

        navigation.push("welcome");
        assert_eq!(navigation.transition_from_index(), Some(0));
        navigation.discard_back_history();
        assert_eq!(navigation.routes(), &["welcome"]);
        assert_eq!(navigation.transition_from_index(), None);
    }

    #[test]
    fn discarding_back_history_at_the_first_route_is_a_noop() {
        let mut navigation = NavigationStack::new("home");
        navigation.discard_back_history();

        assert_eq!(navigation.routes(), &["home"]);
        assert_eq!(navigation.current(), &"home");
        assert_eq!(navigation.history_len(), 1);
    }

    #[test]
    fn pop_to_current_is_noop_and_snapshot_round_trips_safely() {
        let mut nav = NavigationStack::new("home");
        nav.push("list");
        let list_id = nav.current_entry_identity();
        nav.push("detail");

        assert!(!nav.pop_to(2));
        assert_eq!(nav.transition_from_index(), Some(1));
        assert!(nav.pop_to_identity(list_id));
        assert_eq!(nav.current(), &"list");
        assert!(!nav.pop_to_identity(999_999));

        let (routes, current) = nav.snapshot();
        let restored = NavigationStack::restore_snapshot(routes, current).expect("valid snapshot");
        assert_eq!(restored.current(), &"list");
        assert_eq!(restored.history_len(), 3);
        assert!(NavigationStack::<&str>::restore_snapshot(Vec::new(), 0).is_none());
        assert!(NavigationStack::restore_snapshot(vec!["home"], 5).is_none());
    }
}
