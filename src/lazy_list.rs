//! Host-side helpers for binding large datasets to windowed `.ame` views
//! without materializing every record at once.
//!
//! # Why this exists
//!
//! `.ame` binds large collections through ordinary `List<Record>` state, but a
//! 100,000-row source should not allocate a 100,000-element `Vec<Value>` on
//! every frame the host wants to ship. A [`LazyWindow`] lets the host decide
//! which rows to feed into the binding for the window the renderer is about
//! to visit — typically via `AmeRuntime::set_binding` with the filled window
//! plus a separate `AmeRuntime::set_virtual_list_ranges` reservation from the
//! window runtime (`crate::widgets` or the `amec` harness).
//!
//! # Protocol
//!
//! 1. Host registers a [`LazyWindow`] with a stable key field for ordering
//!    and a deterministic total row count.
//! 2. Host subscribes to range notifications (the set of visible rows the
//!    tree has decided to draw) and calls [`LazyWindow::load_window`] to obtain
//!    only the records in that range.
//! 3. Host sets the binding value with exactly those records.
//! 4. The host may later discard the binding and re-fill any range, since the
//!    `LazyWindow::load_window` function is pure over the requested range.

use std::ops::Range;

use crate::lang::{AmeRuntime, Value};

/// Configuration describing one large record source for windowed `.ame` access.
pub struct LazyWindow {
    pub binding_name: String,
    pub total_rows: usize,
    pub key_field: &'static str,
    /// Caller-defined row generator. Called with a range whose `start` is the
    /// absolute index of the row requested. Must produce exactly `range.len()`
    /// rows. Consumed in order to feed the `.ame` lowering's window logic.
    pub materialize: Box<dyn Fn(Range<usize>) -> Vec<Value> + Send>,
}

impl LazyWindow {
    pub fn new(
        binding_name: impl Into<String>,
        total_rows: usize,
        key_field: &'static str,
        materialize: impl Fn(Range<usize>) -> Vec<Value> + Send + 'static,
    ) -> Self {
        Self {
            binding_name: binding_name.into(),
            total_rows,
            key_field,
            materialize: Box::new(materialize),
        }
    }

    /// Loads only the requested range, clamped to the declared total row count.
    pub fn load_window(&self, range: Range<usize>) -> Vec<Value> {
        let start = range.start.min(self.total_rows);
        let end = range.end.min(self.total_rows);
        (self.materialize)(start..end)
    }

    /// Declares `self.binding_name` as the visible range `range` by setting the
    /// binding to a list containing exactly those records. The caller should
    /// subsequently call the app's `set_virtual_list_ranges` (or rely on the
    /// `.ame` runtime to observe the assignment) to inform the tree which
    /// rows are currently materialized.
    pub fn set_binding(
        &self,
        runtime: &mut AmeRuntime,
        range: Range<usize>,
    ) -> Result<(), LazyWindowError> {
        let records = self.load_window(range);
        runtime
            .set_binding(&self.binding_name, Value::List(records))
            .map_err(|error| LazyWindowError::BindingFailed {
                name: self.binding_name.clone(),
                message: error.to_string(),
            })
    }
}

#[derive(Debug)]
pub enum LazyWindowError {
    BindingFailed { name: String, message: String },
}

impl std::fmt::Display for LazyWindowError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::BindingFailed { name, message } => {
                write!(formatter, "failed to set binding {name}: {message}")
            }
        }
    }
}

impl std::error::Error for LazyWindowError {}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lang::Value;
    use std::collections::BTreeMap;

    fn fake_record(id: usize) -> Value {
        let mut record = BTreeMap::new();
        record.insert("id".to_owned(), Value::Int(id as i64));
        Value::Record(record)
    }

    #[test]
    fn lazy_window_only_loads_requested_range() {
        let window = LazyWindow::new(
            "items",
            100_000,
            "id",
            |range| range.map(fake_record).collect(),
        );
        let loaded = window.load_window(400..411);
        assert_eq!(loaded.len(), 11);
        for (offset, item) in loaded.iter().enumerate() {
            let Value::Record(fields) = item else {
                panic!("expected record");
            };
            assert_eq!(fields["id"], Value::Int((400 + offset as usize) as i64));
        }
    }

    #[test]
    fn lazy_window_clamps_out_of_range_indices() {
        let window = LazyWindow::new(
            "items",
            3,
            "id",
            |range| range.map(fake_record).collect(),
        );
        let loaded = window.load_window(1..1000);
        assert_eq!(loaded.len(), 2);
    }

    #[test]
    fn lazy_window_handles_zero_rows() {
        let window = LazyWindow::new(
            "items",
            0,
            "id",
            |range| range.map(fake_record).collect(),
        );
        assert!(window.load_window(0..100).is_empty());
    }
}
