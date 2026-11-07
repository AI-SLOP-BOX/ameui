use std::sync::{Arc, RwLock};

/// Thread-safe requests for communicating with windows in a managed window
/// group. Requests are handled on Ame's native event loop.
#[derive(Clone)]
pub struct WindowManager {
    send: Arc<dyn Fn(WindowCommand) -> bool + Send + Sync>,
    registry: Arc<RwLock<WindowRegistrySnapshot>>,
}

#[derive(Default)]
struct WindowRegistrySnapshot {
    open_keys: Vec<String>,
    focused_key: Option<String>,
}

#[derive(Clone)]
pub enum WindowCommand {
    Open(String),
    OpenModalChild { parent: String, key: String },
    OpenAtPhysical { key: String, x: i32, y: i32 },
    Close(String),
    SendMessage { key: String, message: String },
}

// `new` and the registry publishers are driven by the managed multi-window
// runtime; single-window hosts construct WindowManager through that group.
#[allow(dead_code)]
impl WindowManager {
    pub(crate) fn new(send: impl Fn(WindowCommand) -> bool + Send + Sync + 'static) -> Self {
        Self {
            send: Arc::new(send),
            registry: Arc::default(),
        }
    }

    /// Open a window with this stable application-defined key. If it is
    /// already open, Ame focuses the existing window instead of duplicating it.
    /// Returns false when the key is empty or the request cannot be queued.
    pub fn open(&self, key: impl Into<String>) -> bool {
        let key = key.into();
        if key.trim().is_empty() {
            return false;
        }
        (self.send)(WindowCommand::Open(key))
    }

    /// Open a managed child window that makes its parent window modal inside
    /// Ame's event loop. Input and close requests directed at the parent are
    /// held until the child closes; this does not request a platform-native
    /// sheet animation or a native window-manager modality flag.
    pub fn open_modal_child(&self, parent: impl Into<String>, key: impl Into<String>) -> bool {
        let parent = parent.into();
        let key = key.into();
        if parent.trim().is_empty() || key.trim().is_empty() || parent == key {
            return false;
        }
        (self.send)(WindowCommand::OpenModalChild { parent, key })
    }

    /// Open a newly created window at an explicit desktop position in physical
    /// pixels. If the key is already open, Ame focuses it and keeps its current
    /// position. Returns false when the key is empty or the request cannot be
    /// queued.
    pub fn open_at_physical(&self, key: impl Into<String>, x: i32, y: i32) -> bool {
        let key = key.into();
        if key.trim().is_empty() {
            return false;
        }
        (self.send)(WindowCommand::OpenAtPhysical { key, x, y })
    }

    /// Request a window close. The target app's `on_close_requested` policy is
    /// respected, just as it is for a native close button.
    /// Returns false when the key is empty or the request cannot be queued.
    pub fn close(&self, key: impl Into<String>) -> bool {
        let key = key.into();
        if key.trim().is_empty() {
            return false;
        }
        (self.send)(WindowCommand::Close(key))
    }

    /// Send an app-defined message to a managed window's `App::on_event` on
    /// the native event-loop thread. The receiver gets `AmeEvent::AppMessage`;
    /// the message is dropped if the target window has closed before delivery.
    /// Returns false when the key is empty or the request cannot be queued.
    pub fn send_to_window(&self, key: impl Into<String>, message: impl Into<String>) -> bool {
        let key = key.into();
        if key.trim().is_empty() {
            return false;
        }
        (self.send)(WindowCommand::SendMessage {
            key,
            message: message.into(),
        })
    }

    /// Return a sorted snapshot of keys for windows currently registered with
    /// the event loop. Updates arrive after queued open/close requests are
    /// processed; this query never blocks on the UI thread.
    pub fn open_window_keys(&self) -> Vec<String> {
        self.registry
            .read()
            .unwrap_or_else(|poison| poison.into_inner())
            .open_keys
            .clone()
    }

    /// Check whether a window key is present in the latest event-loop snapshot.
    pub fn is_open(&self, key: &str) -> bool {
        self.registry
            .read()
            .unwrap_or_else(|poison| poison.into_inner())
            .open_keys
            .binary_search_by(|open_key| open_key.as_str().cmp(key))
            .is_ok()
    }

