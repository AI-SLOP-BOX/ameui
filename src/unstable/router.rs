//! Declarative URL/deep-link router & navigation history stack (`#![forbid(unsafe_code)]`).
//!
//! Supports parameterized routes (`/files/:id`, `/settings/*section`), query
//! parameters (`?tab=audio&zoom=1.5`), synchronous route guards (`Allow`,
//! `Redirect`, `Block`), back/forward history stacks, and `BindingArena` sync.

#![forbid(unsafe_code)]

use crate::retained_tree::{BindingArena, StatePath};
use std::collections::HashMap;

/// Extracted path parameters and query parameters for a matched route.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RouteMatch {
    pub pattern: String,
    pub path: String,
    pub params: HashMap<String, String>,
    pub query: HashMap<String, String>,
}

/// Decision returned by a route guard before committing navigation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RouteGuardDecision {
    Allow,
    Redirect(String),
    Block(String),
}

/// Result of a navigation attempt on [`RouterStack`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NavigationOutcome {
    Navigated(RouteMatch),
    Blocked(String),
    NotFound(String),
}

/// Matches a concrete path + optional query string against a route pattern.
pub fn match_route_pattern(pattern: &str, url: &str) -> Option<RouteMatch> {
    let url = url.split_once('#').map_or(url, |(head, _)| head);
    let (raw_path, raw_query) = match url.split_once('?') {
        Some((p, q)) => (p, Some(q)),
        None => (url, None),
    };
    let clean_path = normalize_path(raw_path);
    let pat_segs: Vec<&str> = pattern.split('/').filter(|s| !s.is_empty()).collect();
    let path_segs: Vec<&str> = clean_path.split('/').filter(|s| !s.is_empty()).collect();

    let mut params = HashMap::new();
    let mut i = 0;
    while i < pat_segs.len() {
        let p = pat_segs[i];
        if let Some(rest_key) = p.strip_prefix('*') {
            if i + 1 != pat_segs.len() {
                return None;
            }
            let joined = path_segs[i..].join("/");
            params.insert(rest_key.to_owned(), joined);
            i = path_segs.len();
            break;
        }
        let &actual = path_segs.get(i)?;
        if let Some(param_key) = p.strip_prefix(':') {
            params.insert(param_key.to_owned(), percent_decode(actual, false));
        } else if p != actual {
            return None;
        }
        i += 1;
    }
    if i != path_segs.len() && !pat_segs.last().is_some_and(|s| s.starts_with('*')) {
        return None;
    }

    let mut query = HashMap::new();
    if let Some(q) = raw_query {
        for pair in q.split('&').filter(|s| !s.is_empty()) {
            let (k, v) = pair.split_once('=').unwrap_or((pair, ""));
            query.insert(percent_decode(k, true), percent_decode(v, true));
        }
    }

    Some(RouteMatch {
        pattern: normalize_path(pattern),
        path: clean_path,
        params,
        query,
    })
}

/// Redacts query-parameter values from a deep-link URL so sensitive tokens
/// (auth codes, session ids, emails) are never emitted to logs.
pub fn redact_url_for_log(url: &str) -> String {
    let without_fragment = url.split_once('#').map_or(url, |(head, _)| head);
    let Some((path, query)) = without_fragment.split_once('?') else {
        return without_fragment.to_owned();
    };
    let mut keys = Vec::new();
    for pair in query.split('&').filter(|s| !s.is_empty()) {
        let key = pair.split_once('=').map_or(pair, |(k, _)| k);
        keys.push(format!("{key}=<redacted>"));
    }
    if keys.is_empty() {
        path.to_owned()
    } else {
        format!("{path}?{}", keys.join("&"))
    }
}

fn percent_decode(raw: &str, plus_as_space: bool) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%'
            && i + 2 < bytes.len()
            && let (Some(high), Some(low)) = (
                (bytes[i + 1] as char).to_digit(16),
                (bytes[i + 2] as char).to_digit(16),
            )
        {
            out.push((high * 16 + low) as u8);
            i += 3;
            continue;
        }
        out.push(if plus_as_space && bytes[i] == b'+' {
            b' '
        } else {
            bytes[i]
        });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn normalize_path(raw: &str) -> String {
    let trimmed = raw.trim();
    let stripped = trimmed
        .strip_prefix("ame://")
        .or_else(|| trimmed.strip_prefix("https://"))
        .or_else(|| trimmed.strip_prefix("http://"))
        .map(|rest| {
            if let Some(idx) = rest.find('/') {
                &rest[idx..]
            } else {
                "/"
            }
        })
        .unwrap_or(trimmed);
    let clean = stripped.trim();
    if clean.is_empty() || clean == "/" {
        "/".to_owned()
    } else {
        format!("/{}", clean.trim_matches('/'))
    }
}

