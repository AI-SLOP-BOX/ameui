//! REQ-502: one asynchronous handshake API for file pickers and clipboard on
//! both desktop and wasm32 hosts.
//!
//! The abstraction deliberately contains no OS or DOM calls. A host supplies
//! a backend that maps [`IoRequest`] to `rfd`/`arboard` on desktop or to
//! `<input type="file">` / Async Clipboard on wasm; the same host code drives
//! `begin` -> `poll` -> outcome on every target. A scripted mock backend makes
//! the contract testable offscreen.

use std::collections::HashMap;

/// Logical request issued by application code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IoRequest {
    OpenFile {
        title: String,
        extensions: Vec<String>,
    },
    SaveFile {
        suggested_name: String,
        bytes: Vec<u8>,
    },
    CopyText(String),
    PasteText,
}

/// Backend result for a completed request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IoOutcome {
    FileOpened { path: String, bytes: Vec<u8> },
    FileSaved { path: String },
    TextCopied,
    TextPasted(String),
}

/// Opaque handle for one in-flight request.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct IoToken(pub u64);

/// Status of an in-flight request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum IoStatus {
    Pending,
    Done(IoOutcome),
    Failed(String),
}

/// Host-supplied backend: desktop and wasm hosts each implement this once.
pub trait PlatformIo {
    fn begin(&mut self, request: IoRequest) -> IoToken;
    fn poll(&mut self, token: IoToken) -> IoStatus;
    fn cancel(&mut self, token: IoToken) -> bool;
}

/// Scripted backend for deterministic host-code tests.
#[derive(Debug, Default)]
pub struct MockPlatformIo {
    script: Vec<(IoRequest, IoOutcome)>,
    next: u64,
    state: HashMap<IoToken, IoStatus>,
}

impl MockPlatformIo {
    pub fn new(script: Vec<(IoRequest, IoOutcome)>) -> Self {
        Self {
            script,
            ..Self::default()
        }
    }
}

impl PlatformIo for MockPlatformIo {
    fn begin(&mut self, request: IoRequest) -> IoToken {
        let token = IoToken(self.next);
        self.next += 1;
        let status = match self
            .script
            .iter()
            .find(|(candidate, _)| *candidate == request)
            .map(|(_, outcome)| outcome.clone())
        {
            Some(outcome) => IoStatus::Done(outcome),
            None => IoStatus::Failed(format!("unscripted platform I/O request: {request:?}")),
        };
        self.state.insert(token, status);
        token
    }

    fn poll(&mut self, token: IoToken) -> IoStatus {
        self.state
            .get(&token)
            .cloned()
            .unwrap_or(IoStatus::Failed("unknown I/O token".to_owned()))
    }

    fn cancel(&mut self, token: IoToken) -> bool {
        self.state.remove(&token).is_some()
    }
}

/// Drive a request to completion using the supplied backend. Host code that
/// runs on desktop and wasm calls this identically; on native backends the
/// first poll may be `Pending`, and callers keep polling on their event loop.
pub fn drive<B: PlatformIo>(backend: &mut B, request: IoRequest) -> Result<IoOutcome, String> {
    let token = backend.begin(request);
    match backend.poll(token) {
        IoStatus::Done(outcome) => Ok(outcome),
        IoStatus::Failed(message) => Err(message),
        IoStatus::Pending => Err("request still pending".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_host_code_handles_open_save_copy_and_paste() {
        let script = vec![
            (
                IoRequest::OpenFile {
                    title: "Open".to_owned(),
                    extensions: vec!["ame".to_owned()],
                },
                IoOutcome::FileOpened {
                    path: "doc.ame".to_owned(),
                    bytes: b"app X {}".to_vec(),
                },
            ),
            (
                IoRequest::SaveFile {
                    suggested_name: "out.ame".to_owned(),
                    bytes: vec![1, 2, 3],
                },
                IoOutcome::FileSaved {
                    path: "out.ame".to_owned(),
                },
            ),
            (IoRequest::CopyText("hi".to_owned()), IoOutcome::TextCopied),
            (
                IoRequest::PasteText,
                IoOutcome::TextPasted("pasted".to_owned()),
            ),
        ];
        let mut backend = MockPlatformIo::new(script);
        let open = drive(
            &mut backend,
            IoRequest::OpenFile {
                title: "Open".to_owned(),
                extensions: vec!["ame".to_owned()],
            },
        )
        .expect("open");
        assert_eq!(
            open,
            IoOutcome::FileOpened {
                path: "doc.ame".to_owned(),
                bytes: b"app X {}".to_vec()
            }
        );
        let save = drive(
            &mut backend,
            IoRequest::SaveFile {
                suggested_name: "out.ame".to_owned(),
                bytes: vec![1, 2, 3],
            },
        )
        .expect("save");
        assert_eq!(
            save,
            IoOutcome::FileSaved {
                path: "out.ame".to_owned()
            }
        );
        assert_eq!(
            drive(&mut backend, IoRequest::CopyText("hi".to_owned())).expect("copy"),
            IoOutcome::TextCopied
        );
        assert_eq!(
            drive(&mut backend, IoRequest::PasteText).expect("paste"),
            IoOutcome::TextPasted("pasted".to_owned())
        );
    }

    #[test]
    fn cancel_drops_pending_request() {
        let mut backend = MockPlatformIo::default();
        let token = backend.begin(IoRequest::PasteText);
        assert!(backend.cancel(token));
        assert_eq!(
            backend.poll(token),
            IoStatus::Failed("unknown I/O token".to_owned())
        );
    }
}
