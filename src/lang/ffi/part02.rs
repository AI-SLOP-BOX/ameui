use super::*;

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

pub(crate) unsafe fn set_binding_from_ffi(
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
/// `runtime` must be null or point to a live Ame runtime handle; freeing the
/// handle must not race with calls.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_app_name(runtime: *const FfiRuntime) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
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
    }))
    .unwrap_or(ptr::null_mut())
}

/// Read an integer state. Returns 1 when found with the requested type, 0 for
/// an unknown state or mismatched type, and -1 for invalid pointers/UTF-8.
///
/// # Safety
/// `runtime` must be null or point to a live handle; freeing the handle
/// must not race with calls; freeing the handle
/// must not race with calls. `name` must be null or a
/// readable NUL-terminated UTF-8 string. `output` must be null or writable for
/// one `i64`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_get_int(
    runtime: *const FfiRuntime,
    name: *const c_char,
    output: *mut i64,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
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
    }))
    .unwrap_or(-1)
}

/// Read a boolean state. Returns 1 when found with the requested type, 0 for
/// an unknown state or mismatched type, and -1 for invalid pointers/UTF-8.
///
/// # Safety
/// `runtime` must be null or point to a live handle; freeing the handle
/// must not race with calls; freeing the handle
/// must not race with calls. `name` must be null or a
/// readable NUL-terminated UTF-8 string. `output` must be null or writable for
/// one `i32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_get_bool(
    runtime: *const FfiRuntime,
    name: *const c_char,
    output: *mut i32,
) -> i32 {
    catch_unwind(AssertUnwindSafe(|| {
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
    }))
    .unwrap_or(-1)
}

/// Read a string state as an owned UTF-8 string; caller frees it with
/// `ame_string_free`. Returns null for an unknown state or mismatched type.
///
/// # Safety
/// `runtime` must be null or point to a live handle; freeing the handle
/// must not race with calls; `name` must be null or a
/// readable NUL-terminated UTF-8 string.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_get_string(
    runtime: *const FfiRuntime,
    name: *const c_char,
) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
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
    }))
    .unwrap_or(ptr::null_mut())
}

/// Return the immutable window configuration as an owned JSON string.
///
/// # Safety
/// `runtime` must be null or point to a live Ame runtime handle; freeing the
/// handle must not race with calls.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_window_json(runtime: *const FfiRuntime) -> *mut c_char {
    catch_unwind(AssertUnwindSafe(|| {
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
    }))
    .unwrap_or(ptr::null_mut())
}

/// Destroy a runtime handle; null is accepted.
///
/// # Safety
/// A non-null `runtime` must be a live handle returned by `ame_runtime_new`,
/// and it must not be used or freed again after this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_free(runtime: *mut FfiRuntime) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !runtime.is_null() {
            // SAFETY: handle was allocated by ame_runtime_new and is freed once.
            drop(unsafe { Box::from_raw(runtime) });
        }
    }));
}

/// Free a string returned by any Ame C ABI function; null is accepted.
///
/// # Safety
/// A non-null `value` must be a live string pointer returned by this ABI and
/// must not have been freed already.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_string_free(value: *mut c_char) {
    let _ = catch_unwind(AssertUnwindSafe(|| {
        if !value.is_null() {
            // SAFETY: pointer was returned by a function in this ABI and freed once.
            drop(unsafe { CString::from_raw(value) });
        }
    }));
}
