use std::{
    collections::HashMap,
    io::{self, BufRead, BufReader, BufWriter, Read, Write},
};

#[path = "amec-lsp/refactor.rs"]
mod refactor;

use ame_ui::lang::{Diagnostic, SymbolKind, compile};
use serde_json::{Value, json};

struct Document {
    text: String,
}

fn main() {
    if let Err(error) = serve() {
        eprintln!("amec-lsp: {error}");
    }
}

fn serve() -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let mut input = BufReader::new(stdin.lock());
    let mut output = BufWriter::new(stdout.lock());
    let mut documents = HashMap::<String, Document>::new();

    while let Some(message) = read_message(&mut input)? {
        let method = message.get("method").and_then(Value::as_str).unwrap_or("");
        let id = message.get("id").cloned();
        let params = message.get("params").cloned().unwrap_or(Value::Null);
        match method {
            "initialize" => {
                if let Some(id) = id {
                    write_message(
                        &mut output,
                        json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": {
                                "capabilities": {
                                    "textDocumentSync": 1,
                                    "completionProvider": { "triggerCharacters": ["."] },
                                    "hoverProvider": true,
                                    "definitionProvider": true,
                                    "documentSymbolProvider": true,
                                    "renameProvider": { "prepareProvider": true },
                                    "documentFormattingProvider": true
                                },
                                "serverInfo": { "name": "amec-lsp", "version": env!("CARGO_PKG_VERSION") }
                            }
                        }),
                    )?;
                }
            }
            "initialized" => {}
            "shutdown" => {
                if let Some(id) = id {
                    write_message(
                        &mut output,
                        json!({ "jsonrpc": "2.0", "id": id, "result": null }),
                    )?;
                }
            }
            "exit" => break,
            "textDocument/didOpen" => {
                if let Some(document) = params.get("textDocument") {
                    let uri = string_field(document, "uri");
                    let text = string_field(document, "text");
                    documents.insert(uri.clone(), Document { text: text.clone() });
                    publish_diagnostics(&mut output, &uri, &text)?;
                }
            }
            "textDocument/didChange" => {
                if let Some(document) = params.get("textDocument") {
                    let uri = string_field(document, "uri");
                    if let Some(text) = params
                        .get("contentChanges")
                        .and_then(Value::as_array)
                        .and_then(|changes| changes.last())
                        .and_then(|change| change.get("text"))
                        .and_then(Value::as_str)
                    {
                        let text = text.to_owned();
                        documents.insert(uri.clone(), Document { text: text.clone() });
                        publish_diagnostics(&mut output, &uri, &text)?;
                    }
                }
            }
            "textDocument/didClose" => {
                if let Some(document) = params.get("textDocument") {
                    let uri = string_field(document, "uri");
                    documents.remove(&uri);
                    write_message(
                        &mut output,
                        json!({
                            "jsonrpc": "2.0",
                            "method": "textDocument/publishDiagnostics",
                            "params": { "uri": uri, "diagnostics": [] }
                        }),
                    )?;
                }
            }
            "textDocument/completion" => {
                if let Some(id) = id {
                    write_message(
                        &mut output,
                        json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": { "isIncomplete": false, "items": completion_items() }
                        }),
                    )?;
                }
            }
            "textDocument/hover" => {
                if let Some(id) = id {
                    let result = document_position(&params, &documents)
                        .and_then(|(text, line, character)| word_at(text, line, character))
                        .and_then(hover_text)
                        .map(|contents| json!({ "contents": { "kind": "markdown", "value": contents } }));
                    write_message(
                        &mut output,
                        json!({ "jsonrpc": "2.0", "id": id, "result": result }),
                    )?;
                }
            }
            "textDocument/definition" => {
                if let Some(id) = id {
                    let result = document_position(&params, &documents).and_then(
                        |(text, _line, _character)| {
                            let position = params.get("position")?;
                            let line = position.get("line")?.as_u64()? as usize;
                            let character = position.get("character")?.as_u64()? as usize;
                            let name = word_at(text, line, character)?;
                            let uri = params.get("textDocument")?.get("uri")?.as_str()?;
                            find_definition(text, &name)
                                .map(|range| json!({ "uri": uri, "range": range }))
                        },
                    );
                    write_message(
                        &mut output,
                        json!({ "jsonrpc": "2.0", "id": id, "result": result }),
                    )?;
                }
            }
            "textDocument/documentSymbol" => {
                if let Some(id) = id {
                    let symbols = params
                        .get("textDocument")
                        .and_then(|document| document.get("uri"))
                        .and_then(Value::as_str)
                        .and_then(|uri| {
                            documents
                                .get(uri)
                                .and_then(|document| compile(uri.to_owned(), &document.text).ok())
                        })
                        .map(|runtime| {
                            let items: Vec<Value> = runtime
                                .symbols()
                                .iter()
                                .filter(|symbol| symbol.declaration)
                                .map(|symbol| {
                                    json!({
                                        "name": symbol.name,
                                        "kind": match symbol.kind {
                                            SymbolKind::App => 19,        // Namespace-ish root
                                            SymbolKind::Component => 2,   // Class-like module item
                                            SymbolKind::State => 13,      // Variable
                                            SymbolKind::Binding => 13,
                                            SymbolKind::Constant => 14,
                                            SymbolKind::Action => 12,     // Function-ish
                                            SymbolKind::Function => 12,
                                            SymbolKind::Record => 23,     // Struct
                                            SymbolKind::Enum => 10,
                                        },
                                        "range": refactor::lsp_range(symbol.range),
                                        "selectionRange": refactor::lsp_range(symbol.range),
                                    })
                                })
                                .collect();
                            json!({ "jsonrpc": "2.0", "id": id, "result": items })
                        })
                        .unwrap_or_else(|| json!({ "jsonrpc": "2.0", "id": id, "result": [] }));
                    write_message(&mut output, symbols)?;
                }
            }
            "textDocument/prepareRename" => {
                if let Some(id) = id {
                    let result = refactor::refactor_target(&params, &documents)
                        .map(|(_uri, symbol, _)| {
                            json!({ "range": refactor::lsp_range(symbol.range), "placeholder": symbol.name })
                        });
                    write_message(
                        &mut output,
                        json!({ "jsonrpc": "2.0", "id": id, "result": result }),
                    )?;
                }
            }
            "textDocument/rename" => {
                if let Some(id) = id {
                    let new_name = params.get("newName").and_then(Value::as_str).unwrap_or("");
                    let result = if refactor::valid_identifier(new_name) {
                        refactor::refactor_target(&params, &documents).map(
                            |(uri, _symbol, occurrences)| {
                                let edits: Vec<Value> = occurrences
                                    .iter()
                                    .map(|occurrence| {
                                        json!({
                                            "range": refactor::lsp_range(occurrence.range),
                                            "newText": new_name,
                                        })
                                    })
                                    .collect();
                                json!({ uri: edits })
                            },
                        )
                    } else {
                        None
                    };
                    write_message(
                        &mut output,
                        json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "result": result.map(|changes| json!({ "changes": changes })),
                        }),
                    )?;
                }
            }
            "textDocument/formatting" => {
                if let Some(id) = id {
                    let edits = params
                        .get("textDocument")
                        .and_then(|document| document.get("uri"))
                        .and_then(Value::as_str)
                        .and_then(|uri| documents.get(uri))
                        .map(|document| {
                            let formatted = ame_ui::lang::format_source(&document.text);
                            let (end_line, end_character) = document_end_position(&document.text);
                            json!([{
                                "range": {
                                    "start": { "line": 0, "character": 0 },
                                    "end": { "line": end_line, "character": end_character },
                                },
                                "newText": formatted,
                            }])
                        });
                    write_message(
                        &mut output,
                        json!({ "jsonrpc": "2.0", "id": id, "result": edits }),
                    )?;
                }
            }
            _ => {
                if let Some(id) = id {
                    write_message(
                        &mut output,
                        json!({
                            "jsonrpc": "2.0",
                            "id": id,
                            "error": { "code": -32601, "message": format!("method not found: {method}") }
                        }),
                    )?;
                }
            }
        }
    }
    Ok(())
}

