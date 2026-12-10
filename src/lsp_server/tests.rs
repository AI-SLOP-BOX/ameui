use super::*;
use std::io::Cursor;

fn frame(msg: &Value) -> Vec<u8> {
    let mut out = Vec::new();
    write_message(&mut out, msg).expect("frame message");
    out
}

fn read_all_messages(bytes: &[u8]) -> Vec<Value> {
    let mut cursor = Cursor::new(bytes);
    let mut out = Vec::new();
    while let Some(msg) = read_message(&mut cursor).expect("parse response") {
        out.push(msg);
    }
    out
}

const SAMPLE_AME: &str = r#"app Demo {
  window { title: "Demo" size: 480, 360 min_size: 320, 240 }
  bind count: Int = 0;

  action increment {
    count = count + 1;
  }

  view {
    VStack(spacing: 12) {
      Text("count: {count}")
      Button("Add", action: increment)
      Icon("trash", 16)
    }
  }
}
"#;

#[test]
fn lsp_initialize_shutdown_exit_roundtrip() {
    let mut input = Vec::new();
    input.extend(frame(&json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": { "capabilities": {} }
    })));
    input.extend(frame(&json!({
        "jsonrpc": "2.0",
        "method": "initialized",
        "params": {}
    })));
    input.extend(frame(&json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "shutdown"
    })));
    input.extend(frame(&json!({
        "jsonrpc": "2.0",
        "method": "exit"
    })));

    let mut output = Vec::new();
    serve(Cursor::new(input), &mut output).expect("serve");
    let responses = read_all_messages(&output);
    assert_eq!(responses.len(), 2);
    assert_eq!(responses[0]["id"], 1);
    assert_eq!(
        responses[0]["result"]["capabilities"]["textDocumentSync"]["change"],
        2
    );
    assert_eq!(
        responses[0]["result"]["capabilities"]["renameProvider"]["prepareProvider"],
        true
    );
    assert_eq!(responses[1]["id"], 2);
    assert_eq!(responses[1]["result"], Value::Null);
}

#[test]
fn lsp_diagnostics_publish_and_clear_on_incremental_edit() {
    let uri = "file:///tmp/demo.ame";
    let broken = "app Demo {\n  window { title: \"Demo\" size: 480, 360 min_size: 320, 240 }\n  view {\n    UnknownWidget()\n  }\n}\n";

    let mut input = Vec::new();
    input.extend(frame(&json!({
        "jsonrpc": "2.0",
        "method": "textDocument/didOpen",
        "params": {
            "textDocument": {
                "uri": uri,
                "languageId": "ame",
                "version": 1,
                "text": broken
            }
        }
    })));
    input.extend(frame(&json!({
        "jsonrpc": "2.0",
        "method": "textDocument/didChange",
        "params": {
            "textDocument": { "uri": uri, "version": 2 },
            "contentChanges": [{
                "range": {
                    "start": { "line": 3, "character": 4 },
                    "end": { "line": 3, "character": 19 }
                },
                "text": "Text(\"ok\")"
            }]
        }
    })));
    input.extend(frame(&json!({
        "jsonrpc": "2.0",
        "method": "textDocument/didClose",
        "params": { "textDocument": { "uri": uri } }
    })));
    input.extend(frame(&json!({ "jsonrpc": "2.0", "method": "exit" })));

    let mut output = Vec::new();
    serve(Cursor::new(input), &mut output).expect("serve");
    let msgs = read_all_messages(&output);
    assert_eq!(msgs.len(), 3);
    assert_eq!(msgs[0]["method"], "textDocument/publishDiagnostics");
    assert!(
        !msgs[0]["params"]["diagnostics"]
            .as_array()
            .unwrap()
            .is_empty(),
        "expected error diagnostic for UnknownWidget"
    );
    assert_eq!(msgs[1]["params"]["diagnostics"], json!([]));
    assert_eq!(msgs[2]["params"]["diagnostics"], json!([]));
}