    /// Return the key of the managed window most recently reported focused by
    /// the native event loop, if one is currently focused.
    pub fn focused_window_key(&self) -> Option<String> {
        self.registry
            .read()
            .unwrap_or_else(|poison| poison.into_inner())
            .focused_key
            .clone()
    }

    pub(crate) fn publish_open_keys(&self, keys: impl IntoIterator<Item = String>) {
        let mut keys = keys.into_iter().collect::<Vec<_>>();
        keys.sort();
        keys.dedup();
        let mut registry = self
            .registry
            .write()
            .unwrap_or_else(|poison| poison.into_inner());
        if registry
            .focused_key
            .as_ref()
            .is_some_and(|focused| keys.binary_search(focused).is_err())
        {
            registry.focused_key = None;
        }
        registry.open_keys = keys;
    }

    pub(crate) fn publish_focused_key(&self, key: Option<String>) {
        let mut registry = self
            .registry
            .write()
            .unwrap_or_else(|poison| poison.into_inner());
        registry.focused_key = key.filter(|key| registry.open_keys.binary_search(key).is_ok());
    }
}

#[cfg(test)]
mod window_manager_tests {
    use super::{WindowCommand, WindowManager};
    use std::sync::{Arc, Mutex};

    #[test]
    fn manager_queues_window_open_close_and_message_requests() {
        let commands = Arc::new(Mutex::new(Vec::new()));
        let target = Arc::clone(&commands);
        let manager = WindowManager::new(move |command| {
            target.lock().unwrap().push(command);
            true
        });

        assert!(!manager.open("  "));
        assert!(!manager.close(""));
        assert!(!manager.open_at_physical(" ", 10, 20));
        assert!(manager.open("inspector"));
        assert!(!manager.open_modal_child("main", "main"));
        assert!(manager.open_modal_child("main", "confirm"));
        assert!(manager.open_at_physical("floating", 640, 240));
        assert!(manager.close("inspector"));
        assert!(!manager.send_to_window("", "refresh"));
        assert!(manager.send_to_window("inspector", "dock.layout.updated"));
        let commands = commands.lock().unwrap();
        assert!(matches!(&commands[0], WindowCommand::Open(key) if key == "inspector"));
        assert!(
            matches!(&commands[1], WindowCommand::OpenModalChild { parent, key }
            if parent == "main" && key == "confirm")
        );
        assert!(
            matches!(&commands[2], WindowCommand::OpenAtPhysical { key, x: 640, y: 240 }
            if key == "floating")
        );
        assert!(matches!(&commands[3], WindowCommand::Close(key) if key == "inspector"));
        assert!(
            matches!(&commands[4], WindowCommand::SendMessage { key, message }
            if key == "inspector" && message == "dock.layout.updated")
        );
    }

    #[test]
    fn manager_publishes_a_sorted_snapshot_of_open_window_keys() {
        let manager = WindowManager::new(|_| true);
        manager.publish_open_keys([
            "inspector".to_owned(),
            "main".to_owned(),
            "inspector".to_owned(),
        ]);
        assert_eq!(manager.open_window_keys(), ["inspector", "main"]);
        assert!(manager.is_open("main"));
        assert!(!manager.is_open("missing"));
        manager.publish_focused_key(Some("main".to_owned()));
        assert_eq!(manager.focused_window_key().as_deref(), Some("main"));

        manager.publish_open_keys(["main".to_owned()]);
        assert!(!manager.is_open("inspector"));
        assert_eq!(manager.focused_window_key().as_deref(), Some("main"));

        manager.publish_open_keys(["inspector".to_owned()]);
        assert!(manager.is_open("inspector"));
        assert_eq!(
            manager.focused_window_key(),
            None,
            "closing the focused window must not leave a stale focus key"
        );
        manager.publish_focused_key(Some("missing".to_owned()));
        assert_eq!(manager.focused_window_key(), None);

        manager.publish_open_keys([]);
        assert_eq!(manager.focused_window_key(), None);
    }
}
