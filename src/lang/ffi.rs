//! Stable C ABI for embedding the Ame language runtime.
//!
//! Runtime construction, invocation, event emission, the shared binding update
//! operation, and view-tree assembly have panic guards that translate caught
//! panics to their documented ABI failure values. This is not a guarantee that
//! every exported symbol or every allocation is panic-contained: setter
//! wrappers do some validation before the shared guard, and simple getters,
//! ABI-version lookup, and deallocation do not promise panic recovery. Callers
//! must still honor each function's pointer and ownership safety contract.
//! Returned strings are owned by the caller and must be released with
//! [`ame_string_free`]. Runtime handles must be released with [`ame_runtime_free`].

use std::{
    ffi::{CStr, CString, c_char},
    panic::{AssertUnwindSafe, catch_unwind},
    ptr,
    sync::{Mutex, MutexGuard},
};

use super::{AmeEdition, AmeRuntime, Value, compile_with_edition};

pub struct FfiRuntime(Mutex<AmeRuntime>);

unsafe fn lock_runtime<'a>(runtime: *const FfiRuntime) -> Option<MutexGuard<'a, AmeRuntime>> {
    if runtime.is_null() {
        return None;
    }
    // SAFETY: callers provide a live FfiRuntime handle; the mutex serializes access.
    Some(
        unsafe { &*runtime }
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner),
    )
}

/// Current C ABI revision. Increment on a breaking symbol or ownership change.
#[unsafe(no_mangle)]
pub extern "C" fn ame_ui_abi_version() -> u32 {
    2
}

/// Return the Ame semantic theme selection (0 = light, 1 = dark; -1 on null).
///
/// # Safety
/// `runtime` must be null or point to a live Ame runtime handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_theme(runtime: *const FfiRuntime) -> i32 {
    if runtime.is_null() {
        return -1;
    }
    match unsafe { lock_runtime(runtime) }.map(|runtime| runtime.theme_mode) {
        Some(super::ThemeMode::Light) => 0,
        Some(super::ThemeMode::Dark) => 1,
        None => -1,
    }
}

/// Set the runtime's semantic theme (0 = light, 1 = dark). Returns 1 on
/// success and 0 when the handle, theme value, or runtime update is invalid.
///
/// # Safety
/// `runtime` must be null or a live mutable runtime handle. `error_out` must
/// be null or point to writable storage initialized to null or an Ame-owned
/// string. Ame frees the old Ame-owned string when reusing the slot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_set_theme(
    runtime: *mut FfiRuntime,
    theme: i32,
    error_out: *mut *mut c_char,
) -> i32 {
    clear_error(error_out);
    if runtime.is_null() {
        set_error(error_out, "runtime must not be null");
        return 0;
    }
    let mode = match theme {
        0 => super::ThemeMode::Light,
        1 => super::ThemeMode::Dark,
        _ => {
            set_error(error_out, "theme must be 0 (light) or 1 (dark)");
            return 0;
        }
    };
    let result = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: the caller supplies a live mutable runtime handle.
        let mut runtime = unsafe { lock_runtime(runtime) }.ok_or("runtime is unavailable")?;
        runtime.theme_mode = mode;
        runtime.theme = match mode {
            super::ThemeMode::Light => crate::theme::Theme::light(),
            super::ThemeMode::Dark => crate::theme::Theme::dark(),
        };
        Ok::<(), &str>(())
    }));
    match result {
        Ok(Ok(())) => 1,
        Ok(Err(error)) => {
            set_error(error_out, error);
            0
        }
        Err(_) => {
            set_error(error_out, "panic while changing Ame theme");
            0
        }
    }
}

fn cstring(value: impl AsRef<str>) -> Option<CString> {
    CString::new(value.as_ref()).ok()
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
        let safe_message = message.replace('\0', "�");
        if let Some(message) = cstring(safe_message) {
            // SAFETY: the caller provides a writable out-pointer by contract.
            unsafe { *output = message.into_raw() };
        }
    }
}

