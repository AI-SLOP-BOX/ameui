//! REQ-509: declarative state persistence (`persist("ui.key")`).
//!
//! This module is the platform-agnostic, pure core of the feature. It defines
//! a minimal key/value byte-store trait ([`PersistStore`]), an in-memory mock
//! store for tests ([`MemoryPersistStore`]), JSON encode/decode helpers, the
//! restore policy that falls back safely to a declared default on corrupt
//! data ([`restore_or_default`]), and a small controller that models
//! "state change -> save" / "reload -> restore" ([`PersistBinding`]).
//!
//! Concrete Desktop (`Application Support` / `XDG`) and Web (`localStorage`)
//! stores, plus automatic wiring into `AmeRuntime::set_binding`, are host-side
//! concerns; the hooks here are pure and testable without a platform runtime.

use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};

use serde::{Serialize, de::DeserializeOwned};

/// Error reading, writing, encoding, or validating a persisted value.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersistError(String);

impl PersistError {
    fn new(message: impl Into<String>) -> Self {
        Self(message.into())
    }
}

impl std::fmt::Display for PersistError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl std::error::Error for PersistError {}

/// A key/value store for raw persisted bytes. Keys are dotted identifiers such
/// as `ui.sidebar_w` ([`validate_key`]). Implementations live in the host
/// (filesystem, `localStorage`, ...) so this core stays pure and portable.
pub trait PersistStore: Send + Sync {
    /// Returns the raw bytes for `key`, or `None` when the key is absent.
    fn get(&self, key: &str) -> Option<Vec<u8>>;

    /// Stores the raw bytes for `key`, replacing any previous value.
    fn set(&self, key: &str, bytes: &[u8]) -> Result<(), PersistError>;
}

/// In-memory [`PersistStore`] used by tests and hosts that want ephemeral
/// persistence. Clones share the same backing map, so a clone models a fresh
/// handle onto the same "disk" contents after an application restart.
#[derive(Clone, Default)]
pub struct MemoryPersistStore {
    entries: Arc<Mutex<HashMap<String, Vec<u8>>>>,
}

impl MemoryPersistStore {
    pub fn new() -> Self {
        Self::default()
    }

    /// Simulate an application restart: a new store handle that observes the
    /// same persisted bytes as `self`, exactly as a reload from disk would.
    pub fn simulate_reload(&self) -> Self {
        self.clone()
    }

    /// Inject raw bytes for a key. Tests use this to plant corrupt data that a
    /// real filesystem/`localStorage` would have handed back on load.
    pub fn insert_raw(&self, key: impl Into<String>, bytes: Vec<u8>) {
        self.entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(key.into(), bytes);
    }

    /// Number of keys currently held by the store.
    pub fn len(&self) -> usize {
        self.entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }
}

impl PersistStore for MemoryPersistStore {
    fn get(&self, key: &str) -> Option<Vec<u8>> {
        self.entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(key)
            .cloned()
    }

    fn set(&self, key: &str, bytes: &[u8]) -> Result<(), PersistError> {
        self.entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(key.to_owned(), bytes.to_vec());
        Ok(())
    }
}

/// A persist key is one or more dotted segments of ASCII letters, digits,
/// `_` or `-`. This forbids path separators, whitespace, empty segments and
/// `.`/`..` traversal so keys are safe as file names and object keys alike.
pub fn validate_key(key: &str) -> Result<(), PersistError> {
    if key.is_empty() {
        return Err(PersistError::new("persist key must not be empty"));
    }
    for segment in key.split('.') {
        if segment.is_empty() {
            return Err(PersistError::new(format!(
                "persist key `{key}` has an empty dotted segment"
            )));
        }
        if !segment
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '_' | '-'))
        {
            return Err(PersistError::new(format!(
                "persist key `{key}` may only contain letters, digits, `_`, `-` and `.` separators"
            )));
        }
    }
    Ok(())
}

