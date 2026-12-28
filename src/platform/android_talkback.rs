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

    #[test]
    fn noop_talkback_bridge_and_node_contract() {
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
}