/// Compile source text. `error_out` may be null; otherwise it receives an
/// allocated diagnostic string on failure. The returned handle is nullable.
///
/// # Safety
/// `source` must point to a readable NUL-terminated UTF-8 string. `error_out`
/// must be null or point to writable storage initialized to null or an
/// Ame-owned string. Ame releases its previous string when reusing the slot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_new(
    source: *const c_char,
    error_out: *mut *mut c_char,
) -> *mut FfiRuntime {
    // SAFETY: forward the original legacy-default behavior to the versioned
    // constructor using the documented legacy edition identifier.
    unsafe { ame_runtime_new_with_edition(source, 0, error_out) }
}

/// Compile source text using an explicit language edition. Edition `0` selects
/// legacy syntax; edition `2026` selects the 2026 dialect. Returns null for an
/// invalid edition, invalid source, or caught panic.
///
/// # Safety
/// `source` must point to a readable NUL-terminated UTF-8 string. `error_out`
/// must be null or point to writable storage initialized to null or an
/// Ame-owned string. Ame releases its previous string when reusing the slot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_new_with_edition(
    source: *const c_char,
    edition: u32,
    error_out: *mut *mut c_char,
) -> *mut FfiRuntime {
    clear_error(error_out);
    let result = catch_unwind(AssertUnwindSafe(|| {
        let edition = match edition {
            0 => AmeEdition::Legacy,
            2026 => AmeEdition::Edition2026,
            _ => return Err(format!("unsupported Ame language edition `{edition}`")),
        };
        if source.is_null() {
            return Err("source must not be null".to_owned());
        }
        // SAFETY: source must point to a valid NUL-terminated UTF-8 string.
        let source = unsafe { CStr::from_ptr(source) }
            .to_str()
            .map_err(|e| e.to_string())?;
        compile_with_edition("<embedded>", source, edition).map_err(|e| e.to_string())
    }));
    match result {
        Ok(Ok(runtime)) => Box::into_raw(Box::new(FfiRuntime(Mutex::new(runtime)))),
        Ok(Err(error)) => {
            set_error(error_out, &error);
            ptr::null_mut()
        }
        Err(_) => {
            set_error(error_out, "panic while compiling Ame source");
            ptr::null_mut()
        }
    }
}

/// Execute a named Ame action. Returns 1 on success and 0 on failure.
///
/// # Safety
/// `runtime` must be null or a live handle; freeing the handle must not race with calls;
/// `action` must be null or a readable NUL-terminated UTF-8 string. `error_out`
/// must be null or point to writable storage for one `char*`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_invoke(
    runtime: *mut FfiRuntime,
    action: *const c_char,
    error_out: *mut *mut c_char,
) -> i32 {
    clear_error(error_out);
    if runtime.is_null() || action.is_null() {
        set_error(error_out, "runtime and action must not be null");
        return 0;
    }
    let result = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: non-null pointers are required to be live handles and C strings.
        let mut runtime = unsafe { lock_runtime(runtime) }.ok_or("runtime is unavailable")?;
        let action = unsafe { CStr::from_ptr(action) }
            .to_str()
            .map_err(|e| e.to_string())?;
        runtime.invoke_action(action).map_err(|e| e.to_string())
    }));
    match result {
        Ok(Ok(())) => 1,
        Ok(Err(error)) => {
            set_error(error_out, &error);
            0
        }
        Err(_) => {
            set_error(error_out, "panic while invoking Ame action");
            0
        }
    }
}

