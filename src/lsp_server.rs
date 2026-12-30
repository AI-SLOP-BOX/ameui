//! Editor-agnostic Language Server Protocol (LSP) server for `.ame` files.
//!
//! Speaks JSON-RPC 2.0 with `Content-Length` framing over stdio (`amec lsp` /
//! `amec lsp --stdio`) so any LSP-capable editor (Zed, VS Code, Neovim, Helix,
//! Emacs, etc.) can get diagnostics, completion, hover, go-to-definition,
//! document symbols, rename, and semantic tokens.

use std::collections::HashMap;
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::path::PathBuf;

use serde_json::{Value, json};

use crate::lang::{Diagnostic, SymbolOccurrence, compile};
use crate::lsp_features::IncrementalDocument;
use crate::lsp_features::{Position, Range, TextChange};

#[path = "lsp_server/handlers.rs"]
mod handlers;
#[path = "lsp_server/semantic_tokens.rs"]
mod semantic_tokens;

#[cfg(test)]
#[path = "lsp_server/tests.rs"]
mod tests;

/// Tracks one open `.ame` document and its last successful symbol table.
#[derive(Debug, Clone)]
pub(crate) struct DocumentState {
    pub(crate) doc: IncrementalDocument,
    pub(crate) file_path: Option<PathBuf>,
    pub(crate) last_symbols: Vec<SymbolOccurrence>,
}

impl DocumentState {
    fn new(text: String, version: i64, file_path: Option<PathBuf>) -> Self {
        Self {
            doc: IncrementalDocument::new(text, version),
            file_path,
            last_symbols: Vec::new(),
        }
    }

    pub(crate) fn text(&self) -> &str {
        self.doc.text()
    }
}

/// Runs the LSP server on standard input and standard output.
pub fn run_stdio() -> io::Result<()> {
    let stdin = io::stdin();
    let stdout = io::stdout();
    let reader = BufReader::new(stdin.lock());
    let writer = BufWriter::new(stdout.lock());
    serve(reader, writer)
}

/// Runs the LSP message loop over arbitrary buffered streams.
pub fn serve<R: BufRead, W: Write>(mut reader: R, mut writer: W) -> io::Result<()> {
    let mut server = LspServer::new();
    while let Some(msg) = read_message(&mut reader)? {
        let should_exit = server.handle_message(&msg, &mut writer)?;
        writer.flush()?;
        if should_exit {
            break;
        }
    }
    Ok(())
}

/// Stateful JSON-RPC 2.0 LSP server for `.ame`.
pub struct LspServer {
    documents: HashMap<String, DocumentState>,
    shutdown_requested: bool,
}

impl Default for LspServer {
    fn default() -> Self {
        Self::new()
    }
}

impl LspServer {
    pub fn new() -> Self {
        Self {
            documents: HashMap::new(),
            shutdown_requested: false,
        }
    }

    /// Processes one parsed JSON-RPC message; returns `true` on `exit`.
    pub(crate) fn handle_message<W: Write>(
        &mut self,
        msg: &Value,
        writer: &mut W,
    ) -> io::Result<bool> {
        let method = msg.get("method").and_then(Value::as_str);
        let id = msg.get("id").cloned();
        let params = msg.get("params").cloned().unwrap_or(Value::Null);

        let Some(method) = method else {
            return Ok(false);
        };

        // Notifications (no `id`)
        if id.is_none() {
            match method {
                "exit" => return Ok(true),
                "initialized" | "$/cancelRequest" | "$/setTrace" => {}
                "textDocument/didOpen" => {
                    self.on_did_open(&params, writer)?;
                }
                "textDocument/didChange" => {
                    self.on_did_change(&params, writer)?;
                }
                "textDocument/didSave" => {
                    self.on_did_save(&params, writer)?;
                }
                "textDocument/didClose" => {
                    self.on_did_close(&params, writer)?;
                }
                _ => {}
            }
            return Ok(false);
        }

        let Some(id) = id else {
            return Ok(false);
        };
        if self.shutdown_requested && method != "exit" {
            write_error(writer, id, -32600, "server is shutting down")?;
            return Ok(false);
        }

        match method {
            "initialize" => {
                let result = server_capabilities();
                write_response(writer, id, result)?;
            }
            "shutdown" => {
                self.shutdown_requested = true;
                write_response(writer, id, Value::Null)?;
            }
            "textDocument/completion" => {
                let result = self.on_completion(&params);
                write_response(writer, id, result)?;
            }
            "textDocument/hover" => {
                let result = self.on_hover(&params);
                write_response(writer, id, result)?;
            }
            "textDocument/definition" => {
                let result = self.on_definition(&params);
                write_response(writer, id, result)?;
            }
            "textDocument/references" => {
                let result = self.on_references(&params);
                write_response(writer, id, result)?;
            }
            "textDocument/formatting" => {
                let result = self.on_formatting(&params);
                write_response(writer, id, result)?;
            }
            "textDocument/documentSymbol" => {
                let result = self.on_document_symbol(&params);
                write_response(writer, id, result)?;
            }
            "textDocument/prepareRename" => {
                let result = self.on_prepare_rename(&params);
                write_response(writer, id, result)?;
            }
            "textDocument/rename" => match self.on_rename(&params) {
                Ok(edit) => write_response(writer, id, edit)?,
                Err((code, message)) => write_error(writer, id, code, &message)?,
            },
            "textDocument/semanticTokens/full" => {
                let result = self.on_semantic_tokens_full(&params);
                write_response(writer, id, result)?;
            }
            _ => {
                write_error(writer, id, -32601, &format!("method not found: {method}"))?;
            }
        }

        Ok(false)
    }

