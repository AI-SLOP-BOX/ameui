//! NFC tag/IC-card reader & writer contract (#2627) for CoreNFC and Android
//! `NfcAdapter`.
//!
//! Implementing bindings require entitlements/permissions and live in the
//! optional `ameui-nfc` plugin crate. Unsupported hosts use
//! [`NoopNfcBackend`], which reports [`NfcError::Unsupported`].

/// Maximum number of NDEF records per message.
pub const MAX_NDEF_RECORDS: usize = 16;
/// Maximum payload size per NDEF record (1 MiB).
pub const MAX_NDEF_PAYLOAD_BYTES: usize = 1024 * 1024;

/// NDEF Type Name Format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NdefTnf {
    Empty,
    WellKnown,
    MimeMedia,
    AbsoluteUri,
    External,
    Unknown,
    Unchanged,
}

/// A single NDEF record.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NdefRecord {
    pub tnf: NdefTnf,
    /// Type field (e.g. `T` for text, `U` for URI).
    pub record_type: Vec<u8>,
    pub id: Vec<u8>,
    pub payload: Vec<u8>,
}

impl NdefRecord {
    /// Creates a well-known text record (UTF-8, language `en`).
    #[must_use]
    pub fn text(text: &str) -> Self {
        let mut payload = Vec::with_capacity(text.len() + 3);
        payload.push(2);
        payload.extend_from_slice(b"en");
        payload.extend_from_slice(text.as_bytes());
        Self {
            tnf: NdefTnf::WellKnown,
            record_type: vec![b'T'],
            id: Vec::new(),
            payload,
        }
    }

    /// Creates a well-known URI record (shortened `http://www.` etc. prefix
    /// code `0x00` for plain URIs).
    #[must_use]
    pub fn uri(uri: &str) -> Self {
        let mut payload = Vec::with_capacity(uri.len() + 1);
        payload.push(0x00);
        payload.extend_from_slice(uri.as_bytes());
        Self {
            tnf: NdefTnf::WellKnown,
            record_type: vec![b'U'],
            id: Vec::new(),
            payload,
        }
    }

    /// Validates TNF/type/payload consistency and size limits.
    pub fn validate(&self) -> Result<(), NfcError> {
        if self.payload.len() > MAX_NDEF_PAYLOAD_BYTES {
            return Err(NfcError::InvalidMessage(
                "record payload exceeds size limit".to_string(),
            ));
        }
        match self.tnf {
            NdefTnf::Empty => {
                if !self.record_type.is_empty() || !self.payload.is_empty() {
                    return Err(NfcError::InvalidMessage(
                        "empty record must have empty type and payload".to_string(),
                    ));
                }
            }
            NdefTnf::WellKnown | NdefTnf::MimeMedia | NdefTnf::AbsoluteUri | NdefTnf::External => {
                if self.record_type.is_empty() {
                    return Err(NfcError::InvalidMessage(
                        "record type must not be empty for this TNF".to_string(),
                    ));
                }
                if self.record_type.len() > 255 || self.id.len() > 255 {
                    return Err(NfcError::InvalidMessage(
                        "record type/id must be at most 255 bytes".to_string(),
                    ));
                }
            }
            NdefTnf::Unknown | NdefTnf::Unchanged => {}
        }
        Ok(())
    }
}

/// A discovered NFC tag.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NfcTag {
    /// Serial identifier (read-only for most tags).
    pub id: Vec<u8>,
    pub records: Vec<NdefRecord>,
    pub writable: bool,
}

/// Errors reported by NFC backends.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NfcError {
    Unsupported,
    PermissionDenied,
    SessionAlreadyActive,
    NoActiveSession,
    InvalidMessage(String),
    ReadOnlyTag,
    TagLost,
    Backend(String),
}

impl std::fmt::Display for NfcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Unsupported => f.write_str("NFC is unsupported on this host"),
            Self::PermissionDenied => f.write_str("NFC permission was denied"),
            Self::SessionAlreadyActive => f.write_str("an NFC session is already active"),
            Self::NoActiveSession => f.write_str("no NFC session is active"),
            Self::InvalidMessage(reason) => write!(f, "invalid NDEF message: {reason}"),
            Self::ReadOnlyTag => f.write_str("tag is read-only"),
            Self::TagLost => f.write_str("tag left the field"),
            Self::Backend(reason) => write!(f, "NFC backend error: {reason}"),
        }
    }
}