/// Emit a text-change event for a declared host action (used by foreign GUI hosts).
///
/// # Safety
/// `runtime` must be null or a live handle. Calls on one handle are serialized;
/// freeing the handle must not race with any other call.
/// `action` and `value` must be null or readable NUL-terminated UTF-8 strings.
/// `error_out` must be null or point to writable storage initialized to null or
/// an Ame-owned string. Ame frees the old Ame-owned string when reusing the slot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_emit_text_change(
    runtime: *mut FfiRuntime,
    action: *const c_char,
    value: *const c_char,
    error_out: *mut *mut c_char,
) -> i32 {
    clear_error(error_out);
    if runtime.is_null() || action.is_null() || value.is_null() {
        set_error(error_out, "runtime, action, and value must not be null");
        return 0;
    }
    let result = catch_unwind(AssertUnwindSafe(|| {
        let action = unsafe { CStr::from_ptr(action) }
            .to_str()
            .map_err(|e| e.to_string())?;
        let value = unsafe { CStr::from_ptr(value) }
            .to_str()
            .map_err(|e| e.to_string())?;
        unsafe { lock_runtime(runtime) }
            .ok_or("runtime is unavailable")?
            .invoke_action_with_value(action, super::ActionValue::Text(value.to_owned()))
            .map_err(|e| e.to_string())
    }));
    match result {
        Ok(Ok(())) => 1,
        Ok(Err(error)) => {
            set_error(error_out, &error);
            0
        }
        Err(_) => {
            set_error(error_out, "panic while emitting Ame text event");
            0
        }
    }
}

/// Emit a string value for any declared String host action, such as a tab
/// selection or a text field change.
///
/// # Safety
/// The pointer and ownership requirements match `ame_runtime_emit_text_change`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_emit_string_action(
    runtime: *mut FfiRuntime,
    action: *const c_char,
    value: *const c_char,
    error_out: *mut *mut c_char,
) -> i32 {
    // SAFETY: this is an alias with a broader semantic name and identical ABI contract.
    unsafe { ame_runtime_emit_text_change(runtime, action, value, error_out) }
}

/// Emit a checkbox-change event for a declared host action (checked must be 0 or 1).
///
/// # Safety
/// `runtime` must be null or a live handle; freeing the handle must not race with calls;
/// `action` must be null or a readable NUL-terminated UTF-8 string. `error_out`
/// must be null or point to writable storage for one `char*`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_emit_checkbox_change(
    runtime: *mut FfiRuntime,
    action: *const c_char,
    checked: i32,
    error_out: *mut *mut c_char,
) -> i32 {
    if checked != 0 && checked != 1 {
        set_error(error_out, "boolean value must be 0 or 1");
        return 0;
    }
    clear_error(error_out);
    if runtime.is_null() || action.is_null() {
        set_error(error_out, "runtime and action must not be null");
        return 0;
    }
    let result = catch_unwind(AssertUnwindSafe(|| {
        let action = unsafe { CStr::from_ptr(action) }
            .to_str()
            .map_err(|e| e.to_string())?;
        unsafe { lock_runtime(runtime) }
            .ok_or("runtime is unavailable")?
            .invoke_action_with_value(action, super::ActionValue::Checked(checked == 1))
            .map_err(|e| e.to_string())
    }));
    match result {
        Ok(Ok(())) => 1,
        Ok(Err(error)) => {
            set_error(error_out, &error);
            0
        }
        Err(_) => {
            set_error(error_out, "panic while emitting Ame checkbox event");
            0
        }
    }
}

/// Emit a slider or other floating-point control event to a declared host action.
///
/// # Safety
/// `runtime` must be null or a live handle; freeing it must not race with calls.
/// `action` must be null or a readable NUL-terminated UTF-8 string. `error_out`
/// must be null or point to writable storage initialized to null or an Ame-owned string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_emit_number_change(
    runtime: *mut FfiRuntime,
    action: *const c_char,
    value: f64,
    error_out: *mut *mut c_char,
) -> i32 {
    clear_error(error_out);
    if runtime.is_null() || action.is_null() {
        set_error(error_out, "runtime and action must not be null");
        return 0;
    }
    if !value.is_finite() {
        set_error(error_out, "numeric value must be finite");
        return 0;
    }
    let result = catch_unwind(AssertUnwindSafe(|| {
        let action = unsafe { CStr::from_ptr(action) }
            .to_str()
            .map_err(|e| e.to_string())?;
        unsafe { lock_runtime(runtime) }
            .ok_or("runtime is unavailable")?
            .invoke_action_with_value(action, super::ActionValue::Number(value))
            .map_err(|e| e.to_string())
    }));
    match result {
        Ok(Ok(())) => 1,
        Ok(Err(error)) => {
            set_error(error_out, &error);
            0
        }
        Err(_) => {
            set_error(error_out, "panic while emitting Ame numeric event");
            0
        }
    }
}

