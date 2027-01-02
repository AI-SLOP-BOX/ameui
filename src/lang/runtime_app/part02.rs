pub use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocaleParityIssue {
    pub locale: String,
    pub missing_keys: Vec<String>,
    pub extra_keys: Vec<String>,
    pub kind_mismatches: Vec<String>,
    pub placeholder_mismatches: Vec<String>,
}

impl LocaleParityIssue {
    pub fn is_empty(&self) -> bool {
        self.missing_keys.is_empty()
            && self.extra_keys.is_empty()
            && self.kind_mismatches.is_empty()
            && self.placeholder_mismatches.is_empty()
    }

    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if !self.missing_keys.is_empty() {
            parts.push(format!("missing: {}", self.missing_keys.join(", ")));
        }
        if !self.extra_keys.is_empty() {
            parts.push(format!("extra: {}", self.extra_keys.join(", ")));
        }
        if !self.kind_mismatches.is_empty() {
            parts.push(format!(
                "kind mismatch (plain vs plural): {}",
                self.kind_mismatches.join(", ")
            ));
        }
        if !self.placeholder_mismatches.is_empty() {
            parts.push(format!(
                "placeholder mismatch: {}",
                self.placeholder_mismatches.join(", ")
            ));
        }
        format!("locale `{}` {}", self.locale, parts.join("; "))
    }
}

fn collect_template_placeholders(template: &str, out: &mut std::collections::BTreeSet<String>) {
    let mut remainder = template;
    while let Some(start) = remainder.find('{') {
        let after_open = &remainder[start + 1..];
        if let Some(stripped) = after_open.strip_prefix('{') {
            remainder = stripped;
            continue;
        }
        let Some(end) = after_open.find('}') else {
            break;
        };
        let placeholder = after_open[..end].trim();
        let (name, _) = placeholder.split_once(':').unwrap_or((placeholder, ""));
        let name = name.trim();
        if !name.is_empty() {
            out.insert(name.to_owned());
        }
        remainder = &after_open[end + 1..];
    }
}

fn entry_placeholders(entry: &crate::lang::TranslationEntry) -> std::collections::BTreeSet<String> {
    let mut out = std::collections::BTreeSet::new();
    for template in entry.templates() {
        collect_template_placeholders(template, &mut out);
    }
    out
}

impl AmeRuntime {
    /// Checks bidirectional key, kind (plain vs plural), and placeholder parity
    /// between the fallback locale and every other declared locale catalog.
    pub fn check_locale_parity(&self) -> Vec<LocaleParityIssue> {
        let Some(fallback_locale) = self.translation_fallback_locale.as_deref() else {
            return Vec::new();
        };
        let Some(fallback_entries) = self.translations.get(fallback_locale) else {
            return Vec::new();
        };
        let mut fallback_keys: Vec<&str> = fallback_entries.keys().map(String::as_str).collect();
        fallback_keys.sort_unstable();
        let mut locales: Vec<&str> = self
            .translations
            .keys()
            .map(String::as_str)
            .filter(|locale| *locale != fallback_locale)
            .collect();
        locales.sort_unstable();
        let mut issues = Vec::new();
        for locale in locales {
            let entries = &self.translations[locale];
            let missing_keys: Vec<String> = fallback_keys
                .iter()
                .filter(|key| !entries.contains_key(**key))
                .map(|key| (*key).to_owned())
                .collect();
            let mut extra_keys: Vec<String> = entries
                .keys()
                .filter(|key| !fallback_entries.contains_key(key.as_str()))
                .cloned()
                .collect();
            extra_keys.sort_unstable();

            let mut kind_mismatches = Vec::new();
            let mut placeholder_mismatches = Vec::new();
            for key in &fallback_keys {
                let Some(loc_entry) = entries.get(*key) else {
                    continue;
                };
                let fb_entry = &fallback_entries[*key];
                let same_kind = matches!(
                    (fb_entry, loc_entry),
                    (
                        crate::lang::TranslationEntry::Plain(_),
                        crate::lang::TranslationEntry::Plain(_)
                    ) | (
                        crate::lang::TranslationEntry::Plural(_),
                        crate::lang::TranslationEntry::Plural(_)
                    )
                );
                if !same_kind {
                    kind_mismatches.push((*key).to_owned());
                    continue;
                }
                if entry_placeholders(fb_entry) != entry_placeholders(loc_entry) {
                    placeholder_mismatches.push((*key).to_owned());
                }
            }
            let issue = LocaleParityIssue {
                locale: locale.to_owned(),
                missing_keys,
                extra_keys,
                kind_mismatches,
                placeholder_mismatches,
            };
            if !issue.is_empty() {
                issues.push(issue);
            }
        }
        issues
    }
    /// Catalog locales this runtime can serve, paired with their exact
    /// declaration keys. The key is kept because `.ame` translation lookups
    /// index the catalog map by the original string, not by a parsed tag.
    pub(crate) fn translation_catalog_keys(&self) -> Vec<(crate::app::Locale, String)> {
        self.translations
            .keys()
            .filter_map(|key| {
                crate::app::preferred_locales(Some(key))
                    .into_iter()
                    .next()
                    .map(|locale| (locale, key.clone()))
            })
            .collect()
    }

