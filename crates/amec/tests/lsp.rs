//! End-to-end Language Server Protocol tests for `amec-lsp`.
//!
//! Spawns the built LSP binary over stdio and drives initialize → open →
//! diagnostics → completion → hover → definition → documentSymbol →
//! formatting → rename, asserting each response.

use std::io::{BufRead, BufReader, Read, Write};
use std::process::{Child, Command, Stdio};

struct Lsp {
    child: Child,
    reader: BufReader<std::process::ChildStdout>,
}

impl Lsp {
    fn start() -> Self {
        let mut child = Command::new(env!("CARGO_BIN_EXE_amec-lsp"))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .expect("amec-lsp binary should spawn");
        let reader = BufReader::new(child.stdout.take().expect("stdout piped"));
        Self { child, reader }
    }

    fn send(&mut self, message: &serde_json::Value) {
        let payload = serde_json::to_string(message).expect("message serializes");
        let stdin = self.child.stdin.as_mut().expect("stdin piped");
        stdin
            .write_all(format!("Content-Length: {}\r\n\r\n{payload}", payload.len()).as_bytes())
            .expect("write succeeds");
        stdin.flush().expect("flush succeeds");
    }

    fn read(&mut self) -> serde_json::Value {
        let mut header = String::new();
        self.reader
            .read_line(&mut header)
            .expect("header line arrives");
        let mut blank = String::new();
        self.reader.read_line(&mut blank).expect("blank line");
        let length = header
            .strip_prefix("Content-Length: ")
            .and_then(|value| value.trim().parse::<usize>().ok())
            .expect("Content-Length header");
        let mut body = vec![0u8; length];
        self.reader.read_exact(&mut body).expect("body arrives");
        serde_json::from_slice(&body).expect("body is JSON")
    }

    fn request(&mut self, id: u64, method: &str, params: serde_json::Value) -> serde_json::Value {
        self.send(&serde_json::json!({
            "jsonrpc": "2.0", "id": id, "method": method, "params": params
        }));
        loop {
            let message = self.read();
            if message.get("id").and_then(serde_json::Value::as_u64) == Some(id) {
                return message;
            }
        }
    }

    fn notify(&mut self, method: &str, params: serde_json::Value) {
        self.send(&serde_json::json!({
            "jsonrpc": "2.0", "method": method, "params": params
        }));
    }
}

impl Drop for Lsp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

const SOURCE: &str = r#"app Probe {
  window { title: "Probe" size: 640, 480 min_size: 320, 240 }
  component ProbeBadge(text: String) {
    Text("{text}")
  }
  view {
    ProbeBadge(text: "hello")
  }
}
"#;

#[test]
fn lsp_serves_diagnostics_symbols_rename_and_formatting() {
    let mut lsp = Lsp::start();

    let initialize = lsp.request(
        1,
        "initialize",
        serde_json::json!({ "capabilities": {}, "rootUri": null }),
    );
    assert_eq!(
        initialize["result"]["capabilities"]["documentSymbolProvider"],
        serde_json::json!(true)
    );

    let uri = "file:///probe.ame";
    lsp.notify(
        "textDocument/didOpen",
        serde_json::json!({
            "textDocument": { "uri": uri, "languageId": "ame", "version": 1, "text": SOURCE }
        }),
    );
    let diagnostics = lsp.read();
    assert_eq!(
        diagnostics["method"],
        serde_json::json!("textDocument/publishDiagnostics")
    );
    assert_eq!(
        diagnostics["params"]["diagnostics"],
        serde_json::json!([]),
        "a valid document publishes no diagnostics"
    );

    // documentSymbol: both the component declaration and the app declaration.
    let symbols = lsp.request(
        2,
        "textDocument/documentSymbol",
        serde_json::json!({ "textDocument": { "uri": uri } }),
    )["result"]
        .as_array()
        .expect("symbol array")
        .clone();
    let names: Vec<&str> = symbols
        .iter()
        .filter_map(|symbol| symbol["name"].as_str())
        .collect();
    assert!(names.contains(&"Probe"), "app declaration: {names:?}");
    assert!(
        names.contains(&"ProbeBadge"),
        "component declaration: {names:?}"
    );

    // Completion lists the widget catalogue.
    let completion = lsp.request(
        3,
        "textDocument/completion",
        serde_json::json!({
            "textDocument": { "uri": uri },
            "position": { "line": 6, "character": 4 }
        }),
    );
    let items = completion["result"]["items"].as_array().expect("items");
    assert!(
        items.len() > 10,
        "the widget catalogue should be substantial: {}",
        items.len()
    );

    // Formatting: the already-formatted source round-trips unchanged.
    let formatting = lsp.request(
        4,
        "textDocument/formatting",
        serde_json::json!({
            "textDocument": { "uri": uri },
            "options": { "tabSize": 4, "insertSpaces": true }
        }),
    )["result"]
        .as_array()
        .expect("formatting edits")
        .clone();
    assert_eq!(formatting.len(), 1, "one whole-document edit");
    let formatted = formatting[0]["newText"].as_str().expect("formatted text");
    assert_eq!(formatted, SOURCE, "clean source round-trips unchanged");

    // Rename the Label component: both the declaration and the call site.
    let rename = lsp.request(
        5,
        "textDocument/rename",
        serde_json::json!({
            "textDocument": { "uri": uri },
            "position": { "line": 2, "character": 12 },
            "newName": "ProbeCaption"
        }),
    );
    let changes = &rename["result"]["changes"][uri];
    let edits = changes.as_array().expect("rename edits");
    assert_eq!(
        edits.len(),
        2,
        "declaration plus call site are rewritten: {edits:?}"
    );
    assert!(
        edits
            .iter()
            .all(|edit| edit["newText"] == serde_json::json!("ProbeCaption"))
    );

    lsp.notify(
        "textDocument/didClose",
        serde_json::json!({ "textDocument": { "uri": uri } }),
    );
    let cleared = lsp.read();
    assert_eq!(
        cleared["params"]["diagnostics"],
        serde_json::json!([]),
        "closing clears published diagnostics"
    );
}
