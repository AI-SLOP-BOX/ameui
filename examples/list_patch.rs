//! Host-side incremental list update (REQ-232 list-diff update):
//! Apply a typed sequence of edits to a `List<Record>` binding atomically
//! instead of re-serializing the whole collection.

use std::collections::BTreeMap;

use ame_ui::lang::{ListEdit, Value, compile};

struct App {
    ui: ame_ui::lang::AmeRuntime,
}

impl App {
    fn new() -> Result<Self, Box<dyn std::error::Error>> {
        let source = r#"
app PatchHost {
  window { title: "Patch host" size: 560, 320 min_size: 400, 240 }
  record LayerRow { id: Int; name: String; visible: Bool; }
  bind layers: List<LayerRow> = [
    { id: 1, name: "Composition", visible: true },
    { id: 2, name: "Emitter",     visible: true }
  ];
  view { Text("probe") }
}
"#;
        let runtime = compile("list_patch.ame", source)?;
        Ok(Self { ui: runtime })
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let mut app = App::new()?;
    let mk = |id: i64, name: &str, visible: bool| {
        Value::Record(BTreeMap::from([
            ("id".to_owned(), Value::Int(id)),
            ("name".to_owned(), Value::String(name.to_owned())),
            ("visible".to_owned(), Value::Bool(visible)),
        ]))
    };
    // Patch: rename one layer and add a third.
    app.ui.apply_list_patch(
        "layers",
        &[
            ListEdit::Replace {
                index: 1,
                record: mk(2, "Emitter (edited)", true),
            },
            ListEdit::Insert {
                index: 2,
                record: mk(3, "Force Field", false),
            },
        ],
    )?;
    let rows = app.ui.state("layers").expect("layers bound").clone();
    let Value::List(items) = rows else {
        panic!("expected list");
    };
    for item in items {
        if let Value::Record(fields) = item
            && let (Some(Value::String(name)), Some(Value::Bool(visible))) =
                (fields.get("name"), fields.get("visible"))
        {
            println!("{name} (visible: {visible})");
        }
    }
    Ok(())
}
