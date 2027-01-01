use super::*;

pub(crate) unsafe fn lock_runtime<'a>(
    runtime: *const FfiRuntime,
) -> Option<MutexGuard<'a, AmeRuntime>> {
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
/// `runtime` must be null or point to a live Ame runtime handle; freeing the
/// handle must not race with calls.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_theme(runtime: *const FfiRuntime) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
        if runtime.is_null() {
            return -1;
        }
        // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
        match unsafe { lock_runtime(runtime) }.map(|runtime| runtime.theme_mode) {
            Some(ThemeMode::Light) => 0,
            Some(ThemeMode::Dark) => 1,
            None => -1,
        }
    }))
    .unwrap_or(-1)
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
        0 => ThemeMode::Light,
        1 => ThemeMode::Dark,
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
            ThemeMode::Light => crate::theme::Theme::light(),
            ThemeMode::Dark => crate::theme::Theme::dark(),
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
/// must be null or point to writable storage for one `char*` initialized to
/// null or an Ame-owned string.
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
        // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
        let action = unsafe { CStr::from_ptr(action) }
            .to_str()
            .map_err(|e| e.to_string())?;
        let value = unsafe { CStr::from_ptr(value) }
            .to_str()
            .map_err(|e| e.to_string())?;
        // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
        unsafe { lock_runtime(runtime) }
            .ok_or("runtime is unavailable")?
            .invoke_action_with_value(action, ActionValue::Text(value.to_owned()))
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
/// must be null or point to writable storage for one `char*` initialized to
/// null or an Ame-owned string.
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
        // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
        let action = unsafe { CStr::from_ptr(action) }
            .to_str()
            .map_err(|e| e.to_string())?;
        unsafe { lock_runtime(runtime) }
            .ok_or("runtime is unavailable")?
            .invoke_action_with_value(action, ActionValue::Checked(checked == 1))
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
/// `runtime` must be null or a live handle; freeing the handle must not race with calls.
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
        // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
        let action = unsafe { CStr::from_ptr(action) }
            .to_str()
            .map_err(|e| e.to_string())?;
        unsafe { lock_runtime(runtime) }
            .ok_or("runtime is unavailable")?
            .invoke_action_with_value(action, ActionValue::Number(value))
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
    catch_unwind(AssertUnwindSafe(|| {
        if runtime.is_null() {
            return ptr::null_mut();
        }
        // SAFETY: caller passes a live mutable handle returned from ame_runtime_new.
        unsafe { lock_runtime(runtime) }
            .and_then(|mut runtime| runtime.take_pending_action())
            .and_then(cstring)
            .map(CString::into_raw)
            .unwrap_or(ptr::null_mut())
    }))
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
    catch_unwind(AssertUnwindSafe(|| {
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
    }))
    .unwrap_or(ptr::null_mut())
}

/// Set an Int binding from the foreign host. Returns 1 on success and 0 on error.
///
/// # Safety
/// `runtime` must be null or a live handle; freeing the handle must not race with calls.
/// `name` must be null or a readable NUL-terminated UTF-8 string. `error_out`
/// must be null or point to writable storage for one `char*` initialized to
/// null or an Ame-owned string.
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
/// `runtime` must be null or a live handle; freeing the handle must not race with calls.
/// `name` must be null or a readable NUL-terminated UTF-8 string; `error_out`
/// must be null or point to writable storage for one `char*` initialized to
/// null or an Ame-owned string.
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
    // SAFETY: the FFI call satisfies the surrounding module pointer and lifetime invariants.
    unsafe { set_binding_from_ffi(runtime, name, Value::Float(value), error_out) }
}

/// Set a Bool binding from the foreign host. `value` must be 0 or 1.
///
/// # Safety
/// `runtime` must be null or a live handle; freeing the handle must not race with calls.
/// `name` must be null or a readable NUL-terminated UTF-8 string. `error_out`
/// must be null or point to writable storage for one `char*` initialized to
/// null or an Ame-owned string.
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
    clear_error(error_out);
    if runtime.is_null() || name.is_null() || value.is_null() {
        set_error(
            error_out,
            "runtime, binding name, and value must not be null",
        );
        return 0;
    }
    let result = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller provides live runtime and NUL-terminated UTF-8 strings.
        let value = unsafe { CStr::from_ptr(value) }
            .to_str()
            .map(|value| Value::String(value.to_owned()))
            .map_err(|error| error.to_string())?;
        // SAFETY: argument validity is checked by the shared FFI helper.
        Ok::<i32, String>(unsafe { set_binding_from_ffi(runtime, name, value, error_out) })
    }));
    match result {
        Ok(Ok(code)) => code,
        Ok(Err(error)) => {
            set_error(error_out, &error);
            0
        }
        Err(_) => {
            set_error(error_out, "panic while updating Ame string binding");
            0
        }
    }
}
