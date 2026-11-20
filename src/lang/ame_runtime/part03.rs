use super::*;

impl AmeRuntime {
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

    /// Launch a minimal desktop preview for this `.ame` program. Applications
    /// should embed the runtime in their host so host actions can be handled.
    pub fn run(self) -> Result<(), winit::error::EventLoopError> {
        crate::app::run(self)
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