    /// Catalog locales available for host locale negotiation.
    pub fn catalog_locales(&self) -> Vec<crate::app::Locale> {
        self.translation_catalog_keys()
            .into_iter()
            .map(|(locale, _)| locale)
            .collect()
    }

    /// Locale used when no catalog matches the host preference: the declared
    /// translations fallback, or `en` when the app declares no translations.
    pub fn locale_default(&self) -> crate::app::Locale {
        self.translation_fallback_locale
            .as_deref()
            .and_then(|tag| crate::app::preferred_locales(Some(tag)).into_iter().next())
            .unwrap_or_else(|| crate::app::Locale::parse("en").expect("static tag parses"))
    }

    /// The locale negotiated from `WindowConfig::locale` against declared
    /// catalogs. `None` when the host declared no preference, so existing apps
    /// keep their declared locale binding untouched.
    pub fn resolved_locale(&self) -> Option<crate::app::Locale> {
        let preference = self.window.locale.as_deref()?;
        crate::app::negotiate_locale(
            Some(preference),
            &self.catalog_locales(),
            self.locale_default(),
        )
    }

    /// Ask the native event loop to re-sync `App::native_menus()` when a live
    /// window manager exists. Headless runtimes have no manager, so this is a
    /// no-op there.
    pub(crate) fn request_native_menu_refresh(&self) {
        if let Some(manager) = &self.window_manager {
            let _ = manager.refresh_native_menus();
        }
    }

    /// Apply the host's locale preference to the declared `translations` binding.
    ///
    /// This is the bridge from locale negotiation to the existing `.ame` text
    /// substitution path: the negotiated catalog key is written into the same
    /// String binding that `{t.key}` lowering reads. Returns the written key.
    pub fn apply_host_locale(&mut self) -> Option<String> {
        let resolved = self.resolved_locale()?;
        let key = self
            .translation_catalog_keys()
            .into_iter()
            .find(|(locale, _)| *locale == resolved)
            .map(|(_, key)| key)
            .unwrap_or_else(|| resolved.to_tag());
        if let Some(binding) = self.translation_locale_binding.clone() {
            match self.set_binding(&binding, Value::String(key.clone())) {
                Ok(()) => Some(key),
                Err(error) => {
                    eprintln!("ame: could not apply host locale preference: {error}");
                    None
                }
            }
        } else if let Some(prev) = self.translation_literal_locale.as_deref() {
            if prev != key {
                self.translation_literal_locale = Some(key.clone());
                self.component_memo.borrow_mut().clear();
                self.invalidate_view_tree();
                self.request_native_menu_refresh();
            }
            Some(key)
        } else {
            None
        }
    }

    /// Set the host locale preference at runtime and apply it immediately.
    /// Passing `None` restores the runtime's declared default locale.
    pub fn set_locale_preference(&mut self, preference: impl Into<String>) -> Option<String> {
        self.window.locale = Some(preference.into());
        self.apply_host_locale()
    }