/// Encode a typed value into the store's JSON byte representation.
pub fn encode<T: Serialize>(value: &T) -> Result<Vec<u8>, PersistError> {
    value.serialize(FiniteFloatChecker)?;
    serde_json::to_vec(value)
        .map_err(|error| PersistError::new(format!("could not encode persisted value: {error}")))
}

/// Decode a typed value from stored bytes. Corrupt bytes produce an error that
/// callers turn into a safe default via [`restore_or_default`].
pub fn decode<T: DeserializeOwned>(bytes: &[u8]) -> Result<T, PersistError> {
    serde_json::from_slice(bytes)
        .map_err(|error| PersistError::new(format!("corrupt persisted value: {error}")))
}

/// Save a typed value under `key`.
pub fn save<T: Serialize, S: PersistStore + ?Sized>(
    store: &S,
    key: &str,
    value: &T,
) -> Result<(), PersistError> {
    validate_key(key)?;
    let bytes = encode(value)?;
    store.set(key, &bytes)
}

/// Where a restored value came from. Exposed so tests and hosts can tell a
/// genuine restore apart from a safe fallback.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RestoreSource {
    /// The key was absent; the declared default is used.
    Default,
    /// A valid stored value was decoded.
    Store,
    /// The key held corrupt data; the declared default is used instead.
    CorruptFallback,
}

/// Detailed form of [`restore_or_default`], reporting the outcome alongside
/// the value.
pub fn restore_detailed<T: DeserializeOwned, S: PersistStore + ?Sized>(
    store: &S,
    key: &str,
    default: T,
) -> (T, RestoreSource) {
    if validate_key(key).is_err() {
        return (default, RestoreSource::Default);
    }
    let Some(bytes) = store.get(key) else {
        return (default, RestoreSource::Default);
    };
    match decode(&bytes) {
        Ok(value) => (value, RestoreSource::Store),
        Err(_) => (default, RestoreSource::CorruptFallback),
    }
}

/// Restore a typed value from `store`, or use `default` when the key is absent,
/// invalid, or holds corrupt bytes. This never panics and never propagates a
/// decode error: corrupt data degrades to the declared default.
pub fn restore_or_default<T: DeserializeOwned, S: PersistStore + ?Sized>(
    store: &S,
    key: &str,
    default: T,
) -> T {
    restore_detailed(store, key, default).0
}

/// A single persisted binding. Construction restores its value; [`set`] saves
/// on every state change; [`reload`] re-reads the store (e.g. at startup).
pub struct PersistBinding<T> {
    key: String,
    store: Arc<dyn PersistStore>,
    default: T,
    value: T,
}

impl<T> PersistBinding<T>
where
    T: Clone + Serialize + DeserializeOwned,
{
    /// Create a binding, restoring the saved value (or `default` on absence /
    /// corruption). An invalid key is rejected up front.
    pub fn new(store: Arc<dyn PersistStore>, key: &str, default: T) -> Result<Self, PersistError> {
        validate_key(key)?;
        let value = restore_or_default(store.as_ref(), key, default.clone());
        Ok(Self {
            key: key.to_owned(),
            store,
            default,
            value,
        })
    }

    pub fn value(&self) -> &T {
        &self.value
    }

    pub fn key(&self) -> &str {
        &self.key
    }

    /// Persist a new value, then publish it in memory. If the write fails the
    /// in-memory value is left untouched.
    pub fn set(&mut self, value: T) -> Result<(), PersistError> {
        save(self.store.as_ref(), &self.key, &value)?;
        self.value = value;
        Ok(())
    }

    /// Re-read the store, restoring the declared default if the stored bytes
    /// are corrupt. Useful as the startup reload hook.
    pub fn reload(&mut self) -> RestoreSource {
        let (value, source) =
            restore_detailed(self.store.as_ref(), &self.key, self.default.clone());
        self.value = value;
        source
    }
}