/// Read the next event emitted by an external `action name;` declaration.
/// Direct `bind:` updates are left queued for `ame_runtime_next_event_json`.
/// The returned action name is owned and freed with `ame_string_free`.
///
/// # Safety
/// `runtime` must be null or a live handle; freeing the handle must not race with calls.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_next_action(runtime: *mut FfiRuntime) -> *mut c_char {
    if runtime.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: caller passes a live mutable handle returned from ame_runtime_new.
    unsafe { lock_runtime(runtime) }
        .and_then(|mut runtime| runtime.take_pending_action())
        .and_then(cstring)
        .map(CString::into_raw)
        .unwrap_or(ptr::null_mut())
}

/// Poll a host action as a JSON object with name, typed value, and optional
/// stable target path. Direct `bind:` controls also include `binding`, naming
/// the host-owned value to mirror; named actions return `binding: null`.
/// `value` is a string for text, a boolean for checkboxes, and null for buttons;
/// `target` lets list actions identify their keyed row.
///
/// # Safety
/// `runtime` must be null or a live handle; freeing the handle must not race with calls.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_next_event_json(runtime: *mut FfiRuntime) -> *mut c_char {
    if runtime.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: caller passes a live mutable handle returned from ame_runtime_new.
    let Some(event) =
        (unsafe { lock_runtime(runtime) }).and_then(|mut runtime| runtime.take_pending_event())
    else {
        return ptr::null_mut();
    };
    let binding = event.binding_name().map(str::to_owned);
    serde_json::to_string(&serde_json::json!({
        "name": event.name,
        "value": event.value,
        "target": event.target,
        "binding": binding
    }))
    .ok()
    .and_then(cstring)
    .map(CString::into_raw)
    .unwrap_or(ptr::null_mut())
}

/// Set an Int binding from the foreign host. Returns 1 on success and 0 on error.
///
/// # Safety
/// `runtime` must be null or a live handle; freeing the handle must not race with calls.
/// `name` must be null or a readable NUL-terminated UTF-8 string. `error_out`
/// must be null or point to writable storage for one `char*`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_set_int(
    runtime: *mut FfiRuntime,
    name: *const c_char,
    value: i64,
    error_out: *mut *mut c_char,
) -> i32 {
    // SAFETY: argument validity is checked by the shared FFI helper.
    unsafe { set_binding_from_ffi(runtime, name, Value::Int(value), error_out) }
}

/// Set a Float binding from the foreign host. Non-finite values are rejected.
///
/// # Safety
/// `runtime` must be null or a live handle; freeing it must not race with calls.
/// `name` must be null or a readable NUL-terminated UTF-8 string; `error_out`
/// must be null or point to writable storage for one `char*`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_set_float(
    runtime: *mut FfiRuntime,
    name: *const c_char,
    value: f64,
    error_out: *mut *mut c_char,
) -> i32 {
    if !value.is_finite() {
        set_error(error_out, "Float binding must be finite");
        return 0;
    }
    unsafe { set_binding_from_ffi(runtime, name, Value::Float(value), error_out) }
}

