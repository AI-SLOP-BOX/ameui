//! Causal text CRDT (RGA-style) for collaborative editing (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct OpId {
    pub seq: u64,
    pub client_id: u64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TextOp {
    Insert {
        id: OpId,
        after: Option<OpId>,
        ch: char,
    },
    Delete {
        target: OpId,
    },
}

#[derive(Debug, Clone)]
struct Node {
    id: OpId,
    after: Option<OpId>,
    ch: char,
    deleted: bool,
}

/// Deterministic RGA text sequence supporting out-of-order peer operation convergence.
#[derive(Debug, Default, Clone)]
pub struct CrdtText {
    client_id: u64,
    next_seq: u64,
    nodes: Vec<Node>,
}

impl CrdtText {
    pub fn new(client_id: u64) -> Self {
        Self {
            client_id,
            next_seq: 1,
            nodes: Vec::new(),
        }
    }

    pub fn insert_at(&mut self, visible_idx: usize, ch: char) -> TextOp {
        let after = if visible_idx == 0 {
            None
        } else {
            self.visible_op_id(visible_idx - 1)
                .or_else(|| self.nodes.iter().rev().find(|n| !n.deleted).map(|n| n.id))
        };
        let id = OpId {
            seq: self.next_seq,
            client_id: self.client_id,
        };
        self.next_seq = self.next_seq.saturating_add(1);
        let op = TextOp::Insert { id, after, ch };
        self.apply(&op);
        op
    }

    pub fn delete_at(&mut self, visible_idx: usize) -> Option<TextOp> {
        let target = self.visible_op_id(visible_idx)?;
        let op = TextOp::Delete { target };
        self.apply(&op);
        Some(op)
    }

    pub fn apply(&mut self, op: &TextOp) {
        match *op {
            TextOp::Insert { id, after, ch } => {
                if self.nodes.iter().any(|n| n.id == id) {
                    return;
                }
                self.next_seq = self.next_seq.max(id.seq.saturating_add(1));
                let mut pos = match after {
                    None => 0,
                    Some(aid) => self
                        .nodes
                        .iter()
                        .position(|n| n.id == aid)
                        .map(|i| i + 1)
                        .unwrap_or(self.nodes.len()),
                };
                // Deterministic tie-breaking: higher OpId goes first among siblings with same `after`.
                while pos < self.nodes.len()
                    && self.nodes[pos].after == after
                    && self.nodes[pos].id > id
                {
                    pos += 1;
                }
                self.nodes.insert(
                    pos,
                    Node {
                        id,
                        after,
                        ch,
                        deleted: false,
                    },
                );
            }
            TextOp::Delete { target } => {
                if let Some(node) = self.nodes.iter_mut().find(|n| n.id == target) {
                    node.deleted = true;
                }
            }
        }
    }

    pub fn text(&self) -> String {
        self.nodes
            .iter()
            .filter(|n| !n.deleted)
            .map(|n| n.ch)
            .collect()
    }

    fn visible_op_id(&self, visible_idx: usize) -> Option<OpId> {
        self.nodes
            .iter()
            .filter(|n| !n.deleted)
            .nth(visible_idx)
            .map(|n| n.id)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concurrent_inserts_converge_across_peers() {
        let mut a = CrdtText::new(1);
        let mut b = CrdtText::new(2);

        let op_a1 = a.insert_at(0, 'A');
        let op_b1 = b.insert_at(0, 'B');

        a.apply(&op_b1);
        b.apply(&op_a1);
        assert_eq!(a.text(), b.text());
        assert_eq!(a.text(), "BA");

        let del = a.delete_at(0).unwrap();
        b.apply(&del);
        assert_eq!(a.text(), "A");
        assert_eq!(b.text(), "A");
    }

    #[test]
    fn max_seq_op_does_not_overflow() {
        let mut doc = CrdtText::new(1);
        let max_op = TextOp::Insert {
            id: OpId {
                seq: u64::MAX,
                client_id: 99,
            },
            after: None,
            ch: 'X',
        };
        doc.apply(&max_op);
        assert_eq!(doc.text(), "X");
        let _ = doc.insert_at(1, 'Y');
        assert_eq!(doc.text(), "XY");
    }
}