type GuardFn = Box<dyn Fn(&RouteMatch) -> RouteGuardDecision + Send + Sync>;

/// Declarative router with history stack, guards, and `BindingArena` sync.
pub struct RouterStack {
    patterns: Vec<String>,
    guards: Vec<GuardFn>,
    history: Vec<RouteMatch>,
    cursor: usize,
    max_history: usize,
}

impl RouterStack {
    pub fn new(patterns: impl IntoIterator<Item = String>, initial_url: &str) -> Self {
        let patterns: Vec<String> = patterns.into_iter().collect();
        let mut stack = Self {
            patterns,
            guards: Vec::new(),
            history: Vec::new(),
            cursor: 0,
            max_history: 64,
        };
        if let Some(matched) = stack.resolve(initial_url) {
            stack.history.push(matched);
        } else {
            stack.history.push(RouteMatch {
                pattern: "/".to_owned(),
                path: "/".to_owned(),
                params: HashMap::new(),
                query: HashMap::new(),
            });
        }
        stack
    }

    pub fn add_guard(
        &mut self,
        guard: impl Fn(&RouteMatch) -> RouteGuardDecision + Send + Sync + 'static,
    ) {
        self.guards.push(Box::new(guard));
    }

    pub fn current(&self) -> &RouteMatch {
        &self.history[self.cursor]
    }

    pub fn can_go_back(&self) -> bool {
        self.cursor > 0
    }

    pub fn can_go_forward(&self) -> bool {
        self.cursor + 1 < self.history.len()
    }

    pub fn resolve(&self, url: &str) -> Option<RouteMatch> {
        for pat in &self.patterns {
            if let Some(m) = match_route_pattern(pat, url) {
                return Some(m);
            }
        }
        None
    }

    pub fn push(&mut self, url: &str) -> NavigationOutcome {
        self.navigate_internal(url, false)
    }

    pub fn replace(&mut self, url: &str) -> NavigationOutcome {
        self.navigate_internal(url, true)
    }

    fn navigate_internal(&mut self, url: &str, replace: bool) -> NavigationOutcome {
        let matched = match self.resolve_with_guards(url) {
            Ok(matched) => matched,
            Err(outcome) => return outcome,
        };

        if replace {
            self.history[self.cursor] = matched.clone();
        } else {
            self.history.truncate(self.cursor + 1);
            self.history.push(matched.clone());
            if self.history.len() > self.max_history {
                let overflow = self.history.len() - self.max_history;
                self.history.drain(0..overflow);
            }
            self.cursor = self.history.len() - 1;
        }
        NavigationOutcome::Navigated(matched)
    }

    /// Resolves `url` and follows its guard redirects until a guard allows the
    /// candidate or the chain blocks/fails.
    fn resolve_with_guards(&self, url: &str) -> Result<RouteMatch, NavigationOutcome> {
        let mut target_url = url.to_owned();
        let mut redirects = 0;
        loop {
            let Some(candidate) = self.resolve(&target_url) else {
                return Err(NavigationOutcome::NotFound(target_url));
            };
            let mut redirected = None;
            for guard in &self.guards {
                match guard(&candidate) {
                    RouteGuardDecision::Allow => {}
                    RouteGuardDecision::Block(reason) => {
                        return Err(NavigationOutcome::Blocked(reason));
                    }
                    RouteGuardDecision::Redirect(next) => {
                        redirected = Some(next);
                        break;
                    }
                }
            }
            if let Some(next) = redirected {
                redirects += 1;
                if redirects > 8 {
                    return Err(NavigationOutcome::Blocked(
                        "redirect loop detected".to_owned(),
                    ));
                }
                target_url = next;
                continue;
            }
            return Ok(candidate);
        }
    }