    /// Apply an explicitly configured host locale when present; otherwise
    /// discover the real OS preferred locales (environment/locale files on
    /// Unix, `NSLocale` on macOS, user UI languages on Windows) and negotiate
    /// them against the declared catalogs.
    pub fn apply_os_locale(&mut self) -> Option<String> {
        if self.window.locale.is_some() {
            return self.apply_host_locale();
        }
        let preferred = crate::platform::preferred_locales();
        if preferred.is_empty() {
            let locale = crate::locale_negotiation::discover_os_locale_from_env(|key| {
                std::env::var(key).ok()
            })?;
            return self.set_locale_preference(locale.to_tag());
        }
        self.apply_preferred_locales(&preferred, None)
    }

    /// Negotiates ordered OS preferred locales against declared translation catalogs,
    /// honoring an explicit user override ahead of OS preferences (#1269).
    ///
    /// Updates only the locale binding / literal locale without resetting unrelated
    /// navigation or input state bindings.
    pub fn apply_preferred_locales(
        &mut self,
        os_preferred: &[String],
        explicit_override: Option<&str>,
    ) -> Option<String> {
        if let Some(tag) = explicit_override.map(str::trim).filter(|s| !s.is_empty()) {
            return self.set_locale_preference(tag);
        }
        let catalog = self.catalog_locales();
        let default = self.locale_default();
        for raw in os_preferred {
            let candidate = raw.trim();
            if candidate.is_empty() {
                continue;
            }
            if let Some(matched) =
                crate::app::negotiate_locale(Some(candidate), &catalog, default.clone())
                && catalog.contains(&matched)
            {
                let lang_match = crate::app::preferred_locales(Some(candidate))
                    .into_iter()
                    .next()
                    .is_some_and(|pref| pref.language() == matched.language());
                if lang_match {
                    return self.set_locale_preference(candidate);
                }
            }
        }
        os_preferred
            .iter()
            .map(|s| s.trim())
            .find(|s| !s.is_empty())
            .and_then(|first| self.set_locale_preference(first))
    }

    /// Expand or collapse every row of a foldable `List<Record>` binding that
    /// carries an `expanded` Bool field. Tree-wide expand/collapse without a
    /// bespoke host loop; records missing the field are untouched.
    /// Returns the number of rows whose `expanded` field was set.
    pub fn set_expansion(&mut self, binding: &str, expanded: bool) -> Result<usize, Diagnostic> {
        let mut updated = 0;
        match self.states.get_mut(binding) {
            Some(Value::List(items)) => {
                for item in items.iter_mut() {
                    if let Value::Record(fields) = item
                        && let Some(slot) = fields.get_mut("expanded")
                    {
                        *slot = Value::Bool(expanded);
                        updated += 1;
                    }
                }
            }
            Some(_) => {
                return Err(self.diagnostic(
                    1,
                    1,
                    format!("binding `{binding}` must be a List<Record>"),
                ));
            }
            None => {
                let (line, column) = self.binding_location(binding);
                return Err(self.diagnostic(line, column, format!("unknown binding `{binding}`")));
            }
        }
        if updated > 0 {
            self.bump_binding_generation(binding);
            self.refresh_binding_arena_paths(binding);
            self.invalidate_view_tree_for_bindings(&[binding.to_owned()]);
        }
        Ok(updated)
    }

    /// Record a pending backup snapshot in the host-owned ledger.
    /// Returns the snapshot id, or 0 if the runtime rejects nothing (this API is
    /// always accepted — hosts call this right before they take the bytes).
    pub fn record_backup(
        &mut self,
        label: impl Into<String>,
        size_bytes: u64,
        trigger: crate::backup::BackupTrigger,
    ) -> u64 {
        self.backup_history.record(label, trigger, size_bytes)
    }