/// Set a Bool binding from the foreign host. `value` must be 0 or 1.
///
/// # Safety
/// `runtime` must be null or a live handle; freeing the handle must not race with calls.
/// `name` must be null or a readable NUL-terminated UTF-8 string. `error_out`
/// must be null or point to writable storage for one `char*`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_set_bool(
    runtime: *mut FfiRuntime,
    name: *const c_char,
    value: i32,
    error_out: *mut *mut c_char,
) -> i32 {
    if value != 0 && value != 1 {
        set_error(error_out, "boolean value must be 0 or 1");
        return 0;
    }
    // SAFETY: argument validity is checked by the shared FFI helper.
    unsafe { set_binding_from_ffi(runtime, name, Value::Bool(value == 1), error_out) }
}

/// Set a String binding from the foreign host. Input is NUL-terminated UTF-8.
///
/// # Safety
/// `runtime` must be null or a live handle; freeing the handle must not race with calls.
/// `name` and `value` must be null or readable NUL-terminated UTF-8 strings.
/// `error_out` must be null or point to writable storage initialized to null or
/// an Ame-owned string. Ame frees the old Ame-owned string when reusing the slot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_set_string(
    runtime: *mut FfiRuntime,
    name: *const c_char,
    value: *const c_char,
    error_out: *mut *mut c_char,
) -> i32 {
    if runtime.is_null() || name.is_null() || value.is_null() {
        set_error(
            error_out,
            "runtime, binding name, and value must not be null",
        );
        return 0;
    }
    // SAFETY: caller provides live runtime and NUL-terminated UTF-8 strings.
    let value = match unsafe { CStr::from_ptr(value) }.to_str() {
        Ok(value) => Value::String(value.to_owned()),
        Err(error) => {
            set_error(error_out, &error.to_string());
            return 0;
        }
    };
    // SAFETY: argument validity is checked by the shared FFI helper.
    unsafe { set_binding_from_ffi(runtime, name, value, error_out) }
}

/// Set a typed Ame binding from a JSON scalar/list/record value. This allows
/// hosts to update `List<Record>` collections without a language-specific ABI.
///
/// # Safety
/// `runtime` must be null or a live handle; freeing the handle must not race with calls.
/// `name` and `json` must be null or readable NUL-terminated UTF-8 strings.
/// `error_out` must be null or point to writable storage initialized to null or
/// an Ame-owned string. Ame frees the old Ame-owned string when reusing the slot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_set_binding_json(
    runtime: *mut FfiRuntime,
    name: *const c_char,
    json: *const c_char,
    error_out: *mut *mut c_char,
) -> i32 {
    clear_error(error_out);
    if runtime.is_null() || name.is_null() || json.is_null() {
        set_error(
            error_out,
            "runtime, binding name, and JSON value must not be null",
        );
        return 0;
    }
    let name = match unsafe { CStr::from_ptr(name) }.to_str() {
        Ok(name) => name,
        Err(error) => {
            set_error(error_out, &error.to_string());
            return 0;
        }
    };
    let json = match unsafe { CStr::from_ptr(json) }.to_str() {
        Ok(json) => json,
        Err(error) => {
            set_error(error_out, &error.to_string());
            return 0;
        }
    };
    let parsed: serde_json::Value = match serde_json::from_str(json) {
        Ok(value) => value,
        Err(error) => {
            set_error(error_out, &error.to_string());
            return 0;
        }
    };
    let value = match value_from_json(parsed) {
        Ok(value) => value,
        Err(error) => {
            set_error(error_out, &error);
            return 0;
        }
    };
    let Ok(name) = CString::new(name) else {
        set_error(error_out, "binding name contains NUL");
        return 0;
    };
    unsafe { set_binding_from_ffi(runtime, name.as_ptr(), value, error_out) }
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

unsafe fn set_binding_from_ffi(
    runtime: *mut FfiRuntime,
    name: *const c_char,
    value: Value,
    error_out: *mut *mut c_char,
) -> i32 {
    clear_error(error_out);
    // Keep shared validation and mutation inside the unwind boundary; a panic
    // in this work maps to the setter's documented failure value, 0.
    let result = catch_unwind(AssertUnwindSafe(|| {
        if runtime.is_null() || name.is_null() {
            return Err("runtime and binding name must not be null".to_owned());
        }
        // SAFETY: caller provides a live mutable runtime and NUL-terminated UTF-8 name.
        let name = unsafe { CStr::from_ptr(name) }
            .to_str()
            .map_err(|error| error.to_string())?;
        // SAFETY: caller provides a live mutable runtime handle.
        let mut runtime =
            unsafe { lock_runtime(runtime) }.ok_or_else(|| "runtime is unavailable".to_owned())?;
        runtime
            .set_binding(name, value)
            .map_err(|error| error.to_string())
    }));
    match result {
        Ok(Ok(())) => 1,
        Ok(Err(error)) => {
            set_error(error_out, &error);
            0
        }
        Err(_) => {
            set_error(error_out, "panic while updating Ame binding");
            0
        }
    }
}

/// Serialize the current shared view tree. Release the returned string with
/// `ame_string_free`; null indicates a serialization or rendering error.
///
/// # Safety
/// `runtime` must be null or a live handle; freeing the handle must not race with calls.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_view_json(runtime: *mut FfiRuntime) -> *mut c_char {
    // SAFETY: forwards the caller's runtime handle to the checked ABI function.
    unsafe { ame_runtime_view_json_with_error(runtime, ptr::null_mut()) }
}