#[test]
fn lsp_completion_hover_definition_symbols_rename_and_semantic_tokens() {
    let uri = "file:///tmp/sample.ame";
    let mut input = Vec::new();
    input.extend(frame(&json!({
        "jsonrpc": "2.0",
        "method": "textDocument/didOpen",
        "params": {
            "textDocument": {
                "uri": uri,
                "languageId": "ame",
                "version": 1,
                "text": SAMPLE_AME
            }
        }
    })));
    // Icon string completion inside `      Icon("trash", 16)` at `Icon("tr` (line 12, col 14)
    input.extend(frame(&json!({
        "jsonrpc": "2.0",
        "id": 10,
        "method": "textDocument/completion",
        "params": {
            "textDocument": { "uri": uri },
            "position": { "line": 12, "character": 14 }
        }
    })));
    // Hover on `count` in `    count = count + 1;` (line 5, col 5)
    input.extend(frame(&json!({
        "jsonrpc": "2.0",
        "id": 11,
        "method": "textDocument/hover",
        "params": {
            "textDocument": { "uri": uri },
            "position": { "line": 5, "character": 5 }
        }
    })));
    // Go to definition on `increment` in `      Button("Add", action: increment)` (line 11, col 30)
    input.extend(frame(&json!({
        "jsonrpc": "2.0",
        "id": 12,
        "method": "textDocument/definition",
        "params": {
            "textDocument": { "uri": uri },
            "position": { "line": 11, "character": 30 }
        }
    })));
    // Document symbols
    input.extend(frame(&json!({
        "jsonrpc": "2.0",
        "id": 13,
        "method": "textDocument/documentSymbol",
        "params": { "textDocument": { "uri": uri } }
    })));
    // PrepareRename & Rename `count` -> `total` (line 5, col 5)
    input.extend(frame(&json!({
        "jsonrpc": "2.0",
        "id": 14,
        "method": "textDocument/prepareRename",
        "params": {
            "textDocument": { "uri": uri },
            "position": { "line": 5, "character": 5 }
        }
    })));
    input.extend(frame(&json!({
        "jsonrpc": "2.0",
        "id": 15,
        "method": "textDocument/rename",
        "params": {
            "textDocument": { "uri": uri },
            "position": { "line": 5, "character": 5 },
            "newName": "total"
        }
    })));
    // Semantic tokens
    input.extend(frame(&json!({
        "jsonrpc": "2.0",
        "id": 16,
        "method": "textDocument/semanticTokens/full",
        "params": { "textDocument": { "uri": uri } }
    })));
    input.extend(frame(&json!({ "jsonrpc": "2.0", "method": "exit" })));

    let mut output = Vec::new();
    serve(Cursor::new(input), &mut output).expect("serve");
    let msgs = read_all_messages(&output);

    let by_id = |id: i64| -> &Value {
        msgs.iter()
            .find(|m| m.get("id").and_then(Value::as_i64) == Some(id))
            .expect("response id")
    };

    assert_eq!(
        msgs[0]["params"]["diagnostics"],
        json!([]),
        "SAMPLE_AME should compile cleanly"
    );
    // Completion includes "trash"
    let comp_items = by_id(10)["result"].as_array().unwrap();
    assert!(comp_items.iter().any(|item| item["label"] == "trash"));

    // Hover mentions `count`
    let hover_md = by_id(11)["result"]["contents"]["value"].as_str().unwrap();
    assert!(hover_md.contains("count"));

    // Definition jumps to `action increment` on line 4
    let def_res = &by_id(12)["result"];
    assert_eq!(def_res["uri"], uri);
    assert_eq!(def_res["range"]["start"]["line"], 4);

    // Document symbols contain Demo, count, increment
    let syms = by_id(13)["result"].as_array().unwrap();
    assert!(syms.iter().any(|s| s["name"] == "Demo"));
    assert!(syms.iter().any(|s| s["name"] == "count"));
    assert!(syms.iter().any(|s| s["name"] == "increment"));

    // PrepareRename placeholder is `count`
    assert_eq!(by_id(14)["result"]["placeholder"], "count");

    // Rename produces edits for `count`
    let edits = by_id(15)["result"]["changes"][uri].as_array().unwrap();
    assert!(edits.len() >= 3);
    assert!(edits.iter().all(|e| e["newText"] == "total"));

    // Semantic tokens non-empty and multiple of 5
    let tok_data = by_id(16)["result"]["data"].as_array().unwrap();
    assert!(!tok_data.is_empty());
    assert_eq!(tok_data.len() % 5, 0);
}