    /// Transition a recorded backup. On `Failed`, proposes an error toast when
    /// `set_backup_failure_notify(true)` was enabled (off by default).
    /// Returns false for an unknown snapshot id.
    pub fn complete_backup(
        &mut self,
        id: u64,
        state: crate::backup::BackupState,
        note: Option<String>,
    ) -> bool {
        let detail = note.clone();
        let ok = self.backup_history.mark(id, state, note);
        if ok && state == crate::backup::BackupState::Failed && self.backup_failure_notify {
            let message = match detail {
                Some(note) => format!("Backup failed: {note}"),
                None => "Backup failed".to_owned(),
            };
            self.propose_toast_with_priority(
                message,
                crate::notification::ToastTone::Error,
                crate::notification::ToastPriority::High,
            );
        }
        ok
    }

    /// Save a query to the host-owned registry (capacity 25, least-used evicted).
    pub fn save_search(
        &mut self,
        label: impl Into<String>,
        query: impl Into<String>,
        scope: impl Into<String>,
    ) -> u64 {
        self.search_registry.save(label, query, scope)
    }

    /// Snapshot of the registry (declaration order).
    pub fn saved_searches(&self) -> Vec<crate::search::SavedSearch> {
        self.search_registry.searches()
    }

    /// Apply a saved search: returns its query and records one use.
    pub fn apply_saved_search(&mut self, id: u64) -> Option<String> {
        self.search_registry.apply(id)
    }

    /// Record a use without returning the query.
    pub fn record_search_use(&mut self, id: u64) -> bool {
        self.search_registry.record_use(id)
    }

    /// Rename a saved search.
    pub fn rename_saved_search(&mut self, id: u64, label: impl Into<String>) -> bool {
        self.search_registry.rename(id, label)
    }

    /// Rewrite a saved search's query text.
    pub fn requery_saved_search(&mut self, id: u64, query: impl Into<String>) -> bool {
        self.search_registry.requery(id, query)
    }

    /// Remove a saved search.
    pub fn remove_saved_search(&mut self, id: u64) -> bool {
        self.search_registry.remove(id)
    }

    /// Clear the registry.
    pub fn clear_saved_searches(&mut self) {
        self.search_registry.clear();
    }

    /// Top-`limit` saved searches by usage; ties break by recency.
    pub fn most_used_searches(&self, limit: usize) -> Vec<crate::search::SavedSearch> {
        self.search_registry.most_used(limit)
    }

    /// Enable/disable the automatic failure toast for `complete_backup(Failed)`.
    pub fn set_backup_failure_notify(&mut self, enabled: bool) {
        self.backup_failure_notify = enabled;
    }

    /// Snapshot of the backup ledger (oldest first).
    pub fn backup_history(&self) -> Vec<crate::backup::BackupSnapshot> {
        self.backup_history.snapshots()
    }

    /// Most recent successfully completed snapshot, if any.
    pub fn latest_backup(&self) -> Option<crate::backup::BackupSnapshot> {
        self.backup_history.latest_successful().cloned()
    }

    /// `[pending, verifying, completed, failed]` for badge UIs.
    pub fn backup_counts(&self) -> [usize; 4] {
        self.backup_history.counts()
    }

    /// Drop oldest terminal snapshots until retained bytes fit `max_bytes`.
    /// Returns the evicted entries (hosts delete their backing stores for these ids).
    pub fn prune_backup_budget(&mut self, max_bytes: u64) -> Vec<crate::backup::BackupSnapshot> {
        self.backup_history.prune_to_budget(max_bytes)
    }

    /// Propose a host-owned toast. The entry joins the runtime's bounded
    /// `ToastQueue` (FIFO, 1 s duplicate collapse, auto-expiry); the current
    /// window/headless runtime exposes the same queue via `drain_toasts()`.
    /// Desktop hosts also receive `AmeEvent::ToastProposed` on the next tick.
    pub fn propose_toast(
        &mut self,
        message: impl Into<String>,
        tone: crate::notification::ToastTone,
    ) {
        self.toast_queue.push(message, tone);
    }

