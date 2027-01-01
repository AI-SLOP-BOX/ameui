//! Causal text CRDT (RGA-style) for collaborative editing (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

use std::collections::{HashMap, HashSet};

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
    delete_count: u32,
}

#[derive(Debug, Clone, Copy)]
struct PendingInsert {
    id: OpId,
    after: OpId,
    ch: char,
}

/// Deterministic RGA text sequence supporting out-of-order peer operation convergence.
#[derive(Debug, Default, Clone)]
pub struct CrdtText {
    client_id: u64,
    next_seq: u64,
    nodes: Vec<Node>,
    pending_inserts: Vec<PendingInsert>,
    pending_deletes: HashMap<OpId, u32>,
}

impl CrdtText {
    pub fn new(client_id: u64) -> Self {
        Self {
            client_id,
            next_seq: 1,
            nodes: Vec::new(),
            pending_inserts: Vec::new(),
            pending_deletes: HashMap::new(),
        }
    }

    /// Fallible variant of [`Self::insert_at`] that returns an error instead of
    /// reusing a saturated `u64::MAX` Lamport sequence number.
    pub fn try_insert_at(&mut self, visible_idx: usize, ch: char) -> Result<TextOp, &'static str> {
        if self.next_seq == u64::MAX {
            return Err("Lamport sequence exhausted");
        }
        Ok(self.insert_at(visible_idx, ch))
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
                if self.nodes.iter().any(|n| n.id == id)
                    || self.pending_inserts.iter().any(|p| p.id == id)
                {
                    return;
                }
                self.next_seq = self.next_seq.max(id.seq.saturating_add(1));
                if let Some(aid) = after
                    && !self.nodes.iter().any(|n| n.id == aid)
                {
                    self.pending_inserts
                        .push(PendingInsert { id, after: aid, ch });
                    return;
                }
                self.place_insert(id, after, ch);
                self.drain_pending_inserts();
            }
            TextOp::Delete { target } => {
                if let Some(node) = self.nodes.iter_mut().find(|n| n.id == target) {
                    node.deleted = true;
                    node.delete_count = node.delete_count.saturating_add(1);
                } else {
                    let count = self.pending_deletes.entry(target).or_insert(0);
                    *count = count.saturating_add(1);
                }
            }
        }
    }

    /// Reverses a tombstone deletion for collaborative undo, keeping the CRDT
    /// node identity intact. Removes a matching pending delete if the target
    /// insert has not arrived yet.
    pub(crate) fn undelete(&mut self, target: OpId) -> bool {
        if let Some(node) = self.nodes.iter_mut().find(|n| n.id == target) {
            if node.delete_count == 0 {
                return false;
            }
            node.delete_count -= 1;
            node.deleted = node.delete_count > 0;
            return true;
        }
        if let Some(count) = self.pending_deletes.get_mut(&target) {
            *count = count.saturating_sub(1);
            if *count == 0 {
                self.pending_deletes.remove(&target);
            }
            return true;
        }
        false
    }

    pub fn text(&self) -> String {
        self.nodes
            .iter()
            .filter(|n| !n.deleted)
            .map(|n| n.ch)
            .collect()
    }

    pub(crate) fn visible_ids(&self) -> Vec<OpId> {
        self.nodes
            .iter()
            .filter(|n| !n.deleted)
            .map(|n| n.id)
            .collect()
    }

    fn place_insert(&mut self, id: OpId, after: Option<OpId>, ch: char) {
        let mut pos = match after {
            None => 0,
            Some(aid) => self
                .nodes
                .iter()
                .position(|n| n.id == aid)
                .map(|i| i + 1)
                .unwrap_or(self.nodes.len()),
        };
        // Deterministic tie-breaking: higher OpId goes first among siblings with same `after`,
        // skipping each higher-priority sibling's entire descendant subtree.
        while pos < self.nodes.len() && self.nodes[pos].after == after && self.nodes[pos].id > id {
            pos = self.subtree_end(pos);
        }
        let delete_count = self.pending_deletes.remove(&id).unwrap_or(0);
        let deleted = delete_count > 0;
        self.nodes.insert(
            pos,
            Node {
                id,
                after,
                ch,
                deleted,
                delete_count,
            },
        );
    }

    fn subtree_end(&self, root_idx: usize) -> usize {
        let mut in_subtree = HashSet::new();
        in_subtree.insert(self.nodes[root_idx].id);
        let mut idx = root_idx + 1;
        while idx < self.nodes.len() {
            if let Some(parent) = self.nodes[idx].after
                && in_subtree.contains(&parent)
            {
                in_subtree.insert(self.nodes[idx].id);
                idx += 1;
            } else {
                break;
            }
        }
        idx
    }

    fn drain_pending_inserts(&mut self) {
        loop {
            let Some(pos) = self
                .pending_inserts
                .iter()
                .position(|pending| self.nodes.iter().any(|n| n.id == pending.after))
            else {
                break;
            };
            let pending = self.pending_inserts.remove(pos);
            self.place_insert(pending.id, Some(pending.after), pending.ch);
        }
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
    fn undelete_keeps_node_deleted_while_other_deletes_remain() {
        let mut doc = CrdtText::new(1);
        let insert = doc.insert_at(0, 'A');
        let TextOp::Insert { id, .. } = insert else {
            unreachable!()
        };
        let delete = TextOp::Delete { target: id };
        doc.apply(&delete);
        doc.apply(&delete);
        assert_eq!(doc.text(), "");
        assert!(doc.undelete(id));
        assert_eq!(doc.text(), "");
        assert!(doc.undelete(id));
        assert_eq!(doc.text(), "A");
        assert!(!doc.undelete(id));
    }

    #[test]
    fn pending_delete_count_saturates_instead_of_overflowing() {
        let mut doc = CrdtText::new(1);
        let target = OpId {
            seq: 7,
            client_id: 42,
        };
        doc.pending_deletes.insert(target, u32::MAX);
        doc.apply(&TextOp::Delete { target });
        assert_eq!(doc.pending_deletes.get(&target), Some(&u32::MAX));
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

    #[test]
    fn concurrent_siblings_with_descendants_converge_across_peers() {
        let mut a = CrdtText::new(1);
        let mut b = CrdtText::new(2);
        let mut c = CrdtText::new(3);

        let op_a1 = a.insert_at(0, 'A');
        let op_a2 = a.insert_at(1, 'a');
        let op_b1 = b.insert_at(0, 'B');

        // Peer A receives B after inserting A and child a.
        a.apply(&op_b1);
        // Peer B receives A then a after inserting B.
        b.apply(&op_a1);
        b.apply(&op_a2);
        // Peer C receives child a before parent A, and B last.
        c.apply(&op_a2);
        c.apply(&op_a1);
        c.apply(&op_b1);

        assert_eq!(a.text(), "BAa");
        assert_eq!(b.text(), "BAa");
        assert_eq!(c.text(), "BAa");
    }

    #[test]
    fn delete_before_insert_and_duplicates_converge() {
        let mut a = CrdtText::new(1);
        let mut b = CrdtText::new(2);

        let op_a1 = a.insert_at(0, 'A');
        let del_a1 = a.delete_at(0).unwrap();
        let op_a2 = a.insert_at(0, 'Z');

        // Deliver delete before insert and duplicate ops.
        b.apply(&del_a1);
        b.apply(&del_a1);
        b.apply(&op_a2);
        b.apply(&op_a1);
        b.apply(&op_a1);

        assert_eq!(a.text(), "Z");
        assert_eq!(b.text(), "Z");
    }
}
