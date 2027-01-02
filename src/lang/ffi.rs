use std::{
    ffi::{CStr, CString, c_char},
    panic::{AssertUnwindSafe, catch_unwind},
    ptr,
    sync::{Mutex, MutexGuard},
};

pub(crate) use super::ThemeMode;
use super::{AmeEdition, AmeRuntime, Value, compile_with_edition};
use crate::event::ActionValue;

pub struct FfiRuntime(Mutex<AmeRuntime>);

fn cstring(value: impl AsRef<str>) -> Option<CString> {
    CString::new(value.as_ref()).ok()
}

/// Converts a NUL-terminated C string argument into UTF-8.
///
/// Returns `None` when `ptr` is null or its bytes are not valid UTF-8. The C
/// ABI contract guarantees a non-null pointer stays readable for the call.
fn ffi_str<'a>(ptr: *const c_char) -> Option<&'a str> {
    if ptr.is_null() {
        return None;
    }
    // SAFETY: `ptr` is a non-null argument to an `extern "C"` entrypoint that
    // the caller guarantees points to a NUL-terminated string readable for the
    // duration of the call; `to_str` validates UTF-8.
    unsafe { CStr::from_ptr(ptr) }.to_str().ok()
}

/// The C ABI requires initialized output slots: null or an Ame-owned string.
/// Reusing an error slot releases its prior value before assigning a new one.
fn clear_error(output: *mut *mut c_char) {
    if output.is_null() {
        return;
    }
    // SAFETY: API contract requires a null pointer or a still-owned Ame string.
    let previous = unsafe { *output };
    if !previous.is_null() {
        // SAFETY: the prior pointer came from CString::into_raw in this library.
        drop(unsafe { CString::from_raw(previous) });
    }
    // SAFETY: writable output slot is guaranteed by the API contract.
    unsafe { *output = ptr::null_mut() };
}

fn set_error(output: *mut *mut c_char, message: &str) {
    if !output.is_null() {
        clear_error(output);
        let safe_message = message.replace('\0', "");
        if let Some(message) = cstring(safe_message) {
            // SAFETY: the caller provides a writable out-pointer by contract.
            unsafe { *output = message.into_raw() };
        }
    }
}

fn value_from_json(value: serde_json::Value) -> Result<Value, String> {
    match value {
        serde_json::Value::Null => Ok(Value::Optional(None)),
        serde_json::Value::Bool(value) => Ok(Value::Bool(value)),
        serde_json::Value::Number(value) => value
            .as_i64()
            .map(Value::Int)
            .or_else(|| {
                value
                    .as_f64()
                    .filter(|number| number.is_finite())
                    .map(Value::Float)
            })
            .ok_or_else(|| "Ame numeric bindings require finite numbers".to_owned()),
        serde_json::Value::String(value) => Ok(Value::String(value)),
        serde_json::Value::Array(values) => values
            .into_iter()
            .map(value_from_json)
            .collect::<Result<Vec<_>, _>>()
            .map(Value::List),
        serde_json::Value::Object(values) => values
            .into_iter()
            .map(|(name, value)| Ok((name, value_from_json(value)?)))
            .collect::<Result<_, String>>()
            .map(Value::Record),
    }
}

mod part01;
pub use part01::*;
mod part02;
pub use part02::*;
mod canvas;
pub use canvas::*;