    /// Propose a toast with an explicit priority class.
    pub fn propose_toast_with_priority(
        &mut self,
        message: impl Into<String>,
        tone: crate::notification::ToastTone,
        priority: crate::notification::ToastPriority,
    ) {
        self.toast_queue.push_with_priority(message, tone, priority);
    }

    /// Propose a toast with an explicit priority and optional retry action id.
    pub fn propose_toast_with_options(
        &mut self,
        message: impl Into<String>,
        tone: crate::notification::ToastTone,
        priority: crate::notification::ToastPriority,
        retry_action: Option<String>,
    ) {
        self.toast_queue.push_with_retry(
            message,
            tone,
            crate::notification::ToastQueue::DEFAULT_DURATION,
            priority,
            retry_action,
        );
    }

    /// Propose a toast with an explicit priority and optional retry and cancel
    /// action ids (`.ame` `.toast(..., retry: <action>, cancel: <action>)`).
    pub fn propose_toast_with_actions(
        &mut self,
        message: impl Into<String>,
        tone: crate::notification::ToastTone,
        priority: crate::notification::ToastPriority,
        retry_action: Option<String>,
        cancel_action: Option<String>,
    ) {
        self.toast_queue.push_with_actions(
            message,
            tone,
            crate::notification::ToastQueue::DEFAULT_DURATION,
            priority,
            retry_action,
            cancel_action,
        );
    }

    /// Drain the proposed toasts, clearing the queue. Hosts poll this once
    /// per frame (or after each action dispatch) to see what they must
    /// surface; expired entries are dropped before draining.
    pub fn drain_toasts(&mut self) -> Vec<crate::notification::ToastEntry> {
        self.toast_queue.take(crate::wasm_time::Instant::now())
    }

    /// Snapshot of the runtime's toast history (newest last), for hosts
    /// that render an inbox/notification-center panel.
    pub fn notification_history(&self) -> Vec<crate::notification::ToastEntry> {
        self.toast_queue.history()
    }

    /// Dismiss one queued toast by id. Returns false if it was not queued
    /// (already expired or drained into the overlay).
    pub fn dismiss_notification(&mut self, id: u64) -> bool {
        self.toast_queue.dismiss(id)
    }

    /// Dismiss every queued toast. Returns the dismissed entries.
    pub fn dismiss_all_notifications(&mut self) -> Vec<crate::notification::ToastEntry> {
        self.toast_queue.dismiss_all()
    }

    /// Clear the toast history.
    pub fn clear_notification_history(&mut self) {
        self.toast_queue.clear_history();
    }

    /// Declares a host-owned total row count for a List binding whose
    /// source collection is materialized only for the current virtual
    /// window. Call once per list to declare the authoritative total; the
    /// runtime uses it instead of the visible Vec's length when lowering
    /// windowed VirtualList/ForEach widgets.
    pub fn set_virtual_list_size(&mut self, binding: &str, total_count: usize) {
        if self.virtual_list_totals.get(binding) != Some(&total_count) {
            self.virtual_list_totals
                .insert(binding.to_owned(), total_count);
            self.virtual_list_window_starts
                .insert(binding.to_owned(), 0);
            self.invalidate_view_tree();
        }
    }

    /// Returns the declared total row count for a binding if set, else None.
    pub fn virtual_list_size(&self, binding: &str) -> Option<usize> {
        self.virtual_list_totals.get(binding).copied()
    }

    /// Opt in to layout-move interpolation for this runtime's windows. See
    /// `src/widgets/animation/layout_motion.rs` for the contract (opt-in, off by default,
    /// no layout tree / hit testing changes).
    pub fn set_layout_motion_interpolation(&mut self, enabled: bool) {
        self.layout_motion_interpolation = enabled;
    }

    /// Whether layout-move interpolation is on for this runtime.
    pub fn layout_motion_interpolation(&self) -> bool {
        self.layout_motion_interpolation
    }

