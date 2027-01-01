use super::*;

#[derive(Debug)]
pub struct AmeRuntime {
    pub app_name: String,
    pub window: WindowConfig,
    pub(crate) edition: AmeEdition,
    pub(crate) theme: crate::theme::Theme,
    pub(crate) font_profile: Option<crate::font::FontProfile>,
    // Retain the selected preset separately because the C ABI reports light/dark
    // mode even when this runtime also carries per-app token overrides.
    pub(crate) theme_mode: ThemeMode,
    /// System theme override received via `AmeEvent::SystemThemeChanged`.
    /// `None` until the host reports a system theme (REQ-421).
    pub(crate) system_dark: Option<bool>,
    pub(crate) states: HashMap<String, Value>,
    pub(crate) state_types: HashMap<String, AmeType>,
    pub(crate) bindings: HashSet<String>,
    pub(crate) default_bindings: HashMap<String, Value>,
    pub(crate) shortcut_bindings: HashSet<String>,
    pub(crate) view: Widget,
    pub(crate) components: HashMap<String, Component>,
    pub(crate) binding_types: HashMap<String, AmeType>,
    pub(crate) select_option_ids: HashMap<String, Vec<String>>,
    pub(crate) records: HashMap<String, HashMap<String, AmeType>>,
    pub(crate) enum_variants: HashMap<u32, HashSet<String>>,
    pub(crate) enum_names: HashMap<u32, String>,
    pub(crate) record_names: HashMap<u32, String>,
    pub(crate) collection_types: HashMap<String, String>,
    pub(crate) actions: HashMap<String, Vec<ActionStatement>>,
    pub(crate) command_history: CommandHistory,
    pub(crate) selection_models: HashMap<String, SelectionModel>,
    pub(crate) action_metadata: HashMap<String, ActionMetadata>,
    pub(crate) app_event_sender: Option<crate::app::AppEventSender>,
    /// Live window manager once the native event loop is ready, used to
    /// request native menu re-sync after locale/menu-visible changes.
    pub(crate) window_manager: Option<crate::app::WindowManager>,
    /// Host-owned outbox for `.ame`-proposed toasts. Desktop hosts can pop
    /// these on the next redraw to present however they want (banner, inbox,
    /// OS notification); headless hosts drain them with `drain_toasts()`.
    pub(crate) toast_queue: crate::notification::ToastQueue,
    /// REQ-513: async actions guarded against double submission.
    pub(crate) async_guards: crate::async_guard::AsyncActionGuard,
    /// REQ-514: binding -> declarative field validation spec (rules + error binding).
    pub(crate) field_validations: HashMap<String, crate::form_validation::FieldValidationSpec>,
    /// REQ-514: binding -> most recent linked validation error (empty = valid).
    pub(crate) validation_errors: HashMap<String, String>,
    /// Host-owned backup/version-history ledger. Ame does not snapshot app
    /// memory — hosts record snapshot metadata here and apply their own
    /// storage/retention decisions off `prune_backup_budget` results.
    pub(crate) backup_history: crate::backup::BackupHistory,
    /// Host-owned registry of saved/global searches. AmeUI keeps capacity,
    /// usage ranking and eviction; executing the search is the host's job.
    pub(crate) search_registry: crate::search::SavedSearchRegistry,
    /// When enabled, a `complete_backup(.., Failed, ..)` transition proposes a
    /// failure toast through the standard queue (AmeRuntime::drain_toasts).
    pub(crate) backup_failure_notify: bool,
    /// Action name → toast binding proposed by a `.toast(...)` modifier on a
    /// button. Drained by `invoke_action_with_context` — one entry per action
    /// id; `.toast` on a nested child wraps its immediate interactive surface.
    pub(crate) action_toasts: HashMap<String, crate::lang::list_binding::ActionToastBinding>,
    pub(crate) accessibility_adaptation: AccessibilityAdaptation,
    pub(crate) materials: HashMap<String, MaterialSpec>,
    pub(crate) settings: HashMap<String, SettingSpec>,
    pub(crate) window_snap: WindowSnapRules,
    pub(crate) workspace_restore: WorkspaceRestoreSpec,
    pub(crate) shortcut_conflict: ShortcutConflictSpec,
    pub(crate) shortcuts: Vec<Shortcut>,
    pub(crate) native_menus: Vec<NativeMenu>,
    pub(crate) translations: HashMap<String, HashMap<String, super::TranslationEntry>>,
    pub(crate) translation_locale_binding: Option<String>,
    pub(crate) translation_literal_locale: Option<String>,
    pub(crate) translation_fallback_locale: Option<String>,
    pub(crate) host_actions: HashSet<String>,
    pub(crate) host_action_types: HashMap<String, Vec<AmeType>>,
    pub(crate) drag_value_actions: HashSet<String>,
    pub(crate) current_modifiers: crate::event::KeyModifiers,
    pub(crate) pending_actions: std::collections::VecDeque<HostAction>,
    pub(crate) pending_shortcut_capture: Option<PendingShortcutCapture>,
    pub(crate) virtual_list_ranges: HashMap<String, Range<usize>>,
    /// When semantics for "remembering" the total row count for a List binding
    /// so the host need not re-materialize the full source collection on every
    /// `set_virtual_list_ranges` refresh. `set_virtual_list_size` writes here.
    pub(crate) virtual_list_totals: HashMap<String, usize>,
    /// Remembers the absolute start index for a List binding that has been
    /// materialized with a partial window (REQ-355 phase 2); VirtualList
    /// lowering uses it to report correct absolute positions to the host.
    pub(crate) virtual_list_window_starts: HashMap<String, usize>,
    /// `.ame` bindings declared with the `undoable` prefix; changes to these
    /// are recorded into the global undo history (`undoable_log`).
    pub(crate) undoable_bindings: HashSet<String>,
    /// REQ-509: binding/state name -> dotted persist key from `persist("...")`.
    pub(crate) persist_bindings: HashMap<String, String>,
    /// Global undo stack for `undoable` bindings; each entry remembers a
    /// snapshot of every tracked binding that changed during one action.
    pub(crate) undoable_log: crate::undo::UndoHistory<Vec<(String, Value)>>,
    /// Snapshot captured at `begin_gesture` (#3177). `Some` while a gesture
    /// undo transaction is open; `cancel_gesture` restores it without
    /// recording history.
    pub(crate) gesture_snapshot: Option<Vec<(String, Value)>>,
    /// Whether layout-move interpolation is on. Defaults false; set via
    /// `AmeRuntime::set_layout_motion_interpolation`.
    pub(crate) layout_motion_interpolation: bool,
    pub(crate) cached_view_tree: RefCell<Option<Arc<ViewTree>>>,
    // Bindings actually read by the most recently lowered tree. This lets
    // unrelated host state updates leave a valid tree cached.
    pub(crate) view_binding_dependencies: RefCell<HashSet<String>>,
    pub(crate) virtual_list_key_fields: HashMap<String, Vec<String>>,
    pub(crate) binding_generations: HashMap<String, u64>,
    pub(crate) binding_spans: HashMap<String, (usize, usize)>,
    /// `.ame` bindings declared with `= lazy` (host pushes slices later).
    pub(crate) lazy_bindings: HashSet<String>,
    pub(crate) validated_virtual_list_generations: HashMap<(String, String), u64>,
    pub(crate) tree_visibility_cache: TreeVisibilityCache,
    pub(crate) foreach_selection_cache: ForEachSelectionCache,
    pub(crate) virtual_list_source_indices: HashMap<String, usize>,
    pub(crate) frame_metrics_output: bool,
    pub(crate) layout_inspector_output: bool,
    /// Component-call memo (REQ-231): reusable subtree builds keyed on args
    /// and the generations of every binding the component body may read.
    pub(crate) component_memo: crate::lang::ComponentMemoCache,
    pub(crate) component_dependency_scans: crate::lang::ComponentDependencyScanCache,
    pub(crate) component_memo_hits: std::cell::Cell<u64>,
    pub(crate) component_memo_misses: std::cell::Cell<u64>,
    /// Haptic sink registered by the host; `None` (default) makes haptics
    /// a pure bookkeeping cost of a Vec::is_empty check.
    pub(crate) haptic_sink: Option<crate::haptics::HapticSink>,
    /// Haptics queued since the last `take_pending_haptics` drain.
    pub(crate) pending_haptics: Vec<crate::haptics::HapticEvent>,
    pub(crate) task_manager: Option<crate::task::TaskManager>,
    pub(crate) symbols: Vec<SymbolOccurrence>,
    pub(crate) task_status_bindings: HashMap<u64, runtime::tasks::TaskStatusBindings>,
    pub(crate) task_result_bindings: HashMap<u64, runtime::tasks::TaskResultBinding>,
    pub(crate) source: String,
    /// Host-owned image/asset registry (REQ-390): hosts register image bytes
    /// here with a stable key + revision; `AmeRuntime`'s `App::asset_store`
    /// returns a clone of this store so widgets like `AssetImage` can render
    /// in offscreen captures and native windows alike.
    pub(crate) assets: crate::asset::AssetStore,
    /// Non-fatal diagnostics recorded while lowering the current/last view
    /// tree (e.g. a Select binding matched no option and fell back to its
    /// previous/first valid id). Drained with `take_lowering_notes`.
    pub(crate) lowering_notes: RefCell<Vec<String>>,
    /// Per-Select-binding remembered option id; a later build with an
    /// unmatched binding falls back to this instead of canceling the tree.
    pub(crate) last_valid_select_ids: RefCell<HashMap<String, String>>,
    /// O(1) slot-backed runtime bindings indexed by StatePath / BindingHandle.
    pub(crate) binding_arena: crate::retained_tree::BindingArena<Value>,
    pub(crate) binding_handles: HashMap<String, crate::retained_tree::BindingHandle>,
    pub(crate) binding_handle_names: HashMap<crate::retained_tree::BindingHandle, String>,
}

mod form_guard;
pub use form_guard::SubmitOutcome;
mod part01;
mod part02;
mod part03;