    fn on_did_open<W: Write>(&mut self, params: &Value, writer: &mut W) -> io::Result<()> {
        let Some(td) = params.get("textDocument") else {
            return Ok(());
        };
        let Some(uri) = td.get("uri").and_then(Value::as_str) else {
            return Ok(());
        };
        let text = td
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_owned();
        let version = td.get("version").and_then(Value::as_i64).unwrap_or(0);
        let file_path = handlers::uri_to_path(uri);
        self.documents
            .insert(uri.to_owned(), DocumentState::new(text, version, file_path));
        self.validate_and_publish(uri, writer)
    }

    fn on_did_change<W: Write>(&mut self, params: &Value, writer: &mut W) -> io::Result<()> {
        let Some(td) = params.get("textDocument") else {
            return Ok(());
        };
        let Some(uri) = td.get("uri").and_then(Value::as_str) else {
            return Ok(());
        };
        let Some(state) = self.documents.get_mut(uri) else {
            return Ok(());
        };
        let version = td
            .get("version")
            .and_then(Value::as_i64)
            .unwrap_or_else(|| state.doc.version() + 1);
        let Some(changes_json) = params.get("contentChanges").and_then(Value::as_array) else {
            return Ok(());
        };
        let mut changes = Vec::with_capacity(changes_json.len());
        for item in changes_json {
            let text = item.get("text").and_then(Value::as_str).unwrap_or("");
            if let Some(range_json) = item.get("range") {
                if let Some(range) = parse_range(range_json) {
                    changes.push(TextChange::range(range, text));
                }
            } else {
                changes.push(TextChange::full(text));
            }
        }
        if !changes.is_empty()
            && let Err(_err) = state.doc.apply_changes(version, changes.clone())
        {
            // Fall back to full text if the last change carries full text.
            if let Some(TextChange::Full(full)) = changes.last() {
                let _ = state.doc.replace_full(version, full.clone());
            }
        }
        self.validate_and_publish(uri, writer)
    }

    fn on_did_save<W: Write>(&mut self, params: &Value, writer: &mut W) -> io::Result<()> {
        let Some(uri) = params
            .get("textDocument")
            .and_then(|td| td.get("uri"))
            .and_then(Value::as_str)
        else {
            return Ok(());
        };
        if let Some(text) = params.get("text").and_then(Value::as_str)
            && let Some(state) = self.documents.get_mut(uri)
        {
            let next_ver = state.doc.version() + 1;
            let _ = state.doc.replace_full(next_ver, text.to_owned());
        }
        self.validate_and_publish(uri, writer)
    }

    fn on_did_close<W: Write>(&mut self, params: &Value, writer: &mut W) -> io::Result<()> {
        let Some(uri) = params
            .get("textDocument")
            .and_then(|td| td.get("uri"))
            .and_then(Value::as_str)
        else {
            return Ok(());
        };
        self.documents.remove(uri);
        publish_diagnostics(writer, uri, &[], "", None)
    }

    fn validate_and_publish<W: Write>(&mut self, uri: &str, writer: &mut W) -> io::Result<()> {
        let Some(state) = self.documents.get_mut(uri) else {
            return Ok(());
        };
        let source_name = state
            .file_path
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| uri.to_owned());
        let text = state.doc.text().to_owned();
        let version = Some(state.doc.version());

