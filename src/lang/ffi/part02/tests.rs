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

    // SAFETY: test drives exported C ABI entrypoints with valid CString pointers and matching out-params, freeing returned handles within the block.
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

    // SAFETY: test exercises exported C ABI null-pointer guards and string handles created from valid CStrings, freeing them at the end of the block.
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

    // SAFETY: test exercises exported C ABI entrypoints with valid CString pointers and null handles, freeing returned handles within the block.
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
            ame_runtime_emit_number_change(runtime, volume_changed.as_ptr(), f64::NAN, &mut err),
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
            ame_runtime_set_binding_json(runtime, items_name.as_ptr(), items_ok.as_ptr(), &mut err),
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

    // SAFETY: test exercises exported C ABI null-pointer guards and valid CString argument pointers, freeing returned handles within the block.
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
            ame_runtime_emit_checkbox_change(ptr::null_mut(), tab_selected.as_ptr(), 1, &mut err),
            0
        );
        assert_eq!(
            ame_runtime_emit_number_change(ptr::null_mut(), tab_selected.as_ptr(), 1.0, &mut err),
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
            ame_runtime_set_binding_json(runtime, note_name.as_ptr(), note_str.as_ptr(), &mut err),
            1
        );
        let s = ame_runtime_get_string(runtime, note_name.as_ptr());
        assert!(!s.is_null());
        assert_eq!(CStr::from_ptr(s).to_str().unwrap(), "hello");
        ame_string_free(s);

        assert_eq!(
            ame_runtime_set_binding_json(runtime, note_name.as_ptr(), note_null.as_ptr(), &mut err),
            1
        );
        assert!(ame_runtime_get_string(runtime, note_name.as_ptr()).is_null());

        ame_runtime_free(runtime);
    }
}
