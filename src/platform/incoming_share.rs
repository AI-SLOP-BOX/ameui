//! Incoming shared text, links and files queue (#1437).

use std::collections::VecDeque;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SharedItem {
    Text(String),
    Link(String),
    File { path: String, mime_type: String },
}

/// Bounded FIFO queue for items shared into the app from other OS apps (#1437).
#[derive(Debug)]
pub struct IncomingShareQueue {
    cap: usize,
    items: VecDeque<SharedItem>,
}

impl IncomingShareQueue {
    pub fn new(cap: usize) -> Self {
        Self {
            cap: cap.max(1),
            items: VecDeque::new(),
        }
    }

    pub fn push(&mut self, item: SharedItem) {
        if self.items.len() >= self.cap {
            self.items.pop_front();
        }
        self.items.push_back(item);
    }

    pub fn drain_all(&mut self) -> Vec<SharedItem> {
        self.items.drain(..).collect()
    }

    pub fn len(&self) -> usize {
        self.items.len()
    }

    pub fn is_empty(&self) -> bool {
        self.items.is_empty()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bounded_share_queue_evicts_oldest_and_drains() {
        let mut q = IncomingShareQueue::new(2);
        q.push(SharedItem::Text("old".into()));
        q.push(SharedItem::Link("https://example.com".into()));
        q.push(SharedItem::File {
            path: "/tmp/a.png".into(),
            mime_type: "image/png".into(),
        });
        assert_eq!(q.len(), 2);
        let drained = q.drain_all();
        assert!(q.is_empty());
        assert!(matches!(&drained[0], SharedItem::Link(u) if u == "https://example.com"));
        assert!(
            matches!(&drained[1], SharedItem::File { mime_type, .. } if mime_type == "image/png")
        );
    }
}