        match compile(source_name, &text) {
            Ok(runtime) => {
                state.last_symbols = runtime.symbols().to_vec();
                publish_diagnostics(writer, uri, &[], &text, version)
            }
            Err(diag) => publish_diagnostics(writer, uri, &[diag], &text, version),
        }
    }

    fn on_completion(&self, params: &Value) -> Value {
        let Some((uri, pos)) = extract_text_doc_pos(params) else {
            return json!([]);
        };
        let Some(state) = self.documents.get(uri) else {
            return json!([]);
        };
        handlers::completion(state, pos)
    }

    fn on_hover(&self, params: &Value) -> Value {
        let Some((uri, pos)) = extract_text_doc_pos(params) else {
            return Value::Null;
        };
        let Some(state) = self.documents.get(uri) else {
            return Value::Null;
        };
        handlers::hover(state, pos)
    }

    fn on_definition(&self, params: &Value) -> Value {
        let Some((uri, pos)) = extract_text_doc_pos(params) else {
            return Value::Null;
        };
        let Some(state) = self.documents.get(uri) else {
            return Value::Null;
        };
        handlers::definition(state, uri, pos)
    }

    fn on_document_symbol(&self, params: &Value) -> Value {
        let Some(uri) = params
            .get("textDocument")
            .and_then(|td| td.get("uri"))
            .and_then(Value::as_str)
        else {
            return json!([]);
        };
        let Some(state) = self.documents.get(uri) else {
            return json!([]);
        };
        handlers::document_symbols(state)
    }

    fn on_prepare_rename(&self, params: &Value) -> Value {
        let Some((uri, pos)) = extract_text_doc_pos(params) else {
            return Value::Null;
        };
        let Some(state) = self.documents.get(uri) else {
            return Value::Null;
        };
        handlers::prepare_rename(state, pos)
    }

    fn on_rename(&self, params: &Value) -> Result<Value, (i64, String)> {
        let Some((uri, pos)) = extract_text_doc_pos(params) else {
            return Err((-32602, "missing textDocument/position".to_owned()));
        };
        let new_name = params
            .get("newName")
            .and_then(Value::as_str)
            .ok_or_else(|| (-32602, "missing newName".to_owned()))?;
        let Some(state) = self.documents.get(uri) else {
            return Err((-32602, format!("document not open: {uri}")));
        };
        handlers::rename(state, uri, pos, new_name)
    }

    fn on_references(&self, params: &Value) -> Value {
        let Some((uri, pos)) = extract_text_doc_pos(params) else {
            return json!([]);
        };
        let include_declaration = params
            .get("context")
            .and_then(|c| c.get("includeDeclaration"))
            .and_then(Value::as_bool)
            .unwrap_or(true);
        let Some(state) = self.documents.get(uri) else {
            return json!([]);
        };
        handlers::references(state, uri, pos, include_declaration)
    }

    fn on_formatting(&self, params: &Value) -> Value {
        let Some(uri) = params
            .get("textDocument")
            .and_then(|td| td.get("uri"))
            .and_then(Value::as_str)
        else {
            return json!([]);
        };
        let Some(state) = self.documents.get(uri) else {
            return json!([]);
        };
        handlers::formatting(state)
    }

    fn on_semantic_tokens_full(&self, params: &Value) -> Value {
        let Some(uri) = params
            .get("textDocument")
            .and_then(|td| td.get("uri"))
            .and_then(Value::as_str)
        else {
            return json!({ "data": [] });
        };
        let Some(state) = self.documents.get(uri) else {
            return json!({ "data": [] });
        };
        let data = semantic_tokens::encode_semantic_tokens(state.text(), &state.last_symbols);
        json!({ "data": data })
    }
}

fn server_capabilities() -> Value {
    json!({
        "capabilities": {
            "textDocumentSync": {
                "openClose": true,
                "change": 2,
                "save": { "includeText": true }
            },
            "completionProvider": {
                "resolveProvider": false,
                "triggerCharacters": [".", ":", "\"", "("]
            },
            "hoverProvider": true,
            "definitionProvider": true,
            "referencesProvider": true,
            "documentFormattingProvider": true,
            "documentSymbolProvider": true,
            "renameProvider": {
                "prepareProvider": true
            },
            "semanticTokensProvider": {
                "legend": {
                    "tokenTypes": semantic_tokens::TOKEN_TYPES,
                    "tokenModifiers": semantic_tokens::TOKEN_MODIFIERS
                },
                "full": true
            }
        },
        "serverInfo": {
            "name": "amec-lsp",
            "version": env!("CARGO_PKG_VERSION")
        }
    })
}