    /// Declares bounds for a List binding whose source collection is
    /// materialized only as a window starting at `absolute_start`. `window`
    /// holds exactly the records for `[absolute_start, absolute_start + window.len())`;
    /// the runtime overrides `total_count` in the lowered tree so the
    /// windowed render knows the authoritative size without seeing the full
    /// dataset. Validates bounds eagerly instead of panicking inside lowering.
    /// Headless/CLI convenience: initialize every `lazy: true` list binding
    /// with an empty window so `view_tree()` can build without a live host.
    /// Real hosts that push actual slices are unaffected (the method only
    /// fills bindings that have no window registered yet).
    pub fn initialize_lazy_windows_for_headless(&mut self) {
        let mut lazy_collections: HashSet<String> = self.lazy_bindings.iter().cloned().collect();
        let mut stack: Vec<&Widget> = Vec::with_capacity(1 + self.components.len());
        stack.push(&self.view);
        for component in self.components.values() {
            stack.push(&component.body);
        }
        while let Some(widget) = stack.pop() {
            match widget {
                Widget::VirtualList {
                    collection,
                    lazy: true,
                    ..
                }
                | Widget::HorizontalVirtualList {
                    collection,
                    lazy: true,
                    ..
                } => {
                    lazy_collections.insert(collection.clone());
                }
                _ => {}
            }
            for child in crate::lang::parser::validation_children(widget) {
                stack.push(child);
            }
        }
        let lists: Vec<(String, usize)> = self
            .states
            .iter()
            .filter_map(|(name, value)| match value {
                crate::lang::Value::List(items) if lazy_collections.contains(name) => {
                    Some((name.clone(), items.len()))
                }
                _ => None,
            })
            .collect();
        for (name, total) in lists {
            if self.virtual_list_totals.contains_key(&name) {
                continue;
            }
            self.set_virtual_list_size(&name, total);
        }
    }

    pub fn set_virtual_list_window(
        &mut self,
        binding: &str,
        absolute_start: usize,
        total_count: usize,
        window: Vec<Value>,
    ) -> Result<(), crate::lang::Diagnostic> {
        let window_len = window.len();
        if absolute_start > total_count || window_len > total_count.saturating_sub(absolute_start) {
            return Err(self.diagnostic(
                1,
                1,
                format!(
                    "virtual_list window len {window_len} at absolute_start {absolute_start} exceeds total {total_count}",
                ),
            ));
        }
        let totals_or_starts_changed = self.virtual_list_totals.get(binding) != Some(&total_count)
            || self.virtual_list_window_starts.get(binding) != Some(&absolute_start);
        self.set_binding(binding, Value::List(window))?;
        if totals_or_starts_changed {
            self.virtual_list_totals
                .insert(binding.to_owned(), total_count);
            self.virtual_list_window_starts
                .insert(binding.to_owned(), absolute_start);
            self.virtual_list_ranges.remove(binding);
            self.invalidate_view_tree();
        }
        Ok(())
    }
}

#[cfg(test)]
mod locale_wiring_tests {
    use super::*;

    fn locale(tag: &str) -> crate::app::Locale {
        crate::app::Locale::parse(tag).expect("test tag parses")
    }

    fn texts(node: &crate::view::ViewNode, output: &mut Vec<String>) {
        if let crate::view::ViewKind::Text(text) = &node.kind {
            output.push(text.clone());
        }
        for child in &node.children {
            texts(child, output);
        }
    }

    fn rendered(runtime: &AmeRuntime) -> Vec<String> {
        let tree = runtime.view_tree().expect("view tree lowers");
        let mut output = Vec::new();
        texts(&tree.root, &mut output);
        output
    }

    fn source(locale_setting: &str) -> String {
        format!(
            r#"
app LocaleWireProbe {{
  window {{ title: "Locale" size: 480, 320 min_size: 320, 240 {locale_setting} }}
  bind ui_locale: String = "en";
  translations(locale: ui_locale, fallback: "en") {{
    locale "en" {{ greeting: "Hello"; }}
    locale "ja" {{ greeting: "こんにちは"; }}
  }}
  view {{ VStack(spacing: 8) {{ Text("{{t.greeting}}") }} }}
}}
"#
        )
    }

