//! Crash telemetry, ring-buffered breadcrumbs, and sanitized diagnostic bundles (`#![forbid(unsafe_code)]`).

#![forbid(unsafe_code)]

use serde::{Deserialize, Serialize};
use std::collections::VecDeque;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum BreadcrumbCategory {
    Input,
    Navigation,
    Reactive,
    Gpu,
    Lifecycle,
    Warning,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BreadcrumbEntry {
    pub timestamp_ms: u64,
    pub category: BreadcrumbCategory,
    pub message: String,
}

/// Fixed-capacity ring buffer of recent runtime breadcrumbs.
#[derive(Debug, Clone)]
pub struct BreadcrumbLog {
    capacity: usize,
    entries: VecDeque<BreadcrumbEntry>,
}

impl Default for BreadcrumbLog {
    fn default() -> Self {
        Self::new(64)
    }
}

impl BreadcrumbLog {
    pub fn new(capacity: usize) -> Self {
        let cap = capacity.max(1);
        Self {
            capacity: cap,
            entries: VecDeque::with_capacity(cap),
        }
    }

    pub fn record(
        &mut self,
        timestamp_ms: u64,
        category: BreadcrumbCategory,
        message: impl Into<String>,
    ) {
        if self.entries.len() == self.capacity {
            self.entries.pop_front();
        }
        self.entries.push_back(BreadcrumbEntry {
            timestamp_ms,
            category,
            message: message.into(),
        });
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn snapshot(&self) -> Vec<BreadcrumbEntry> {
        self.entries.iter().cloned().collect()
    }
}

/// Sanitized panic / fatal error bundle ready for local save or upload.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrashDiagnosticBundle {
    pub app_version: String,
    pub panic_message: String,
    pub location: Option<String>,
    pub gpu_adapter: Option<String>,
    pub breadcrumbs: Vec<BreadcrumbEntry>,
}

impl CrashDiagnosticBundle {
    pub fn capture(
        app_version: impl Into<String>,
        panic_message: impl Into<String>,
        location: Option<String>,
        gpu_adapter: Option<String>,
        log: &BreadcrumbLog,
        redact_paths: bool,
    ) -> Self {
        let raw_msg = panic_message.into();
        let raw_loc = location;
        let breadcrumbs = log
            .snapshot()
            .into_iter()
            .map(|mut entry| {
                if redact_paths {
                    entry.message = redact_home_paths(&entry.message);
                }
                entry
            })
            .collect();
        Self {
            app_version: app_version.into(),
            panic_message: if redact_paths {
                redact_home_paths(&raw_msg)
            } else {
                raw_msg
            },
            location: raw_loc.map(|l| {
                if redact_paths {
                    redact_home_paths(&l)
                } else {
                    l
                }
            }),
            gpu_adapter,
            breadcrumbs,
        }
    }

    pub fn to_json_pretty(&self) -> Result<String, serde_json::Error> {
        serde_json::to_string_pretty(self)
    }
}

fn redact_home_paths(input: &str) -> String {
    let mut out = input.to_owned();
    for prefix in ["/Users/", "/home/"] {
        let mut cursor = 0;
        while let Some(rel_idx) = out[cursor..].find(prefix) {
            let start = cursor + rel_idx + prefix.len();
            let end = out[start..]
                .find(['/', '\\', ':', '\n'])
                .map_or(out.len(), |rel| start + rel);
            out.replace_range(start..end, "<redacted>");
            cursor = start + "<redacted>".len();
        }
    }
    let mut cursor = 0;
    while cursor + 9 <= out.len() {
        let bytes = out.as_bytes();
        let matched = bytes[cursor].is_ascii_alphabetic()
            && bytes[cursor + 1] == b':'
            && (bytes[cursor + 2] == b'\\' || bytes[cursor + 2] == b'/')
            && bytes[cursor + 3..cursor + 8].eq_ignore_ascii_case(b"users")
            && (bytes[cursor + 8] == b'\\' || bytes[cursor + 8] == b'/');
        if matched {
            let start = cursor + 9;
            let end = out[start..]
                .find(['/', '\\', ':', '\n'])
                .map_or(out.len(), |rel| start + rel);
            out.replace_range(start..end, "<redacted>");
            cursor = start + "<redacted>".len();
        } else {
            let ch_len = out[cursor..].chars().next().map_or(1, char::len_utf8);
            cursor += ch_len;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn breadcrumb_ring_caps_and_bundle_redacts_user_paths() {
        let mut log = BreadcrumbLog::new(2);
        log.record(10, BreadcrumbCategory::Lifecycle, "boot");
        log.record(
            20,
            BreadcrumbCategory::Navigation,
            "open /Users/alice/doc.ame",
        );
        log.record(30, BreadcrumbCategory::Gpu, "surface lost");
        assert_eq!(log.len(), 2);
        assert_eq!(log.snapshot()[0].timestamp_ms, 20);

        let bundle = CrashDiagnosticBundle::capture(
            "0.1.0",
            "panic at /home/alice/src/main.rs:10",
            Some("/Users/alice/project/lib.rs:5".into()),
            Some("Vulkan".into()),
            &log,
            true,
        );
        let json = bundle.to_json_pretty().unwrap();
        assert!(!json.contains("alice"));
        assert!(json.contains("<redacted>"));
    }
}