fn extract_text_doc_pos(params: &Value) -> Option<(&str, Position)> {
    let uri = params
        .get("textDocument")
        .and_then(|td| td.get("uri"))
        .and_then(Value::as_str)?;
    let pos_json = params.get("position")?;
    let line = pos_json.get("line").and_then(Value::as_u64)? as usize;
    let character = pos_json.get("character").and_then(Value::as_u64)? as usize;
    Some((uri, Position::new(line, character)))
}

fn parse_range(range: &Value) -> Option<Range> {
    let start = range.get("start")?;
    let end = range.get("end")?;
    Some(Range::new(
        Position::new(
            start.get("line")?.as_u64()? as usize,
            start.get("character")?.as_u64()? as usize,
        ),
        Position::new(
            end.get("line")?.as_u64()? as usize,
            end.get("character")?.as_u64()? as usize,
        ),
    ))
}

fn publish_diagnostics<W: Write>(
    writer: &mut W,
    uri: &str,
    diagnostics: &[Diagnostic],
    source_text: &str,
    version: Option<i64>,
) -> io::Result<()> {
    let items: Vec<Value> = diagnostics
        .iter()
        .map(|diag| handlers::diagnostic_to_lsp(diag, source_text, uri))
        .collect();
    let mut params = json!({
        "uri": uri,
        "diagnostics": items,
    });
    if let Some(ver) = version {
        params["version"] = json!(ver);
    }
    write_notification(writer, "textDocument/publishDiagnostics", params)
}

const MAX_LSP_MESSAGE_BYTES: usize = 16 * 1024 * 1024;
const MAX_LSP_HEADER_LINE_BYTES: usize = 8 * 1024;
const MAX_LSP_HEADERS: usize = 64;

fn invalid_framing(message: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn read_header_line<R: BufRead>(reader: &mut R) -> io::Result<Option<Vec<u8>>> {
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

/// Reads one `Content-Length` framed JSON-RPC message; `Ok(None)` on EOF.
pub(crate) fn read_message<R: BufRead>(reader: &mut R) -> io::Result<Option<Value>> {
    let mut content_length: Option<usize> = None;
    let mut header_count = 0usize;
    loop {
        let Some(line) = read_header_line(reader)? else {
            if header_count == 0 {
                return Ok(None);
            }
            return Err(invalid_framing("unexpected EOF while reading LSP headers"));
        };
        let line = std::str::from_utf8(&line)
            .map_err(|_| invalid_framing("LSP header line is not valid UTF-8"))?;
        let trimmed = line.trim_end_matches(['\r', '\n']);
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
        if name.trim().eq_ignore_ascii_case("Content-Length") {
            let len = value
                .trim()
                .parse::<usize>()
                .map_err(|_| invalid_framing("invalid Content-Length header"))?;
            if let Some(existing) = content_length
                && existing != len
            {
                return Err(invalid_framing("conflicting Content-Length headers"));
            }
            content_length = Some(len);
        }
    }
    let Some(len) = content_length else {
        return Err(invalid_framing("missing Content-Length header"));
    };
    if len > MAX_LSP_MESSAGE_BYTES {
        return Err(invalid_framing("LSP message exceeds maximum size"));
    }
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body)?;
    let parsed: Value = serde_json::from_slice(&body)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    Ok(Some(parsed))
}

/// Writes one `Content-Length` framed JSON-RPC message.
pub(crate) fn write_message<W: Write>(writer: &mut W, payload: &Value) -> io::Result<()> {
    let bytes = serde_json::to_vec(payload)
        .map_err(|err| io::Error::new(io::ErrorKind::InvalidData, err))?;
    write!(writer, "Content-Length: {}\r\n\r\n", bytes.len())?;
    writer.write_all(&bytes)
}

fn write_response<W: Write>(writer: &mut W, id: Value, result: Value) -> io::Result<()> {
    write_message(
        writer,
        &json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": result,
        }),
    )
}

fn write_error<W: Write>(writer: &mut W, id: Value, code: i64, message: &str) -> io::Result<()> {
    write_message(
        writer,
        &json!({
            "jsonrpc": "2.0",
            "id": id,
            "error": {
                "code": code,
                "message": message,
            },
        }),
    )
}

fn write_notification<W: Write>(writer: &mut W, method: &str, params: Value) -> io::Result<()> {
    write_message(
        writer,
        &json!({
            "jsonrpc": "2.0",
            "method": method,
            "params": params,
        }),
    )
}