/// Serialize the current view tree and return an owned diagnostic through
/// `error_out` when rendering or serialization fails.
///
/// # Safety
/// `runtime` must be null or a live handle; freeing the handle must not race with calls.
/// `error_out` must be null or point to writable storage initialized to null or
/// an Ame-owned string. Ame frees the old Ame-owned string when reusing the slot.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_view_json_with_error(
    runtime: *mut FfiRuntime,
    error_out: *mut *mut c_char,
) -> *mut c_char {
    clear_error(error_out);
    if runtime.is_null() {
        set_error(error_out, "runtime must not be null");
        return ptr::null_mut();
    }
    let result = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller passes a live handle returned from ame_runtime_new.
        let runtime = unsafe { lock_runtime(runtime) }.ok_or("runtime is unavailable")?;
        serde_json::to_string(&runtime.view_tree().map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())
    }));
    match result {
        Ok(Ok(json)) => cstring(json)
            .map(CString::into_raw)
            .unwrap_or(ptr::null_mut()),
        Ok(Err(error)) => {
            set_error(error_out, &error);
            ptr::null_mut()
        }
        Err(_) => {
            set_error(error_out, "panic while building Ame view tree");
            ptr::null_mut()
        }
    }
}

/// Return the app name as a newly allocated UTF-8 string.
///
/// # Safety
/// `runtime` must be null or point to a live Ame runtime handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_app_name(runtime: *const FfiRuntime) -> *mut c_char {
    if runtime.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: caller passes a live handle returned from ame_runtime_new.
    let Some(runtime) = (unsafe { lock_runtime(runtime) }) else {
        return ptr::null_mut();
    };
    cstring(runtime.app_name.as_str())
        .map(CString::into_raw)
        .unwrap_or(ptr::null_mut())
}

/// Read an integer state. Returns 1 when found with the requested type, 0 for
/// an unknown state or mismatched type, and -1 for invalid pointers/UTF-8.
///
/// # Safety
/// `runtime` must be null or point to a live handle. `name` must be null or a
/// readable NUL-terminated UTF-8 string. `output` must be null or writable for
/// one `i64`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_get_int(
    runtime: *const FfiRuntime,
    name: *const c_char,
    output: *mut i64,
) -> i32 {
    if runtime.is_null() || name.is_null() || output.is_null() {
        return -1;
    }
    // SAFETY: inputs are required to point to a live runtime, a C string, and writable output.
    let Some(runtime) = (unsafe { lock_runtime(runtime) }) else {
        return -1;
    };
    let name = unsafe { CStr::from_ptr(name) };
    let Ok(name) = name.to_str() else { return -1 };
    match runtime.state(name) {
        Some(super::Value::Int(value)) => {
            unsafe { *output = *value };
            1
        }
        _ => 0,
    }
}

