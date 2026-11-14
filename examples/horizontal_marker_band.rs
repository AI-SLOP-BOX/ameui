//! Horizontal marker band with windowed ForEach.
//!
//! A host-side example showing how a Rust host can compose `HorizontalScrollView`
//! + pure `ForEach` + `requested_virtual_list_ranges` semantics to render a
//! bounded window of a huge marker collection. The pattern does not wait for
//! the `.ame`-side `HorizontalVirtualList` DSL keyword — host only re-binds the
//! visible slice on each `set_virtual_list_ranges` push from the harness.
//!
//! Run with `cargo run --example horizontal_marker_band`.

use std::collections::BTreeMap;

use ame_ui::{
    lang::Value,
    lazy_list::LazyWindow,
};

fn fake_marker(id: usize) -> Value {
    let mut record = BTreeMap::new();
    record.insert("id".to_owned(), Value::Int(id as i64));
    record.insert("name".to_owned(), Value::String(format!("Marker {id}")));
    record.insert("kind".to_owned(), Value::String(if id % 7 == 0 { "beat".to_owned() } else { "cut".to_owned() }));
    Value::Record(record)
}

fn main() {
    // A 100,000-marker composition is the Kagari scale documented in the
    // requests for the horizontal marker band.
    let window = LazyWindow::new("markers", 100_000, "id", |range| {
        range.map(fake_marker).collect()
    });
    let first = window.load_window(0..12);
    println!(
        "markers 0..12 loaded = {} records (window slice pattern)",
        first.len()
    );
    let middle = window.load_window(40_000..40_012);
    println!(
        "markers 40000..40012 loaded = {} records",
        middle.len()
    );
    let tail = window.load_window(99_900..99_905);
    println!("markers 99900..99905 loaded = {} records", tail.len());
    // The same pattern applies to the .ame side: VirtualList would build only
    // the visible window when the host binds a partial slice and declares
    // `set_virtual_list_window(.ame_binding, 5000, 100000, window)`.
    println!("see examples/large_lazy_list.rs and REQUESTS.md for the full lazy-list story");
}