const MAX_LSP_MESSAGE_BYTES: usize = 16 * 1024 * 1024;
const MAX_LSP_HEADER_LINE_BYTES: usize = 8 * 1024;
const MAX_LSP_HEADERS: usize = 64;

fn invalid_framing(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn read_header_line(reader: &mut impl BufRead) -> io::Result<Option<Vec<u8>>> {
    let mut line = Vec::new();
    let mut limited = reader.by_ref().take((MAX_LSP_HEADER_LINE_BYTES + 1) as u64);
    if limited.read_until(b'\n', &mut line)? == 0 {
        return Ok(None);
    }
    if line.len() > MAX_LSP_HEADER_LINE_BYTES {
        return Err(invalid_framing("LSP header line exceeds limit"));
    }
    Ok(Some(line))
}

fn read_message(reader: &mut impl BufRead) -> io::Result<Option<Value>> {
    let mut content_length: Option<usize> = None;
    let mut header_count = 0usize;
    loop {
        let Some(header) = read_header_line(reader)? else {
            if header_count == 0 {
                return Ok(None);
            }
            return Err(invalid_framing("unexpected EOF while reading LSP headers"));
        };
        let header = std::str::from_utf8(&header)
            .map_err(|_| invalid_framing("LSP header line is not valid UTF-8"))?;
        let trimmed = header.trim_end_matches(['\r', '\n']);
        if trimmed.is_empty() {
            break;
        }
        header_count += 1;
        if header_count > MAX_LSP_HEADERS {
            return Err(invalid_framing("too many LSP headers"));
        }
        let Some((name, value)) = trimmed.split_once(':') else {
            return Err(invalid_framing("malformed LSP header"));
        };
        if name.trim().eq_ignore_ascii_case("content-length") {
            let length = value
                .trim()
                .parse::<usize>()
                .map_err(|_| invalid_framing("invalid Content-Length header"))?;
            if let Some(existing) = content_length
                && existing != length
            {
                return Err(invalid_framing("conflicting Content-Length headers"));
            }
            content_length = Some(length);
        }
    }
    let Some(length) = content_length else {
        return Err(invalid_framing("missing Content-Length"));
    };
    if length > MAX_LSP_MESSAGE_BYTES {
        return Err(invalid_framing("LSP message exceeds 16 MiB"));
    }
    let mut payload = vec![0; length];
    reader.read_exact(&mut payload)?;
    serde_json::from_slice(&payload)
        .map(Some)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

fn write_message(writer: &mut impl Write, message: Value) -> io::Result<()> {
    let payload = serde_json::to_vec(&message)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    write!(writer, "Content-Length: {}\r\n\r\n", payload.len())?;
    writer.write_all(&payload)?;
    writer.flush()
}

fn publish_diagnostics(writer: &mut impl Write, uri: &str, text: &str) -> io::Result<()> {
    let diagnostics = match compile(uri, text) {
        Ok(_) => Vec::new(),
        Err(primary) => flatten_diagnostics(&primary, text),
    };
    write_message(
        writer,
        json!({
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": { "uri": uri, "diagnostics": diagnostics }
        }),
    )
}

fn flatten_diagnostics(diagnostic: &Diagnostic, source: &str) -> Vec<Value> {
    let line = diagnostic.line.saturating_sub(1);
    let character = lsp_character(source, line, diagnostic.column.saturating_sub(1));
    let mut output = vec![json!({
        "range": {
            "start": { "line": line, "character": character },
            "end": { "line": line, "character": character + 1 }
        },
        "severity": 1,
        "source": "ame",
        "message": diagnostic.message
    })];
    for related in &diagnostic.related {
        output.extend(flatten_diagnostics(related, source));
    }
    output
}

fn lsp_character(source: &str, line_index: usize, scalar_column: usize) -> usize {
    source
        .lines()
        .nth(line_index)
        .map(|line| line.chars().take(scalar_column).map(char::len_utf16).sum())
        .unwrap_or(scalar_column)
}

fn document_end_position(text: &str) -> (usize, usize) {
    let mut line = 0usize;
    let mut last_line_start = 0usize;
    for (idx, byte) in text.bytes().enumerate() {
        if byte == b'\n' {
            line += 1;
            last_line_start = idx + 1;
        }
    }
    let last_line_utf16 = text[last_line_start..].encode_utf16().count();
    (line, last_line_utf16)
}

fn string_field(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(Value::as_str)
        .unwrap_or_default()
        .to_owned()
}

fn document_position<'a>(
    params: &Value,
    documents: &'a HashMap<String, Document>,
) -> Option<(&'a str, usize, usize)> {
    let uri = params.get("textDocument")?.get("uri")?.as_str()?;
    let position = params.get("position")?;
    Some((
        &documents.get(uri)?.text,
        position.get("line")?.as_u64()? as usize,
        position.get("character")?.as_u64()? as usize,
    ))
}

fn word_at(text: &str, line_index: usize, utf16_column: usize) -> Option<String> {
    let line = text.lines().nth(line_index)?;
    let mut byte_column = 0;
    let mut units = 0;
    for character in line.chars() {
        if units >= utf16_column {
            break;
        }
        units += character.len_utf16();
        byte_column += character.len_utf8();
    }
    let bytes = line.as_bytes();
    let mut start = byte_column.min(bytes.len());
    while start > 0 && is_identifier_byte(bytes[start - 1]) {
        start -= 1;
    }
    let mut end = byte_column.min(bytes.len());
    while end < bytes.len() && is_identifier_byte(bytes[end]) {
        end += 1;
    }
    (start < end).then(|| line[start..end].to_owned())
}

fn is_identifier_byte(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || byte == b'_'
}

fn find_definition(text: &str, name: &str) -> Option<Value> {
    for (line_index, line) in text.lines().enumerate() {
        let trimmed = line.trim_start();
        for keyword in ["state", "bind", "action", "component", "record"] {
            if let Some(rest) = trimmed.strip_prefix(keyword)
                && rest.starts_with(char::is_whitespace)
            {
                let leading = line.len() - trimmed.len();
                let name_start =
                    leading + keyword.len() + rest.len().saturating_sub(rest.trim_start().len());
                if text_token_at(line, name_start, name) {
                    let character = line[..name_start].encode_utf16().count();
                    return Some(json!({
                        "start": { "line": line_index, "character": character },
                        "end": { "line": line_index, "character": character + name.encode_utf16().count() }
                    }));
                }
            }
        }
    }
    None
}

fn text_token_at(line: &str, start: usize, name: &str) -> bool {
    line.get(start..).is_some_and(|tail| {
        tail.starts_with(name)
            && !tail[name.len()..]
                .bytes()
                .next()
                .is_some_and(|byte| byte.is_ascii_alphanumeric() || byte == b'_')
    })
}

fn hover_text(name: String) -> Option<String> {
    let description = match name.as_str() {
        "VStack" => "Places children vertically. Syntax: `VStack(spacing: 8) { ... }`.",
        "HStack" => "Places children horizontally. Syntax: `HStack(spacing: 8) { ... }`.",
        "Grid" => {
            "Places children in equal-width columns. Syntax: `Grid(columns: 3, spacing: 8) { ... }`."
        }
        "GridSpan" => {
            "Makes a grid item span tracks and optionally places it at 1-based grid lines. Example: `GridSpan(column: 2, row: 1, columns: 2, rows: 1) { ... }`."
        }
        "Text" => "Displays text or a scalar expression. Example: `Text(Count(items))`.",
        "Button" => {
            "Runs a declared action when activated. Example: `Button(\"Save\", action: save)`."
        }
        "TextField" => "Edits a String binding and emits a typed host action.",
        "If" => "Conditionally displays one branch. The condition must be Bool.",
        "ForEach" => "Builds keyed repeated UI from a `List<Record>` binding.",
        "Tree" => {
            "Renders a flat preorder row binding with host-controlled expansion and selection. Tree actions return the stable row key."
        }
        "Table" => {
            "Displays scalar record fields in equal-width columns with a virtualized row window. Optional sort_action emits the clicked field name to the host."
        }
        "Column" => "Declares a Table column as `Column(field, \"Heading\")`.",
        "DragSource" => {
            "Starts a same-window drag after the pointer crosses its threshold and sends a String or Int payload to the declared action."
        }
        "DropTarget" => {
            "Accepts a same-window drag and sends the source payload to its declared action."
        }
        "Indent" => "Adds 16 logical pixels per hierarchy level. Syntax: `Indent(depth) { ... }`.",
        "state" => "Declares local mutable state, for example `state count: Int = 0;`.",
        "bind" => "Declares a host-controlled value, for example `bind title: String = \"\";`.",
        "action" => "Declares a local action that updates state.",
        _ => return None,
    };
    Some(format!("**{name}**\n\n{description}"))
}

fn completion_items() -> Vec<Value> {
    [
        "VStack",
        "HStack",
        "Grid",
        "GridSpan",
        "Card",
        "Overlay",
        "Tree",
        "Table",
        "Column",
        "DragSource",
        "DropTarget",
        "Indent",
        "ScrollView",
        "HorizontalScrollView",
        "Spacer",
        "Text",
        "Title",
        "Caption",
        "Button",
        "TextField",
        "TextArea",
        "Checkbox",
        "Slider",
        "Tabs",
        "ProgressBar",
        "Svg",
        "Icon",
        "Image",
        "If",
        "ForEach",
        "VirtualList",
        "state",
        "bind",
        "action",
        "component",
        "record",
        "window",
        "theme",
        "padding",
        "card",
        "max_width",
        "frame",
        "grow",
        "align",
        "font_size",
        "secondary",
        "accent",
        "dialog",
    ]
    .into_iter()
    .map(|label| json!({ "label": label, "kind": 14 }))
    .collect()
}

#[cfg(test)]
mod formatting_range_tests {
    use super::document_end_position;

    #[test]
    fn document_end_position_covers_the_last_line_and_utf16_columns() {
        assert_eq!(document_end_position("abc"), (0, 3));
        assert_eq!(document_end_position("abc\n"), (1, 0));
        assert_eq!(document_end_position("😀x\nY"), (1, 1));
    }
}

#[cfg(test)]
mod framing_tests {
    use super::*;
    use std::io::Cursor;

    fn error_kind(input: &[u8]) -> io::ErrorKind {
        match read_message(&mut Cursor::new(input)) {
            Err(error) => error.kind(),
            Ok(_) => panic!("expected framing error"),
        }
    }

    #[test]
    fn frames_messages_and_rejects_invalid_headers() {
        let payload = json!({ "jsonrpc": "2.0", "method": "shutdown" }).to_string();
        let valid = format!("Content-Length: {}\r\n\r\n{payload}", payload.len());
        let mut cursor = Cursor::new(valid.as_bytes());
        let message = read_message(&mut cursor).expect("parse").expect("message");
        assert_eq!(message["method"], "shutdown");

        assert_eq!(error_kind(b"\r\n"), io::ErrorKind::InvalidData);
        assert_eq!(
            error_kind(b"Content-Length: nope\r\n\r\n"),
            io::ErrorKind::InvalidData
        );
        assert_eq!(
            error_kind(b"Content-Length: 1\r\nContent-Length: 2\r\n\r\n"),
            io::ErrorKind::InvalidData
        );
        let oversized = format!("Content-Length: {}\r\n\r\n", MAX_LSP_MESSAGE_BYTES + 1);
        assert_eq!(error_kind(oversized.as_bytes()), io::ErrorKind::InvalidData);
        let long_header = format!("X-Long: {}\r\n\r\n", "a".repeat(MAX_LSP_HEADER_LINE_BYTES));
        assert_eq!(
            error_kind(long_header.as_bytes()),
            io::ErrorKind::InvalidData
        );
    }
}