/// Read a boolean state. Returns 1 when found with the requested type, 0 for
/// an unknown state or mismatched type, and -1 for invalid pointers/UTF-8.
///
/// # Safety
/// `runtime` must be null or point to a live handle. `name` must be null or a
/// readable NUL-terminated UTF-8 string. `output` must be null or writable for
/// one `i32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_get_bool(
    runtime: *const FfiRuntime,
    name: *const c_char,
    output: *mut i32,
) -> i32 {
    if runtime.is_null() || name.is_null() || output.is_null() {
        return -1;
    }
    // SAFETY: inputs are required to point to a live runtime, a C string, and writable output.
    let Some(runtime) = (unsafe { lock_runtime(runtime) }) else {
        return -1;
    };
    let name = unsafe { CStr::from_ptr(name) };
    let Ok(name) = name.to_str() else { return -1 };
    match runtime.state(name) {
        Some(super::Value::Bool(value)) => {
            unsafe { *output = i32::from(*value) };
            1
        }
        _ => 0,
    }
}

/// Read a string state as an owned UTF-8 string; caller frees it with
/// `ame_string_free`. Returns null for an unknown state or mismatched type.
///
/// # Safety
/// `runtime` must be null or point to a live handle; `name` must be null or a
/// readable NUL-terminated UTF-8 string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_get_string(
    runtime: *const FfiRuntime,
    name: *const c_char,
) -> *mut c_char {
    if runtime.is_null() || name.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: inputs are required to point to a live runtime and a C string.
    let Some(runtime) = (unsafe { lock_runtime(runtime) }) else {
        return ptr::null_mut();
    };
    let name = unsafe { CStr::from_ptr(name) };
    let Ok(name) = name.to_str() else {
        return ptr::null_mut();
    };
    match runtime.state(name) {
        Some(super::Value::String(value)) => cstring(value)
            .map(CString::into_raw)
            .unwrap_or(ptr::null_mut()),
        Some(super::Value::Optional(Some(value))) => match value.as_ref() {
            super::Value::String(value) => cstring(value)
                .map(CString::into_raw)
                .unwrap_or(ptr::null_mut()),
            _ => ptr::null_mut(),
        },
        _ => ptr::null_mut(),
    }
}

/// Return the immutable window configuration as an owned JSON string.
///
/// # Safety
/// `runtime` must be null or point to a live Ame runtime handle.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_window_json(runtime: *const FfiRuntime) -> *mut c_char {
    if runtime.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: caller passes a live handle returned from ame_runtime_new.
    let Some(runtime) = (unsafe { lock_runtime(runtime) }) else {
        return ptr::null_mut();
    };
    let config = &runtime.window;
    serde_json::to_string(&serde_json::json!({
        "title": config.title,
        "width": config.width,
        "height": config.height,
        "min_width": config.min_width,
        "min_height": config.min_height,
    }))
    .ok()
    .and_then(cstring)
    .map(CString::into_raw)
    .unwrap_or(ptr::null_mut())
}

/// Destroy a runtime handle; null is accepted.
///
/// # Safety
/// A non-null `runtime` must be a live handle returned by `ame_runtime_new`,
/// and it must not be used or freed again after this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_free(runtime: *mut FfiRuntime) {
    if !runtime.is_null() {
        // SAFETY: handle was allocated by ame_runtime_new and is freed once.
        drop(unsafe { Box::from_raw(runtime) });
    }
}

/// Free a string returned by any Ame C ABI function; null is accepted.
///
/// # Safety
/// A non-null `value` must be a live string pointer returned by this ABI and
/// must not have been freed already.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_string_free(value: *mut c_char) {
    if !value.is_null() {
        // SAFETY: pointer was returned by a function in this ABI and freed once.
        drop(unsafe { CString::from_raw(value) });
    }
}