    #[test]
    fn host_window_locale_reaches_binding_and_translated_text() {
        let runtime = crate::lang::compile("locale_wire.ame", &source("locale: \"ja_JP.UTF-8\""))
            .expect("a declared host locale compiles");
        assert_eq!(runtime.resolved_locale(), Some(locale("ja")));
        assert_eq!(
            runtime.state("ui_locale"),
            Some(&Value::String("ja".to_owned()))
        );
        assert_eq!(rendered(&runtime), ["こんにちは"]);
    }

    #[test]
    fn missing_host_locale_leaves_existing_translation_behavior_unchanged() {
        let runtime = crate::lang::compile("locale_neutral.ame", &source(""))
            .expect("an app without a locale preference compiles");
        assert_eq!(runtime.resolved_locale(), None);
        assert_eq!(
            runtime.state("ui_locale"),
            Some(&Value::String("en".to_owned()))
        );
        assert_eq!(rendered(&runtime), ["Hello"]);
    }

    #[test]
    fn runtime_locale_switch_reresolves_text_through_the_binding() {
        let mut runtime = crate::lang::compile("locale_switch.ame", &source(""))
            .expect("app compiles without a preference");
        assert_eq!(rendered(&runtime), ["Hello"]);

        let key = runtime
            .set_locale_preference("ja")
            .expect("host locale applies to the declared binding");
        assert_eq!(key, "ja");
        assert_eq!(runtime.resolved_locale(), Some(locale("ja")));
        assert_eq!(rendered(&runtime), ["こんにちは"]);
    }

    #[test]
    fn os_preferred_locales_negotiate_with_explicit_override_precedence() {
        let mut runtime = crate::lang::compile("locale_os.ame", &source(""))
            .expect("app compiles without a preference");
        runtime
            .set_binding("ui_locale", Value::String("en".to_owned()))
            .expect("binding updates");

        // Unsupported first language falls through to matching second OS language.
        let os_list = vec!["fr-FR".to_owned(), "ja-JP".to_owned()];
        let applied = runtime.apply_preferred_locales(&os_list, None);
        assert_eq!(applied.as_deref(), Some("ja"));
        assert_eq!(rendered(&runtime), ["こんにちは"]);

        // Explicit user override wins over OS preference order.
        let overridden = runtime.apply_preferred_locales(&os_list, Some("en-US"));
        assert_eq!(overridden.as_deref(), Some("en"));
        assert_eq!(rendered(&runtime), ["Hello"]);
    }

    #[test]
    fn locale_switch_requests_native_menu_refresh_and_relocalizes_labels() {
        use crate::app::{App as _, WindowCommand, WindowManager};
        let source = r#"
app MenuLocaleRefreshProbe {
  window { title: "Menu locale" size: 360, 200 min_size: 240, 120 }
  bind locale: String = "en";
  action save;
  translations(locale: locale, fallback: "en") {
    locale "en" { save: "Save"; }
    locale "ja" { save: "保存"; }
  }
  menu "File" {
    item "{t.save}" action save;
  }
  view { Text("menu") }
}
"#;
        let mut runtime = crate::lang::compile("menu_locale_refresh.ame", source)
            .expect("menu locale app compiles");
        let sent = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
        let sink = std::sync::Arc::clone(&sent);
        let manager = WindowManager::new(move |command| {
            sink.lock().expect("command sink").push(command);
            true
        });
        runtime.on_window_manager_ready(manager);

        // A direct binding change (as a Select action would perform) must
        // refresh the native menu bar and produce relocalized labels.
        runtime
            .set_binding("locale", Value::String("ja".to_owned()))
            .expect("locale binding updates");
        let labels: Vec<String> = runtime
            .native_menus()
            .into_iter()
            .flat_map(|menu| menu.items.into_iter().map(|item| item.label))
            .collect();
        assert_eq!(labels, ["保存"]);
        let sent = sent.lock().expect("command sink");
        assert!(
            sent.iter()
                .any(|command| matches!(command, WindowCommand::RefreshNativeMenus)),
            "locale change must request a native menu refresh"
        );
    }
}
