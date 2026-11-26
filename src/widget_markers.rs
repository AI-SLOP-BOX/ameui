//! Typed widget markers (REQ-...): the accessibility/cursor string channel is
//! kept for renderer compatibility, but values are encoded as JSON from typed
//! structs instead of hand-built `key=value` strings. A tooltip containing a
//! space or `key=` can no longer corrupt a neighbour's fields.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TransformableMarker {
    pub handles: Vec<String>,
    pub preserve_aspect: bool,
    pub snap_grid: Option<u32>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct FocusScopeMarker {
    pub trap: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SharedElementMarker {
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TooltipMarkerSpec {
    pub text: String,
    pub shortcut: Option<String>,
    pub delay_ms: Option<u32>,
}

/// Encode a typed marker for the string channel. Serialization is total for
/// these structs; a failure is unreachable and reported as an empty string.
pub fn encode<T: Serialize>(value: &T) -> String {
    serde_json::to_string(value).unwrap_or_default()
}

/// Decode a typed marker. `None` means the string was not produced by a typed
/// encoder (legacy `key=value` payloads stay valid for older callers).
pub fn decode<T: for<'de> Deserialize<'de>>(text: &str) -> Option<T> {
    if !text.starts_with('{') {
        return None;
    }
    serde_json::from_str(text).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tooltip_text_with_spaces_and_equals_round_trips() {
        let spec = TooltipMarkerSpec {
            text: "shared_element key=保存 する".to_owned(),
            shortcut: Some("⌘S".to_owned()),
            delay_ms: Some(250),
        };
        let encoded = encode(&spec);
        assert_eq!(decode::<TooltipMarkerSpec>(&encoded), Some(spec));
    }

    #[test]
    fn shared_element_key_with_spaces_round_trips() {
        let marker = SharedElementMarker {
            key: "hero banner key=1".to_owned(),
        };
        assert_eq!(
            decode::<SharedElementMarker>(&encode(&marker)),
            Some(marker)
        );
    }

    #[test]
    fn legacy_strings_are_not_decoded_as_typed() {
        assert!(decode::<SharedElementMarker>("shared_element key=hero").is_none());
    }
}
