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
    let result = catch_unwind(AssertUnwindSafe(|| {
        // SAFETY: caller provides live runtime and NUL-terminated UTF-8 strings.
        let name = unsafe { CStr::from_ptr(name) }
            .to_str()
            .map_err(|error| error.to_string())?;
        let json = unsafe { CStr::from_ptr(json) }
            .to_str()
            .map_err(|error| error.to_string())?;
        let parsed: serde_json::Value =
            serde_json::from_str(json).map_err(|error| error.to_string())?;
        let value = value_from_json(parsed)?;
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
            set_error(error_out, "panic while updating Ame JSON binding");
            0
        }
    }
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

/// Read a floating-point state. Returns 1 when found with the requested type,
/// 0 for an unknown state or mismatched type, and -1 for invalid pointers/UTF-8.
///
/// # Safety
/// `runtime` must be null or point to a live handle; freeing the handle
/// must not race with calls. `name` must be null or a
/// readable NUL-terminated UTF-8 string. `output` must be null or writable for
/// one `f64`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn ame_runtime_get_float(
    runtime: *const FfiRuntime,
    name: *const c_char,
    output: *mut f64,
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
            Some(super::Value::Float(value)) => {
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn get_float_reads_value_and_rejects_invalid_args() {
        let source = CString::new(
            r#"
app FloatProbe {
  window { title: "Float" size: 320, 200 min_size: 240, 160 }
  bind gain: Float = 1.5;
  bind count: Int = 3;
  view { Text("{gain}") }
}
"#,
        )
        .unwrap();
        let gain_name = CString::new("gain").unwrap();
        let count_name = CString::new("count").unwrap();
        let missing_name = CString::new("missing").unwrap();
        let mut err: *mut c_char = ptr::null_mut();
        let mut out = 0.0_f64;

        unsafe {
            assert_eq!(
                ame_runtime_get_float(ptr::null(), gain_name.as_ptr(), &mut out),
                -1
            );
            let runtime = ame_runtime_new(source.as_ptr(), &mut err);
            assert!(!runtime.is_null(), "expected runtime to compile");
            assert!(err.is_null());

            assert_eq!(ame_runtime_get_float(runtime, ptr::null(), &mut out), -1);
            assert_eq!(
                ame_runtime_get_float(runtime, gain_name.as_ptr(), ptr::null_mut()),
                -1
            );
            assert_eq!(
                ame_runtime_get_float(runtime, gain_name.as_ptr(), &mut out),
                1
            );
            assert!((out - 1.5).abs() < f64::EPSILON);

            assert_eq!(
                ame_runtime_get_float(runtime, count_name.as_ptr(), &mut out),
                0
            );
            assert_eq!(
                ame_runtime_get_float(runtime, missing_name.as_ptr(), &mut out),
                0
            );

            assert_eq!(
                ame_runtime_set_float(runtime, gain_name.as_ptr(), -2.25, &mut err),
                1
            );
            assert!(err.is_null());
            assert_eq!(
                ame_runtime_get_float(runtime, gain_name.as_ptr(), &mut out),
                1
            );
            assert!((out - (-2.25)).abs() < f64::EPSILON);

            ame_runtime_free(runtime);
        }
    }

    #[test]
    fn theme_edition_and_typed_bindings_guard_null_ptrs() {
        let source = CString::new(
            r#"
app AbiProbe {
  theme light;
  window { title: "Probe" size: 320, 200 min_size: 240, 160 }
  bind count: Int = 1;
  bind gain: Float = 2.0;
  bind enabled: Bool = false;
  bind label: String = "init";
  view { Text("{label}") }
}
"#,
        )
        .unwrap();
        let count_name = CString::new("count").unwrap();
        let gain_name = CString::new("gain").unwrap();
        let enabled_name = CString::new("enabled").unwrap();
        let label_name = CString::new("label").unwrap();
        let new_label = CString::new("updated").unwrap();
        let mut err: *mut c_char = ptr::null_mut();

        unsafe {
            // Null safety
            ame_runtime_free(ptr::null_mut());
            ame_string_free(ptr::null_mut());
            assert_eq!(ame_runtime_theme(ptr::null()), -1);
            assert!(ame_runtime_view_json_with_error(ptr::null_mut(), &mut err).is_null());
            assert!(!err.is_null());

            // Error slot reuse: invalid edition overwrites previous error safely
            assert!(ame_runtime_new_with_edition(source.as_ptr(), 9999, &mut err).is_null());
            assert!(!err.is_null());

            // Valid compile with legacy edition clears error slot
            let runtime = ame_runtime_new_with_edition(source.as_ptr(), 0, &mut err);
            assert!(!runtime.is_null());
            assert!(err.is_null());

            // Theme get/set and invalid theme rejection
            assert_eq!(ame_runtime_theme(runtime), 0);
            assert_eq!(ame_runtime_set_theme(runtime, 1, &mut err), 1);
            assert!(err.is_null());
            assert_eq!(ame_runtime_theme(runtime), 1);
            assert_eq!(ame_runtime_set_theme(runtime, 7, &mut err), 0);
            assert!(!err.is_null());
            ame_string_free(err);
            err = ptr::null_mut();

            // Int round-trip & mismatch
            let mut iv = 0_i64;
            assert_eq!(
                ame_runtime_get_int(runtime, count_name.as_ptr(), &mut iv),
                1
            );
            assert_eq!(iv, 1);
            assert_eq!(
                ame_runtime_get_int(runtime, label_name.as_ptr(), &mut iv),
                0
            );
            assert_eq!(
                ame_runtime_set_int(runtime, count_name.as_ptr(), 42, &mut err),
                1
            );
            assert_eq!(
                ame_runtime_get_int(runtime, count_name.as_ptr(), &mut iv),
                1
            );
            assert_eq!(iv, 42);

            // Float rejects non-finite values
            assert_eq!(
                ame_runtime_set_float(runtime, gain_name.as_ptr(), f64::NAN, &mut err),
                0
            );
            assert!(!err.is_null());
            assert_eq!(
                ame_runtime_set_float(runtime, gain_name.as_ptr(), f64::INFINITY, &mut err),
                0
            );
            assert!(!err.is_null());
            ame_string_free(err);
            err = ptr::null_mut();

            // Bool round-trip
            let mut bv = -1_i32;
            assert_eq!(
                ame_runtime_get_bool(runtime, enabled_name.as_ptr(), &mut bv),
                1
            );
            assert_eq!(bv, 0);
            assert_eq!(
                ame_runtime_set_bool(runtime, enabled_name.as_ptr(), 1, &mut err),
                1
            );
            assert_eq!(
                ame_runtime_get_bool(runtime, enabled_name.as_ptr(), &mut bv),
                1
            );
            assert_eq!(bv, 1);

            // String round-trip & mismatch
            assert!(ame_runtime_get_string(runtime, count_name.as_ptr()).is_null());
            let s0 = ame_runtime_get_string(runtime, label_name.as_ptr());
            assert!(!s0.is_null());
            assert_eq!(CStr::from_ptr(s0).to_str().unwrap(), "init");
            ame_string_free(s0);
            assert_eq!(
                ame_runtime_set_string(runtime, label_name.as_ptr(), new_label.as_ptr(), &mut err),
                1
            );
            let s1 = ame_runtime_get_string(runtime, label_name.as_ptr());
            assert!(!s1.is_null());
            assert_eq!(CStr::from_ptr(s1).to_str().unwrap(), "updated");
            ame_string_free(s1);

            ame_runtime_free(runtime);
        }
    }

    #[test]
    fn events_actions_and_binding_json_round_trip() {
        let source = CString::new(
            r#"
app EventsProbe {
  window { title: "Events" size: 400, 300 min_size: 200, 150 }
  record Item { id: Int; label: String; }
  bind items: List<Item> = [];
  action ping;
  action query_changed;
  action archived_changed;
  action volume_changed;
  view { Text("Events") }
}
"#,
        )
        .unwrap();
        let ping = CString::new("ping").unwrap();
        let missing = CString::new("missing").unwrap();
        let query_changed = CString::new("query_changed").unwrap();
        let query_val = CString::new("東京").unwrap();
        let archived_changed = CString::new("archived_changed").unwrap();
        let volume_changed = CString::new("volume_changed").unwrap();
        let items_name = CString::new("items").unwrap();
        let items_ok = CString::new(r#"[{"id":1,"label":"Alpha"}]"#).unwrap();
        let items_bad_json = CString::new("{invalid").unwrap();
        let items_bad_type = CString::new(r#"[{"id":"nope","label":"Bad"}]"#).unwrap();
        let mut err: *mut c_char = ptr::null_mut();

        unsafe {
            assert!(ame_runtime_app_name(ptr::null()).is_null());
            assert!(ame_runtime_window_json(ptr::null()).is_null());

            let runtime = ame_runtime_new(source.as_ptr(), &mut err);
            assert!(!runtime.is_null() && err.is_null());

            let name = ame_runtime_app_name(runtime);
            assert!(!name.is_null());
            assert_eq!(CStr::from_ptr(name).to_str().unwrap(), "EventsProbe");
            ame_string_free(name);

            let win = ame_runtime_window_json(runtime);
            assert!(!win.is_null());
            assert!(CStr::from_ptr(win).to_str().unwrap().contains("Events"));
            ame_string_free(win);

            // Invoke declared action and poll it
            assert_eq!(ame_runtime_invoke(runtime, ping.as_ptr(), &mut err), 1);
            assert!(err.is_null());
            let act = ame_runtime_next_action(runtime);
            assert!(!act.is_null());
            assert_eq!(CStr::from_ptr(act).to_str().unwrap(), "ping");
            ame_string_free(act);
            assert!(ame_runtime_next_action(runtime).is_null());

            // Unknown action rejected
            assert_eq!(ame_runtime_invoke(runtime, missing.as_ptr(), &mut err), 0);
            assert!(!err.is_null());
            ame_string_free(err);
            err = ptr::null_mut();

            // Text change event
            assert_eq!(
                ame_runtime_emit_text_change(
                    runtime,
                    query_changed.as_ptr(),
                    query_val.as_ptr(),
                    &mut err
                ),
                1
            );
            let ev1 = ame_runtime_next_event_json(runtime);
            assert!(!ev1.is_null());
            let ev1_str = CStr::from_ptr(ev1).to_str().unwrap();
            assert!(ev1_str.contains("query_changed") && ev1_str.contains("東京"));
            ame_string_free(ev1);

            // Checkbox change: invalid value rejected, valid 1 accepted
            assert_eq!(
                ame_runtime_emit_checkbox_change(runtime, archived_changed.as_ptr(), 2, &mut err),
                0
            );
            assert!(!err.is_null());
            assert_eq!(
                ame_runtime_emit_checkbox_change(runtime, archived_changed.as_ptr(), 1, &mut err),
                1
            );
            let ev2 = ame_runtime_next_event_json(runtime);
            assert!(!ev2.is_null());
            assert!(CStr::from_ptr(ev2).to_str().unwrap().contains("true"));
            ame_string_free(ev2);

            // Number change: NaN rejected, finite accepted
            assert_eq!(
                ame_runtime_emit_number_change(
                    runtime,
                    volume_changed.as_ptr(),
                    f64::NAN,
                    &mut err
                ),
                0
            );
            assert!(!err.is_null());
            assert_eq!(
                ame_runtime_emit_number_change(runtime, volume_changed.as_ptr(), 0.75, &mut err),
                1
            );
            let ev3 = ame_runtime_next_event_json(runtime);
            assert!(!ev3.is_null());
            assert!(CStr::from_ptr(ev3).to_str().unwrap().contains("0.75"));
            ame_string_free(ev3);

            // JSON binding: valid accepted, syntax error and type mismatch rejected
            assert_eq!(
                ame_runtime_set_binding_json(
                    runtime,
                    items_name.as_ptr(),
                    items_ok.as_ptr(),
                    &mut err
                ),
                1
            );
            assert!(err.is_null());
            assert_eq!(
                ame_runtime_set_binding_json(
                    runtime,
                    items_name.as_ptr(),
                    items_bad_json.as_ptr(),
                    &mut err
                ),
                0
            );
            assert!(!err.is_null());
            assert_eq!(
                ame_runtime_set_binding_json(
                    runtime,
                    items_name.as_ptr(),
                    items_bad_type.as_ptr(),
                    &mut err
                ),
                0
            );
            assert!(!err.is_null());
            ame_string_free(err);

            ame_runtime_free(runtime);
        }
    }

    #[test]
    fn runtime_abi_rejects_null_and_invalid_inputs() {
        let source = CString::new(
            r#"
app Edition2026Probe {
  window { title: "E2026" size: 320, 200 min_size: 200, 150 }
  bind note: String? = null;
  action tab_selected;
  view { Text("ok") }
}
"#,
        )
        .unwrap();
        let tab_selected = CString::new("tab_selected").unwrap();
        let tab_value = CString::new("settings").unwrap();
        let note_name = CString::new("note").unwrap();
        let note_str = CString::new(r#""hello""#).unwrap();
        let note_null = CString::new("null").unwrap();
        let mut err: *mut c_char = ptr::null_mut();

        unsafe {
            assert_eq!(ame_ui_abi_version(), 2);

            // Null-pointer safety matrix across action/event/json/polling entrypoints
            assert_eq!(
                ame_runtime_invoke(ptr::null_mut(), tab_selected.as_ptr(), &mut err),
                0
            );
            assert!(!err.is_null());
            assert_eq!(
                ame_runtime_emit_text_change(
                    ptr::null_mut(),
                    tab_selected.as_ptr(),
                    tab_value.as_ptr(),
                    &mut err
                ),
                0
            );
            assert_eq!(
                ame_runtime_emit_checkbox_change(
                    ptr::null_mut(),
                    tab_selected.as_ptr(),
                    1,
                    &mut err
                ),
                0
            );
            assert_eq!(
                ame_runtime_emit_number_change(
                    ptr::null_mut(),
                    tab_selected.as_ptr(),
                    1.0,
                    &mut err
                ),
                0
            );
            assert_eq!(
                ame_runtime_set_binding_json(
                    ptr::null_mut(),
                    note_name.as_ptr(),
                    note_str.as_ptr(),
                    &mut err
                ),
                0
            );
            assert!(ame_runtime_next_action(ptr::null_mut()).is_null());
            assert!(ame_runtime_next_event_json(ptr::null_mut()).is_null());
            assert!(ame_runtime_view_json(ptr::null_mut()).is_null());
            ame_string_free(err);
            err = ptr::null_mut();

            // Edition 2026 compilation
            let runtime = ame_runtime_new_with_edition(source.as_ptr(), 2026, &mut err);
            assert!(
                !runtime.is_null(),
                "expected edition 2026 runtime to compile"
            );
            assert!(err.is_null());

            // emit_string_action alias
            assert_eq!(
                ame_runtime_emit_string_action(
                    runtime,
                    tab_selected.as_ptr(),
                    tab_value.as_ptr(),
                    &mut err
                ),
                1
            );
            let ev = ame_runtime_next_event_json(runtime);
            assert!(!ev.is_null());
            let ev_str = CStr::from_ptr(ev).to_str().unwrap();
            assert!(ev_str.contains("tab_selected") && ev_str.contains("settings"));
            ame_string_free(ev);

            // Optional<String> binding updated to string then back to null via JSON
            assert_eq!(
                ame_runtime_set_binding_json(
                    runtime,
                    note_name.as_ptr(),
                    note_str.as_ptr(),
                    &mut err
                ),
                1
            );
            let s = ame_runtime_get_string(runtime, note_name.as_ptr());
            assert!(!s.is_null());
            assert_eq!(CStr::from_ptr(s).to_str().unwrap(), "hello");
            ame_string_free(s);

            assert_eq!(
                ame_runtime_set_binding_json(
                    runtime,
                    note_name.as_ptr(),
                    note_null.as_ptr(),
                    &mut err
                ),
                1
            );
            assert!(ame_runtime_get_string(runtime, note_name.as_ptr()).is_null());

            ame_runtime_free(runtime);
        }
    }
}
