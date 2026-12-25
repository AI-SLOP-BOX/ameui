use super::*;

impl AmeRuntime {
    pub(in crate::lang) fn set_viewport_dimensions(&mut self, sizes: [f64; 2]) {
        let mut changed = Vec::new();
        for (name, size) in super::VIEWPORT_DIMENSIONS.into_iter().zip(sizes) {
            let Some(value) = self.states.get_mut(name) else {
                continue;
            };
            if *value != Value::Float(size) {
                *value = Value::Float(size);
                let generation = self.binding_generations.entry(name.to_owned()).or_default();
                *generation = generation.saturating_add(1);
                changed.push(name.to_owned());
            }
        }
        if !changed.is_empty() {
            self.invalidate_view_tree_for_bindings(&changed);
        }
    }

    #[cfg(feature = "watch")]
    pub(in crate::lang) fn restore_preview_bindings(&mut self, previous: &Self) {
        for name in &previous.bindings {
            // Root values carry their complete records, including nested bindings.
            if name.contains('.') || !self.bindings.contains(name) {
                continue;
            }
            let (Some(old_type), Some(new_type), Some(value)) = (
                previous.binding_types.get(name),
                self.binding_types.get(name),
                previous.states.get(name),
            ) else {
                continue;
            };
            // Enum and record IDs belong to a single compilation.
            let same_type = match (old_type, new_type) {
                (AmeType::Enum(old), AmeType::Enum(new)) => {
                    previous.enum_names.get(old) == self.enum_names.get(new)
                }
                (AmeType::Record(old), AmeType::Record(new)) => {
                    previous.record_names.get(old) == self.record_names.get(new)
                }
                (AmeType::ListRecord, AmeType::ListRecord) => {
                    previous.collection_types.get(name) == self.collection_types.get(name)
                }
                _ => old_type == new_type,
            };
            if same_type
                && value_matches_type(
                    new_type,
                    self.collection_types.get(name).map(String::as_str),
                    value,
                    &self.records,
                    &self.enum_variants,
                )
            {
                // New Select options or list key constraints may invalidate an old value.
                let _ = self.set_binding(name, value.clone());
            }
        }
    }

    /// Parser-resolved symbol occurrences for the language server.
    pub fn symbols(&self) -> &[SymbolOccurrence] {
        &self.symbols
    }

    /// Take the next named event emitted by a host action declaration.
    /// Direct-binding updates remain queued for [`Self::take_pending_event`].
    pub fn take_pending_action(&mut self) -> Option<String> {
        let index = self
            .pending_actions
            .iter()
            .position(|event| !event.is_binding_update())?;
        Some(self.pending_actions.remove(index).name)
    }

    /// Take a named host event together with its typed control value, if any.
    pub fn take_pending_event(&mut self) -> Option<HostAction> {
        if self.pending_actions.is_empty() {
            None
        } else {
            Some(self.pending_actions.remove(0))
        }
    }

    /// Applies dirty leaf-only binding updates directly to an `Arc<ViewTree>`
    /// using copy-on-write (`Arc::make_mut`) and stores an `Arc::clone` in
    /// `cached_view_tree`, avoiding a full deep clone when the caller holds the
    /// sole reference (#724).
    pub fn try_drain_leaf_fast_path_arc(
        &mut self,
        retained: &mut crate::retained_tree::RetainedTree,
        view_tree: &mut std::sync::Arc<crate::view::ViewTree>,
    ) -> bool {
        let Some(updates) = self.binding_arena.drain_dirty_leaf_updates() else {
            return false;
        };
        if !updates.is_empty() {
            let tree = std::sync::Arc::make_mut(view_tree);
            for (node_id, handle, target) in updates {
                let Some(value) = self.binding_arena.get(handle) else {
                    continue;
                };
                let Some(view_id) = retained.get(node_id).map(|n| n.view_id) else {
                    continue;
                };
                if super::part02::apply_leaf_value_to_view_node(
                    &mut tree.root,
                    view_id,
                    target,
                    value,
                ) {
                    retained.apply_leaf_prop_dirty(node_id, target);
                }
            }
        }
        *self.cached_view_tree.borrow_mut() = Some(std::sync::Arc::clone(view_tree));
        true
    }

    /// Launch a minimal desktop preview for this `.ame` program. Applications
    /// should embed the runtime in their host so host actions can be handled.
    pub fn run(self) -> Result<(), winit::error::EventLoopError> {
        crate::app::run(self)
    }

    /// Execute a native window smoke flow and measure input-to-present latency.
    pub fn run_smoke(
        self,
        flow: crate::core::window::SmokeFlow,
    ) -> Result<
        crate::core::window::SmokeReport,
        (String, Option<Box<crate::core::window::SmokeReport>>),
    > {
        crate::core::window::run_with_smoke(self, flow)
    }

    /// Launch this `.ame` program from an Android `android_main` entry point.
    /// The `AndroidApp` handle connects winit to NativeActivity surface and
    /// lifecycle events.
    #[cfg(target_os = "android")]
    pub fn run_android(
        self,
        android_app: crate::app::AndroidApp,
    ) -> Result<(), winit::error::EventLoopError> {
        crate::app::run_android(android_app, self)
    }

    /// Launches a native preview and recompiles the source after each saved edit.
    /// A failed compile is reported to stderr while the last valid UI stays open.
    #[cfg(not(feature = "watch"))]
    pub fn run_with_reload(
        self,
        _path: impl Into<PathBuf>,
        _initial_source: String,
    ) -> Result<(), winit::error::EventLoopError> {
        self.run()
    }

    #[cfg(feature = "watch")]
    pub fn run_with_reload(
        self,
        path: impl Into<PathBuf>,
        initial_source: String,
    ) -> Result<(), winit::error::EventLoopError> {
        let path = path.into();
        let frame_metrics_output = self.frame_metrics_output;
        let layout_inspector_output = self.layout_inspector_output;
        crate::app::run_with(move |context| {
            let revision = context.state(0_u64);
            let (sender, receiver) = mpsc::channel();
            let (watch_sender, watch_receiver) = mpsc::channel();
            let watcher_wake = watch_sender.clone();
            let stop = Arc::new(AtomicBool::new(false));
            let watcher_stop = Arc::clone(&stop);
            let watcher_revision = revision.clone();
            let watcher_path = path.clone();
            if let Err(error) = thread::Builder::new()
                .name("ame-preview-watch".to_owned())
                .spawn(move || {
                    watch_source(
                        watcher_path,
                        initial_source,
                        sender,
                        watcher_wake,
                        watch_receiver,
                        watcher_revision,
                        watcher_stop,
                    );
                })
            {
                eprintln!("amec preview: could not start file watcher: {error}");
            }
            PreviewApp {
                runtime: self,
                frame_metrics_output,
                layout_inspector_output,
                reload_error: None,
                receiver,
                revision,
                stop,
                watch_wake: watch_sender,
            }
        })
    }
}