    /// Evaluates guards for a stored history entry. Returns `Ok(None)` when the
    /// entry is allowed as-is, `Ok(Some(match))` when the guards redirected it
    /// to a new route, and `Err(())` when the entry is blocked or the redirect
    /// cannot resolve.
    fn traversal_target(&self, target: &RouteMatch) -> Result<Option<RouteMatch>, ()> {
        let mut redirect = None;
        for guard in &self.guards {
            match guard(target) {
                RouteGuardDecision::Allow => {}
                RouteGuardDecision::Block(_) => return Err(()),
                RouteGuardDecision::Redirect(dest) => {
                    redirect = Some(dest);
                    break;
                }
            }
        }
        match redirect {
            None => Ok(None),
            Some(dest) => self.resolve_with_guards(&dest).map(Some).map_err(|_| ()),
        }
    }

    /// Jumps back to the root history entry without discarding forward history.
    pub fn pop_to_root(&mut self) -> Option<&RouteMatch> {
        if self.cursor == 0 {
            return None;
        }
        let target = self.history[0].clone();
        if let Some(redirected) = self.traversal_target(&target).ok()? {
            self.history[0] = redirected;
        }
        self.cursor = 0;
        Some(&self.history[0])
    }

    pub fn go_back(&mut self) -> Option<&RouteMatch> {
        let target_index = self.cursor.checked_sub(1)?;
        let target = self.history[target_index].clone();
        if let Some(redirected) = self.traversal_target(&target).ok()? {
            self.history[target_index] = redirected;
        }
        self.cursor = target_index;
        Some(&self.history[self.cursor])
    }

    pub fn go_forward(&mut self) -> Option<&RouteMatch> {
        let target_index = self.cursor + 1;
        if target_index >= self.history.len() {
            return None;
        }
        let target = self.history[target_index].clone();
        if let Some(redirected) = self.traversal_target(&target).ok()? {
            self.history[target_index] = redirected;
        }
        self.cursor = target_index;
        Some(&self.history[self.cursor])
    }

    /// Synchronizes current route path & pattern into `BindingArena<String>`.
    pub fn sync_to_binding_arena(&self, arena: &mut BindingArena<String>) {
        let cur = self.current();
        let h_path = arena.resolve_or_insert(StatePath::from_dotted("router.path"), String::new());
        let h_pat =
            arena.resolve_or_insert(StatePath::from_dotted("router.pattern"), String::new());
        let _ = arena.set(h_path, cur.path.clone());
        let _ = arena.set(h_pat, cur.pattern.clone());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn route_matching_extracts_params_wildcard_and_query() {
        let m = match_route_pattern("/files/:id", "ame://app/files/42?tab=meta&zoom=2")
            .expect("matches");
        assert_eq!(m.path, "/files/42");
        assert_eq!(m.params.get("id").map(String::as_str), Some("42"));
        assert_eq!(m.query.get("tab").map(String::as_str), Some("meta"));
        assert_eq!(m.query.get("zoom").map(String::as_str), Some("2"));

        let w = match_route_pattern("/settings/*section", "/settings/audio/devices")
            .expect("matches wildcard");
        assert_eq!(
            w.params.get("section").map(String::as_str),
            Some("audio/devices")
        );

        let f = match_route_pattern("/files/:id", "  http://host/files/7?tab=info#section  ")
            .expect("matches trimmed http url with fragment");
        assert_eq!(f.path, "/files/7");
        assert_eq!(f.params.get("id").map(String::as_str), Some("7"));
        assert_eq!(f.query.get("tab").map(String::as_str), Some("info"));
    }

    #[test]
    fn router_stack_supports_guards_redirects_and_history() {
        let mut router = RouterStack::new(
            [
                "/".to_owned(),
                "/login".to_owned(),
                "/admin/:panel".to_owned(),
                "/files/:id".to_owned(),
            ],
            "/",
        );
        router.add_guard(|m| {
            if m.path.starts_with("/admin") {
                RouteGuardDecision::Redirect("/login".to_owned())
            } else {
                RouteGuardDecision::Allow
            }
        });

        let res = router.push("/admin/users");
        assert!(matches!(res, NavigationOutcome::Navigated(ref m) if m.path == "/login"));
        assert!(router.can_go_back());

        router.push("/files/99");
        assert_eq!(router.current().path, "/files/99");
        assert_eq!(router.go_back().unwrap().path, "/login");
        assert_eq!(router.go_forward().unwrap().path, "/files/99");

        let mut arena = BindingArena::new();
        router.sync_to_binding_arena(&mut arena);
        let h_path = arena.resolve_or_insert(StatePath::from_dotted("router.path"), String::new());
        assert_eq!(arena.get(h_path).map(String::as_str), Some("/files/99"));
    }

    #[test]
    fn redact_url_for_log_strips_query_values_and_fragments() {
        assert_eq!(
            redact_url_for_log("ame://app/auth?code=secret123&state=xyz#frag"),
            "ame://app/auth?code=<redacted>&state=<redacted>"
        );
        assert_eq!(redact_url_for_log("/files/42"), "/files/42");
    }
}

#[cfg(test)]
mod wildcard_and_guard_tests {
    use super::*;