/// Parsed form of the `persist("key")` declaration modifier.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PersistSpec {
    pub key: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PersistParseError {
    /// Input did not start with `persist(...)`.
    ExpectedCall,
    /// The string key argument was missing or malformed.
    MissingKey,
    /// The key failed [`validate_key`].
    InvalidKey(String),
    /// Unexpected tokens after the closing `)`.
    TrailingTokens,
}

impl std::fmt::Display for PersistParseError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ExpectedCall => formatter.write_str("expected `persist(\"key\")`"),
            Self::MissingKey => formatter.write_str("persist modifier requires a string key"),
            Self::InvalidKey(key) => write!(formatter, "invalid persist key `{key}`"),
            Self::TrailingTokens => formatter.write_str("unexpected tokens after persist modifier"),
        }
    }
}

impl std::error::Error for PersistParseError {}

/// Pure parser for the trailing `persist("key")` modifier text. Accepts an
/// empty string (no modifier) and an optional trailing `;`. Both quote styles
/// are accepted; escape sequences inside the key are not supported (keys are
/// restricted to a small safe grammar by [`validate_key`]).
pub fn parse_persist_modifier(text: &str) -> Result<Option<PersistSpec>, PersistParseError> {
    let mut rest = text.trim();
    if rest.is_empty() {
        return Ok(None);
    }
    let ident_len = rest
        .chars()
        .take_while(|ch| ch.is_ascii_alphanumeric() || *ch == '_')
        .count();
    if &rest[..ident_len] != "persist" {
        return Err(PersistParseError::ExpectedCall);
    }
    rest = rest[ident_len..].trim_start();
    if !rest.starts_with('(') {
        return Err(PersistParseError::ExpectedCall);
    }
    rest = rest[1..].trim_start();
    let quote = rest.chars().next().ok_or(PersistParseError::MissingKey)?;
    if quote != '"' && quote != '\'' {
        return Err(PersistParseError::MissingKey);
    }
    rest = &rest[quote.len_utf8()..];
    let end = rest.find(quote).ok_or(PersistParseError::MissingKey)?;
    let key = &rest[..end];
    rest = &rest[end + quote.len_utf8()..];
    rest = rest.trim_start();
    if !rest.starts_with(')') {
        return Err(PersistParseError::ExpectedCall);
    }
    rest = rest[1..].trim_start();
    if let Some(tail) = rest.strip_prefix(';') {
        rest = tail.trim_start();
    }
    if !rest.is_empty() {
        return Err(PersistParseError::TrailingTokens);
    }
    validate_key(key).map_err(|_| PersistParseError::InvalidKey(key.to_owned()))?;
    Ok(Some(PersistSpec {
        key: key.to_owned(),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn validate_key_accepts_dotted_identifiers_and_rejects_traversal() {
        assert!(validate_key("ui.sidebar_w").is_ok());
        assert!(validate_key("a").is_ok());
        assert!(validate_key("ui.panel-2.left_col").is_ok());
        for bad in [
            "",
            ".",
            "..",
            "ui..key",
            ".ui",
            "ui.",
            "ui/key",
            "../escape",
            "a b",
        ] {
            assert!(
                validate_key(bad).is_err(),
                "expected `{bad}` to be rejected"
            );
        }
    }

    #[test]
    fn restore_uses_default_when_key_is_absent() {
        let store = MemoryPersistStore::new();
        let (value, source) = restore_detailed(&store, "ui.missing", 7_i64);
        assert_eq!(value, 7);
        assert_eq!(source, RestoreSource::Default);
    }

    // PIN 1: a state change that saved to the store must survive a reload.
    #[test]
    fn pin_saved_value_is_restored_after_store_reload() {
        let store = MemoryPersistStore::new();
        save(&store, "ui.sidebar_w", &260.0_f64).unwrap();
        save(&store, "ui.sidebar_w", &412.5_f64).unwrap(); // state change overwrites
        let reloaded = store.simulate_reload();
        let (value, source) = restore_detailed(&reloaded, "ui.sidebar_w", 260.0_f64);
        assert_eq!(value, 412.5, "saved value must survive a store reload");
        assert_eq!(source, RestoreSource::Store);
    }

    // PIN 2: corrupt stored bytes must degrade to the declared default.
    #[test]
    fn pin_corrupt_data_falls_back_to_default_safely() {
        let store = MemoryPersistStore::new();
        store.insert_raw("ui.sidebar_w", b"{not valid json".to_vec());
        let (value, source) = restore_detailed(&store, "ui.sidebar_w", 260.0_f64);
        assert_eq!(value, 260.0, "corrupt data must fall back to the default");
        assert_eq!(source, RestoreSource::CorruptFallback);
    }

    // PIN 3: the controller ties save-on-change and reload-to-restore together.
    #[test]
    fn pin_binding_auto_saves_and_restores_across_restart() {
        let store = MemoryPersistStore::new();
        let mut binding =
            PersistBinding::new(Arc::new(store.simulate_reload()), "ui.width", 100.0_f64).unwrap();
        assert_eq!(*binding.value(), 100.0);
        binding.set(333.5).unwrap();

        // Fresh controller over the same store, as after an application restart.
        let reopened =
            PersistBinding::<f64>::new(Arc::new(store.simulate_reload()), "ui.width", 100.0)
                .unwrap();
        assert_eq!(*reopened.value(), 333.5);
    }

    // PIN 4: corrupt data falls back to the *declared* default, not the last
    // in-memory value, even after the binding had already changed once.
    #[test]
    fn pin_corrupt_reload_uses_declared_default_not_last_value() {
        let store: Arc<dyn PersistStore> = Arc::new(MemoryPersistStore::new());
        let mut binding = PersistBinding::new(Arc::clone(&store), "ui.width", 100.0_f64).unwrap();
        binding.set(555.0).unwrap();
        store.set("ui.width", b"garbage").unwrap();
        assert_eq!(binding.reload(), RestoreSource::CorruptFallback);
        assert_eq!(*binding.value(), 100.0);
    }

    #[test]
    fn parse_persist_modifier_accepts_documented_forms() {
        assert_eq!(parse_persist_modifier(""), Ok(None));
        assert_eq!(parse_persist_modifier("   "), Ok(None));
        let expected = Some(PersistSpec {
            key: "ui.sidebar_w".to_owned(),
        });
        assert_eq!(
            parse_persist_modifier(r#"persist("ui.sidebar_w")"#),
            Ok(expected.clone())
        );
        assert_eq!(
            parse_persist_modifier(r#" persist("ui.sidebar_w") ; "#),
            Ok(expected.clone())
        );
        assert_eq!(
            parse_persist_modifier("persist('ui.sidebar_w')"),
            Ok(expected)
        );
    }

    #[test]
    fn parse_persist_modifier_rejects_bad_input() {
        assert_eq!(
            parse_persist_modifier("remember(\"ui.key\")"),
            Err(PersistParseError::ExpectedCall)
        );
        assert_eq!(
            parse_persist_modifier("persist(ui.key)"),
            Err(PersistParseError::MissingKey)
        );
        assert_eq!(
            parse_persist_modifier(r#"persist("../escape")"#),
            Err(PersistParseError::InvalidKey("../escape".into()))
        );
        assert_eq!(
            parse_persist_modifier(r#"persist("a") junk"#),
            Err(PersistParseError::TrailingTokens)
        );
    }

    // PIN 5: the real `.ame` parser records the persist key on bind/state.
    #[test]
    fn pin_compile_records_persist_modifier_on_bind_and_state() {
        let runtime = crate::lang::compile(
            "persist_probe.ame",
            r#"
app PersistProbe {
  window {
    title: "Persist Probe"
    size: 320, 240
    min_size: 200, 160
  }
  bind sidebar_w: Float = 260.0 persist("ui.sidebar_w");
  state theme_name: String = "light" persist("ui.theme");
  view { Text("ok") }
}
"#,
        )
        .expect("persist modifier source compiles");
        assert_eq!(
            runtime
                .persisted_bindings()
                .get("sidebar_w")
                .map(String::as_str),
            Some("ui.sidebar_w")
        );
        assert_eq!(
            runtime
                .persisted_bindings()
                .get("theme_name")
                .map(String::as_str),
            Some("ui.theme")
        );
    }

    #[test]
    fn compile_rejects_persist_modifier_with_unsafe_key() {
        let result = crate::lang::compile(
            "persist_bad.ame",
            r#"
app PersistBad {
  window {
    title: "Persist Bad"
    size: 320, 240
    min_size: 200, 160
  }
  bind sidebar_w: Float = 260.0 persist("../escape");
  view { Text("ok") }
}
"#,
        );
        assert!(
            result.is_err(),
            "unsafe persist key must be rejected at check time"
        );
    }
}

struct FiniteFloatChecker;

impl serde::ser::Error for PersistError {
    fn custom<T: std::fmt::Display>(msg: T) -> Self {
        Self::new(msg.to_string())
    }
}

impl serde::ser::Serializer for FiniteFloatChecker {
    type Ok = ();
    type Error = PersistError;
    type SerializeSeq = Self;
    type SerializeTuple = Self;
    type SerializeTupleStruct = Self;
    type SerializeTupleVariant = Self;
    type SerializeMap = Self;
    type SerializeStruct = Self;
    type SerializeStructVariant = Self;

    fn serialize_bool(self, _: bool) -> Result<(), PersistError> {
        Ok(())
    }
    fn serialize_i8(self, _: i8) -> Result<(), PersistError> {
        Ok(())
    }
    fn serialize_i16(self, _: i16) -> Result<(), PersistError> {
        Ok(())
    }
    fn serialize_i32(self, _: i32) -> Result<(), PersistError> {
        Ok(())
    }
    fn serialize_i64(self, _: i64) -> Result<(), PersistError> {
        Ok(())
    }
    fn serialize_u8(self, _: u8) -> Result<(), PersistError> {
        Ok(())
    }
    fn serialize_u16(self, _: u16) -> Result<(), PersistError> {
        Ok(())
    }
    fn serialize_u32(self, _: u32) -> Result<(), PersistError> {
        Ok(())
    }
    fn serialize_u64(self, _: u64) -> Result<(), PersistError> {
        Ok(())
    }
    fn serialize_f32(self, v: f32) -> Result<(), PersistError> {
        if v.is_finite() {
            Ok(())
        } else {
            Err(PersistError::new("non-finite f32 cannot be persisted"))
        }
    }
    fn serialize_f64(self, v: f64) -> Result<(), PersistError> {
        if v.is_finite() {
            Ok(())
        } else {
            Err(PersistError::new("non-finite f64 cannot be persisted"))
        }
    }
    fn serialize_char(self, _: char) -> Result<(), PersistError> {
        Ok(())
    }
    fn serialize_str(self, _: &str) -> Result<(), PersistError> {
        Ok(())
    }
    fn serialize_bytes(self, _: &[u8]) -> Result<(), PersistError> {
        Ok(())
    }
    fn serialize_none(self) -> Result<(), PersistError> {
        Ok(())
    }
    fn serialize_some<T: ?Sized + Serialize>(self, v: &T) -> Result<(), PersistError> {
        v.serialize(self)
    }
    fn serialize_unit(self) -> Result<(), PersistError> {
        Ok(())
    }
    fn serialize_unit_struct(self, _: &str) -> Result<(), PersistError> {
        Ok(())
    }
    fn serialize_unit_variant(self, _: &str, _: u32, _: &str) -> Result<(), PersistError> {
        Ok(())
    }
    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _: &str,
        v: &T,
    ) -> Result<(), PersistError> {
        v.serialize(self)
    }
    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _: &str,
        _: u32,
        _: &str,
        v: &T,
    ) -> Result<(), PersistError> {
        v.serialize(self)
    }
    fn serialize_seq(self, _: Option<usize>) -> Result<Self, PersistError> {
        Ok(self)
    }
    fn serialize_tuple(self, _: usize) -> Result<Self, PersistError> {
        Ok(self)
    }
    fn serialize_tuple_struct(self, _: &str, _: usize) -> Result<Self, PersistError> {
        Ok(self)
    }
    fn serialize_tuple_variant(
        self,
        _: &str,
        _: u32,
        _: &str,
        _: usize,
    ) -> Result<Self, PersistError> {
        Ok(self)
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Self, PersistError> {
        Ok(self)
    }
    fn serialize_struct(self, _: &str, _: usize) -> Result<Self, PersistError> {
        Ok(self)
    }
    fn serialize_struct_variant(
        self,
        _: &str,
        _: u32,
        _: &str,
        _: usize,
    ) -> Result<Self, PersistError> {
        Ok(self)
    }
}

impl serde::ser::SerializeSeq for FiniteFloatChecker {
    type Ok = ();
    type Error = PersistError;
    fn serialize_element<T: ?Sized + Serialize>(&mut self, v: &T) -> Result<(), PersistError> {
        v.serialize(FiniteFloatChecker)
    }
    fn end(self) -> Result<(), PersistError> {
        Ok(())
    }
}
impl serde::ser::SerializeTuple for FiniteFloatChecker {
    type Ok = ();
    type Error = PersistError;
    fn serialize_element<T: ?Sized + Serialize>(&mut self, v: &T) -> Result<(), PersistError> {
        v.serialize(FiniteFloatChecker)
    }
    fn end(self) -> Result<(), PersistError> {
        Ok(())
    }
}
impl serde::ser::SerializeTupleStruct for FiniteFloatChecker {
    type Ok = ();
    type Error = PersistError;
    fn serialize_field<T: ?Sized + Serialize>(&mut self, v: &T) -> Result<(), PersistError> {
        v.serialize(FiniteFloatChecker)
    }
    fn end(self) -> Result<(), PersistError> {
        Ok(())
    }
}
impl serde::ser::SerializeTupleVariant for FiniteFloatChecker {
    type Ok = ();
    type Error = PersistError;
    fn serialize_field<T: ?Sized + Serialize>(&mut self, v: &T) -> Result<(), PersistError> {
        v.serialize(FiniteFloatChecker)
    }
    fn end(self) -> Result<(), PersistError> {
        Ok(())
    }
}
impl serde::ser::SerializeMap for FiniteFloatChecker {
    type Ok = ();
    type Error = PersistError;
    fn serialize_key<T: ?Sized + Serialize>(&mut self, v: &T) -> Result<(), PersistError> {
        v.serialize(FiniteFloatChecker)
    }
    fn serialize_value<T: ?Sized + Serialize>(&mut self, v: &T) -> Result<(), PersistError> {
        v.serialize(FiniteFloatChecker)
    }
    fn end(self) -> Result<(), PersistError> {
        Ok(())
    }
}
impl serde::ser::SerializeStruct for FiniteFloatChecker {
    type Ok = ();
    type Error = PersistError;
    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        _: &str,
        v: &T,
    ) -> Result<(), PersistError> {
        v.serialize(FiniteFloatChecker)
    }
    fn end(self) -> Result<(), PersistError> {
        Ok(())
    }
}
impl serde::ser::SerializeStructVariant for FiniteFloatChecker {
    type Ok = ();
    type Error = PersistError;
    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        _: &str,
        v: &T,
    ) -> Result<(), PersistError> {
        v.serialize(FiniteFloatChecker)
    }
    fn end(self) -> Result<(), PersistError> {
        Ok(())
    }
}

#[cfg(test)]
mod finite_float_tests {
    use super::*;

    #[test]
    fn save_rejects_non_finite_floats() {
        let s = MemoryPersistStore::new();
        assert!(save(&s, "nan", &f64::NAN).is_err());
        assert!(save(&s, "inf", &f64::INFINITY).is_err());
        assert!(save(&s, "f32_nan", &f32::NAN).is_err());
        assert!(save(&s, "ok", &1.5_f64).is_ok());
    }
}