#[test]
fn lsp_supports_formatting_references_and_named_breakpoints() {
    let uri = "file:///workspace/bp_grid.ame";
    let unformatted = concat!(
        "app Demo {\n",
        "breakpoint Compact = 640\n",
        "window { title: \"Demo\" size: 640, 480 min_size: 320, 240 }\n",
        "view {\n",
        "Responsive(breakpoint: Compact) {\n",
        "narrow: Text(\"Small\")\n",
        "wide: Text(\"Large\")\n",
        "}\n",
        "}\n",
        "}\n",
    );

    let mut input = Vec::new();
    input.extend(frame(&json!({
        "jsonrpc": "2.0",
        "id": 1,
        "method": "initialize",
        "params": { "capabilities": {} }
    })));
    input.extend(frame(&json!({
        "jsonrpc": "2.0",
        "method": "textDocument/didOpen",
        "params": {
            "textDocument": { "uri": uri, "languageId": "ame", "version": 1, "text": unformatted }
        }
    })));
    // Find references for `Compact` (line 1, col 11)
    input.extend(frame(&json!({
        "jsonrpc": "2.0",
        "id": 2,
        "method": "textDocument/references",
        "params": {
            "textDocument": { "uri": uri },
            "position": { "line": 1, "character": 11 },
            "context": { "includeDeclaration": true }
        }
    })));
    // Find references excluding declaration
    input.extend(frame(&json!({
        "jsonrpc": "2.0",
        "id": 3,
        "method": "textDocument/references",
        "params": {
            "textDocument": { "uri": uri },
            "position": { "line": 1, "character": 11 },
            "context": { "includeDeclaration": false }
        }
    })));
    // Format document
    input.extend(frame(&json!({
        "jsonrpc": "2.0",
        "id": 4,
        "method": "textDocument/formatting",
        "params": {
            "textDocument": { "uri": uri },
            "options": { "tabSize": 4, "insertSpaces": true }
        }
    })));
    input.extend(frame(&json!({ "jsonrpc": "2.0", "method": "exit" })));

    let mut output = Vec::new();
    serve(Cursor::new(input), &mut output).expect("serve");
    let msgs = read_all_messages(&output);
    let by_id = |id: i64| -> &Value {
        msgs.iter()
            .find(|m| m.get("id").and_then(Value::as_i64) == Some(id))
            .expect("response id")
    };

    // Capabilities advertise formatting and references
    let caps = &by_id(1)["result"]["capabilities"];
    assert_eq!(caps["documentFormattingProvider"], json!(true));
    assert_eq!(caps["referencesProvider"], json!(true));

    // References include declaration + Responsive usage
    let refs_all = by_id(2)["result"].as_array().unwrap();
    assert_eq!(refs_all.len(), 2);
    let refs_no_decl = by_id(3)["result"].as_array().unwrap();
    assert_eq!(refs_no_decl.len(), 1);
    assert_eq!(refs_no_decl[0]["range"]["start"]["line"], 4);

    // Formatting returns full-document edit
    let fmt_edits = by_id(4)["result"].as_array().unwrap();
    assert_eq!(fmt_edits.len(), 1);
    let formatted_text = fmt_edits[0]["newText"].as_str().unwrap();
    assert!(
        formatted_text.contains("    breakpoint Compact = 640")
            || formatted_text.contains("  breakpoint Compact = 640")
    );
}