impl std::error::Error for NfcError {}

/// Validates an NDEF message (1..=16 valid records).
pub fn validate_ndef_message(records: &[NdefRecord]) -> Result<(), NfcError> {
    if records.is_empty() || records.len() > MAX_NDEF_RECORDS {
        return Err(NfcError::InvalidMessage(
            "message must contain 1..=16 records".to_string(),
        ));
    }
    for record in records {
        record.validate()?;
    }
    Ok(())
}

/// Listener for tag detection / write completion events.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NfcEvent {
    TagDetected(NfcTag),
    MessageWritten,
    SessionEnded(Option<String>),
}

/// Callback receiving NFC events.
pub type NfcEventListener = std::sync::Arc<dyn Fn(NfcEvent) + Send + Sync>;

/// Backend contract for NFC sessions.
pub trait NfcBackend: Send + Sync {
    /// Returns whether NFC hardware and permissions allow scanning.
    fn is_available(&self) -> bool;
    /// Returns the current authorization state.
    fn is_authorized(&self) -> bool;
    /// Starts a reader session that delivers tag-detected events.
    fn start_session(&self, listener: Option<NfcEventListener>) -> Result<(), NfcError>;
    /// Stops the active session.
    fn stop_session(&self) -> Result<(), NfcError>;
    /// Writes `records` to the currently discovered/active tag.
    fn write_records(&self, records: &[NdefRecord]) -> Result<(), NfcError>;
    /// Returns the last detected tag, if any.
    fn last_tag(&self) -> Option<NfcTag>;
}

/// No-op backend used when no `ameui-nfc` plugin binding is installed.
#[derive(Clone, Copy, Debug, Default)]
pub struct NoopNfcBackend;

impl NfcBackend for NoopNfcBackend {
    fn is_available(&self) -> bool {
        false
    }

    fn is_authorized(&self) -> bool {
        false
    }

    fn start_session(&self, _listener: Option<NfcEventListener>) -> Result<(), NfcError> {
        Err(NfcError::Unsupported)
    }

    fn stop_session(&self) -> Result<(), NfcError> {
        Err(NfcError::Unsupported)
    }

    fn write_records(&self, records: &[NdefRecord]) -> Result<(), NfcError> {
        validate_ndef_message(records)?;
        Err(NfcError::Unsupported)
    }

    fn last_tag(&self) -> Option<NfcTag> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_and_validates_ndef_records() {
        let text = NdefRecord::text("hello");
        assert_eq!(text.tnf, NdefTnf::WellKnown);
        assert_eq!(text.record_type, vec![b'T']);
        assert_eq!(&text.payload[..3], b"\x02en");
        assert!(text.validate().is_ok());

        let uri = NdefRecord::uri("https://example.com");
        assert_eq!(uri.record_type, vec![b'U']);
        assert_eq!(uri.payload[0], 0x00);
        assert!(uri.validate().is_ok());

        let bad = NdefRecord {
            tnf: NdefTnf::WellKnown,
            record_type: vec![],
            id: vec![],
            payload: vec![1],
        };
        assert!(bad.validate().is_err());
        let empty = NdefRecord {
            tnf: NdefTnf::Empty,
            record_type: vec![],
            id: vec![],
            payload: vec![],
        };
        assert!(empty.validate().is_ok());
        let bad_empty = NdefRecord {
            payload: vec![1],
            ..empty
        };
        assert!(bad_empty.validate().is_err());
        assert!(validate_ndef_message(&[]).is_err());
        assert!(validate_ndef_message(&[text, uri]).is_ok());
        assert!(validate_ndef_message(&vec![NdefRecord::text("x"); MAX_NDEF_RECORDS + 1]).is_err());
    }

    #[test]
    fn noop_backend_reports_unsupported() {
        let backend = NoopNfcBackend;
        assert!(!backend.is_available());
        assert!(!backend.is_authorized());
        assert_eq!(backend.start_session(None), Err(NfcError::Unsupported));
        assert_eq!(backend.stop_session(), Err(NfcError::Unsupported));
        assert_eq!(
            backend.write_records(&[NdefRecord::text("hi")]),
            Err(NfcError::Unsupported)
        );
        assert_eq!(backend.last_tag(), None);
    }
}
