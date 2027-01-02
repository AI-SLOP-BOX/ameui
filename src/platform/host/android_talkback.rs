//! Android TalkBack accessibility bridge contract (#1263).

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TalkBackNode {
    pub id: u64,
    pub label: String,
    pub role: String,
    pub focusable: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TalkBackAction {
    Focus,
    Click,
    ScrollForward,
    ScrollBackward,
}

pub trait TalkBackBridge: Send + Sync {
    fn announce(&self, text: &str) -> bool;
    fn update_nodes(&self, nodes: &[TalkBackNode]) -> usize;
    fn perform_action(&self, node_id: u64, action: TalkBackAction) -> bool;
}

type HostTalkBackBridge = std::sync::Arc<dyn TalkBackBridge>;

static HOST_TALKBACK_BRIDGE: std::sync::OnceLock<std::sync::Mutex<Option<HostTalkBackBridge>>> =
    std::sync::OnceLock::new();

fn host_talkback_slot() -> &'static std::sync::Mutex<Option<HostTalkBackBridge>> {
    HOST_TALKBACK_BRIDGE.get_or_init(|| std::sync::Mutex::new(None))
}

fn host_talkback_bridge() -> Option<HostTalkBackBridge> {
    let slot = host_talkback_slot().lock().ok()?;
    slot.clone()
}

/// Registers the process-wide host TalkBack bridge (an Android accessibility
/// shim). Registering `None` clears the host bridge, causing
/// [`NativeTalkBackBridge`] to report failure / zero updated nodes.
pub fn register_host_talkback_bridge(bridge: Option<std::sync::Arc<dyn TalkBackBridge>>) {
    if let Ok(mut slot) = host_talkback_slot().lock() {
        *slot = bridge;
    }
}

/// Native TalkBack bridge that forwards to the registered host adapter.
///
/// - Host adapter registered: forwards announce, node update, and action calls.
/// - No adapter registered: returns `false` / `0` like [`NoopTalkBackBridge`].
#[derive(Debug, Default)]
pub struct NativeTalkBackBridge;

impl TalkBackBridge for NativeTalkBackBridge {
    fn announce(&self, text: &str) -> bool {
        if let Some(bridge) = host_talkback_bridge() {
            return bridge.announce(text);
        }
        platform_announce(text)
    }

    fn update_nodes(&self, nodes: &[TalkBackNode]) -> usize {
        host_talkback_bridge().map_or(0, |bridge| bridge.update_nodes(nodes))
    }

    fn perform_action(&self, node_id: u64, action: TalkBackAction) -> bool {
        host_talkback_bridge().is_some_and(|bridge| bridge.perform_action(node_id, action))
    }
}

#[cfg(target_os = "ios")]
fn platform_announce(text: &str) -> bool {
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2_foundation::NSString;

    if text.is_empty() {
        return false;
    }
    // SAFETY: NSString is an Objective-C object and the cast preserves the object.
    let argument = unsafe { Retained::cast_unchecked::<AnyObject>(NSString::from_str(text)) };
    // SAFETY: UIAccessibilityPostNotification with the announcement constant
    // accepts an NSString argument; the static constant is read-only.
    unsafe {
        objc2_ui_kit::UIAccessibilityPostNotification(
            objc2_ui_kit::UIAccessibilityAnnouncementNotification,
            Some(&*argument),
        );
    }
    true
}

#[cfg(not(target_os = "ios"))]
fn platform_announce(_text: &str) -> bool {
    false
}

#[derive(Debug, Default)]
pub struct NoopTalkBackBridge;

impl TalkBackBridge for NoopTalkBackBridge {
    fn announce(&self, _text: &str) -> bool {
        false
    }

    fn update_nodes(&self, _nodes: &[TalkBackNode]) -> usize {
        0
    }

    fn perform_action(&self, _node_id: u64, _action: TalkBackAction) -> bool {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    static TEST_LOCK: Mutex<()> = Mutex::new(());

    #[test]
    fn noop_talkback_bridge_and_node_contract() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let bridge = NoopTalkBackBridge;
        let nodes = vec![TalkBackNode {
            id: 1,
            label: "Submit".into(),
            role: "button".into(),
            focusable: true,
        }];
        assert!(!bridge.announce("Saved"));
        assert_eq!(bridge.update_nodes(&nodes), 0);
        assert!(!bridge.perform_action(1, TalkBackAction::Click));
    }

    #[test]
    fn host_bridge_can_re_register_during_callbacks_without_deadlock() {
        let _guard = TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        struct Reentrant;
        impl TalkBackBridge for Reentrant {
            fn announce(&self, _text: &str) -> bool {
                register_host_talkback_bridge(Some(std::sync::Arc::new(NoopTalkBackBridge)));
                true
            }
            fn update_nodes(&self, _nodes: &[TalkBackNode]) -> usize {
                register_host_talkback_bridge(None);
                1
            }
            fn perform_action(&self, _node_id: u64, _action: TalkBackAction) -> bool {
                register_host_talkback_bridge(None);
                true
            }
        }
        let bridge = NativeTalkBackBridge;
        register_host_talkback_bridge(Some(std::sync::Arc::new(Reentrant)));
        assert!(bridge.announce("hello"));
        register_host_talkback_bridge(Some(std::sync::Arc::new(Reentrant)));
        assert_eq!(bridge.update_nodes(&[]), 1);
        register_host_talkback_bridge(Some(std::sync::Arc::new(Reentrant)));
        assert!(bridge.perform_action(1, TalkBackAction::Click));
        register_host_talkback_bridge(None);
    }
}