    #[test]
    fn rejects_non_terminal_wildcard_and_guards_history_traversal() {
        assert!(match_route_pattern("/files/*path/edit", "/files/read").is_none());
        let mut r = RouterStack::new(["/home".into(), "/detail".into()], "/home");
        r.push("/detail");
        r.go_back();
        r.add_guard(|m| {
            if m.path == "/detail" {
                RouteGuardDecision::Block("closed".into())
            } else {
                RouteGuardDecision::Allow
            }
        });
        assert!(matches!(r.push("/detail"), NavigationOutcome::Blocked(_)));
        assert!(r.go_forward().is_none());
    }

    #[test]
    fn history_traversal_follows_redirect_guards() {
        let mut back =
            RouterStack::new(["/home".into(), "/detail".into(), "/login".into()], "/home");
        back.push("/detail");
        back.add_guard(|m| {
            if m.path == "/home" {
                RouteGuardDecision::Redirect("/login".into())
            } else {
                RouteGuardDecision::Allow
            }
        });
        assert_eq!(back.go_back().expect("redirect navigates").path, "/login");

        let mut root =
            RouterStack::new(["/home".into(), "/detail".into(), "/login".into()], "/home");
        root.push("/detail");
        root.add_guard(|m| {
            if m.path == "/home" {
                RouteGuardDecision::Redirect("/login".into())
            } else {
                RouteGuardDecision::Allow
            }
        });
        assert_eq!(
            root.pop_to_root().expect("redirect navigates").path,
            "/login"
        );
    }

    #[test]
    fn history_traversal_redirects_land_on_the_redirected_entry_and_move_the_cursor() {
        // Back onto a guarded entry redirects to /login and must land the
        // cursor on that redirected entry instead of overwriting the current
        // page and leaving "back" stuck.
        let mut back =
            RouterStack::new(["/home".into(), "/detail".into(), "/login".into()], "/home");
        back.push("/detail");
        back.add_guard(|m| {
            if m.path == "/home" {
                RouteGuardDecision::Redirect("/login".into())
            } else {
                RouteGuardDecision::Allow
            }
        });
        assert_eq!(back.go_back().expect("redirect navigates").path, "/login");
        assert!(!back.can_go_back(), "cursor moved back onto the redirected entry");
        assert!(back.can_go_forward());
        assert_eq!(back.go_forward().expect("restores detail").path, "/detail");

        // Forward onto a guarded entry redirects to /login and consumes the
        // forward step instead of rewriting the current entry and looping.
        let mut forward =
            RouterStack::new(["/home".into(), "/detail".into(), "/login".into()], "/home");
        forward.push("/detail");
        assert!(forward.go_back().is_some());
        forward.add_guard(|m| {
            if m.path == "/detail" {
                RouteGuardDecision::Redirect("/login".into())
            } else {
                RouteGuardDecision::Allow
            }
        });
        assert_eq!(
            forward.go_forward().expect("redirect navigates").path,
            "/login"
        );
        assert!(!forward.can_go_forward(), "forward moved onto the redirected entry");
        assert_eq!(forward.go_back().expect("restores home").path, "/home");

        // pop_to_root redirects the root entry in place while keeping the
        // retained forward branch.
        let mut root =
            RouterStack::new(["/home".into(), "/detail".into(), "/login".into()], "/home");
        root.push("/detail");
        root.add_guard(|m| {
            if m.path == "/home" {
                RouteGuardDecision::Redirect("/login".into())
            } else {
                RouteGuardDecision::Allow
            }
        });
        assert_eq!(root.pop_to_root().expect("redirect navigates").path, "/login");
        assert!(!root.can_go_back());
        assert_eq!(root.go_forward().expect("retained forward branch").path, "/detail");
    }
}
