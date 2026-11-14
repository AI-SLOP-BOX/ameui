//! Example host for lazy loading an intentionally very large virtualized list.
//!
//! Feeds 100,000 fabricated records to a windowed `VirtualList` without
//! materializing the full range through the binding. Only the 12 visible
//! rows are held in memory at a time.

use ame_ui::{lang::Value, lazy_list::LazyWindow};
use std::collections::BTreeMap;

fn fake_record(id: usize) -> Value {
    let mut record = BTreeMap::new();
    record.insert("id".to_owned(), Value::Int(id as i64));
    record.insert("name".to_owned(), Value::String(format!("Item {id}")));
    Value::Record(record)
}

fn main() {
    let window = LazyWindow::new(
        "items",
        100_000,
        "id",
        |range| range.map(fake_record).collect(),
    );
    let first = window.load_window(400..412);
    println!("loaded moveable window of {} records from a 100,000 row source", first.len());
    assert_eq!(first.len(), 12);

    let tail = window.load_window(99_900..99_905);
    println!("tail window: {} records", tail.len());
    assert_eq!(tail.len(), 5);
}
