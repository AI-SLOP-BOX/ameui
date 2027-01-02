use super::*;

#[test]
fn osascript_dialog_result_requires_exact_button_value() {
    assert!(osascript_dialog_confirmed("button returned:OK\n"));
    assert!(osascript_dialog_confirmed("button returned:Yes"));
    assert!(osascript_dialog_confirmed("button returned:ok\r\n"));
    assert!(!osascript_dialog_confirmed("button returned:OKAY"));
    assert!(!osascript_dialog_confirmed("button returned:Cancel"));
    assert!(!osascript_dialog_confirmed(
        "button returned:No, gave up:false"
    ));
    assert!(!osascript_dialog_confirmed("not OK"));
    assert!(!osascript_dialog_confirmed(""));
}

#[test]
fn desktop_platforms_maintain_consistent_primary_modifier_and_font_defaults() {
    let mac = KeyModifiers {
        super_key: true,
        ..Default::default()
    };
    let win_lin = KeyModifiers {
        control: true,
        ..Default::default()
    };
    assert!(DesktopPlatform::MacOs.is_primary_modifier(mac));
    assert!(!DesktopPlatform::MacOs.is_primary_modifier(win_lin));
    for p in [DesktopPlatform::Windows, DesktopPlatform::Linux] {
        assert!(p.is_primary_modifier(win_lin));
        assert!(!p.is_primary_modifier(mac));
        assert!(p.is_word_modifier(win_lin));
    }
    assert!(!crate::widgets::DEFAULT_UI_FONT_FAMILY.is_empty());
}

#[test]
fn safe_area_insets_override_and_host_combination() {
    let _guard = crate::platform::INSET_TEST_MUTEX
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    safe_area_test_hooks::set_safe_area_insets(Some(crate::view::EdgeInsets {
        top: 44,
        right: 0,
        bottom: 34,
        left: 0,
    }));
    let safe = safe_area_insets();
    assert_eq!(safe.top, 44);
    assert_eq!(safe.bottom, 34);
    let combined = combine_viewport_insets(
        crate::view::EdgeInsets {
            top: 8,
            right: 12,
            bottom: 8,
            left: 12,
        },
        safe,
    );
    assert_eq!(
        combined,
        crate::view::EdgeInsets {
            top: 52,
            right: 12,
            bottom: 42,
            left: 12,
        }
    );
    safe_area_test_hooks::set_safe_area_insets(None);
}

#[test]
fn mobile_safe_area_math_scales_and_clamps_android_and_ios() {
    // Android xxhdpi (480 dpi -> 3.0x): 120px top bar = 40dp, 96px nav bar = 32dp
    let android =
        android_safe_area_from_content_rect(0, 120, 1080, 2304, 1080, 2400, Some(480))
            .expect("valid window dimensions");
    assert_eq!(
        android,
        crate::view::EdgeInsets {
            top: 40,
            right: 0,
            bottom: 32,
            left: 0,
        }
    );
    assert!(android_safe_area_from_content_rect(0, 0, 0, 0, 0, 100, None).is_none());
    // An uninitialized empty content rect must not collapse the viewport.
    assert!(android_safe_area_from_content_rect(0, 0, 0, 0, 1080, 2400, None).is_none());
    assert!(android_safe_area_from_content_rect(0, 0, 1080, 0, 1080, 2400, None).is_none());
    // Out-of-window content rect edges clamp to the window bounds.
    let clamped = android_safe_area_from_content_rect(-20, -10, 1200, 2600, 1080, 2400, None)
        .expect("edges clamp to window");
    assert_eq!(clamped, crate::view::EdgeInsets::default());

    // UIKit safeAreaInsets are already in logical points across 1x/2x/3x.
    for scale in [1.0, 2.0, 3.0, 0.0, f64::NAN] {
        let ios = ios_safe_area_from_points(47.0, 0.0, 34.0, -4.0, scale);
        assert_eq!(
            ios,
            crate::view::EdgeInsets {
                top: 47,
                right: 0,
                bottom: 34,
                left: 0,
            },
            "scale={scale}"
        );
    }
}

#[test]
fn keyboard_inset_height_and_effective_bottom_inset() {
    let _guard = crate::platform::INSET_TEST_MUTEX
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    clear_keyboard_inset_height();
    assert_eq!(keyboard_inset_height(), 0);
    set_keyboard_inset_height(312);
    assert_eq!(keyboard_inset_height(), 312);
    assert_eq!(
        crate::platform::soft_keyboard_inset().height,
        312,
        "legacy height setter must feed the shared soft-keyboard inset"
    );
    assert_eq!(effective_bottom_inset(34, 312), 312);
    assert_eq!(effective_bottom_inset(34, 0), 34);
    clear_keyboard_inset_height();
    assert_eq!(keyboard_inset_height(), 0);
}

#[test]
fn compose_viewport_insets_merges_keyboard_without_double_counting_safe_bottom() {
    let host = crate::view::EdgeInsets {
        top: 8,
        right: 12,
        bottom: 6,
        left: 12,
    };
    let safe = crate::view::EdgeInsets {
        top: 44,
        right: 0,
        bottom: 34,
        left: 0,
    };
    // Hidden keyboard keeps the safe-area bottom.
    assert_eq!(
        compose_viewport_insets(host, safe, 0),
        crate::view::EdgeInsets {
            top: 52,
            right: 12,
            bottom: 40,
            left: 12,
        }
    );
    // A keyboard shorter than the home indicator does not shrink it.
    assert_eq!(compose_viewport_insets(host, safe, 20).bottom, 40);
    // A taller keyboard replaces the safe bottom (host bottom still adds).
    assert_eq!(
        compose_viewport_insets(host, safe, 320),
        crate::view::EdgeInsets {
            top: 52,
            right: 12,
            bottom: 326,
            left: 12,
        }
    );
}

#[test]
fn runtime_viewport_insets_use_window_override_and_soft_keyboard() {
    let _guard = crate::platform::INSET_TEST_MUTEX
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let id = 9_133_777;
    let _ = clear_window_safe_area_insets(id);
    set_window_safe_area_insets(
        id,
        crate::view::EdgeInsets {
            top: 20,
            right: 4,
            bottom: 10,
            left: 4,
        },
    );
    crate::platform::set_soft_keyboard_inset(crate::platform::SoftKeyboardInset::new(150, 0));
    let host = crate::view::EdgeInsets {
        top: 2,
        right: 0,
        bottom: 3,
        left: 0,
    };
    assert_eq!(
        runtime_viewport_insets_for_window(id, host),
        crate::view::EdgeInsets {
            top: 22,
            right: 4,
            bottom: 153,
            left: 4,
        }
    );
    crate::platform::clear_soft_keyboard_inset();
    let _ = clear_window_safe_area_insets(id);
    // Override cleared: falls back to the global safe area (0 in this
    // headless test), so only the host bottom remains.
    assert_eq!(runtime_viewport_insets_for_window(id, host).bottom, 3);
}

#[test]
fn inset_changes_wake_registered_runtime_listener() {
    let _guard = crate::platform::INSET_TEST_MUTEX
        .lock()
        .unwrap_or_else(|e| e.into_inner());
    let wakes = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
    let sink = std::sync::Arc::clone(&wakes);
    set_viewport_inset_wake_listener(Some(std::sync::Arc::new(move || {
        sink.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    })));
    let id = 9_133_778;
    set_window_safe_area_insets(
        id,
        crate::view::EdgeInsets {
            top: 1,
            ..Default::default()
        },
    );
    let after_safe = wakes.load(std::sync::atomic::Ordering::SeqCst);
    assert!(after_safe >= 1, "safe-area change must wake the runtime");
    crate::platform::set_soft_keyboard_inset(crate::platform::SoftKeyboardInset::new(120, 0));
    let after_keyboard = wakes.load(std::sync::atomic::Ordering::SeqCst);
    assert!(
        after_keyboard > after_safe,
        "keyboard change must wake the runtime"
    );
    crate::platform::clear_soft_keyboard_inset();
    let _ = clear_window_safe_area_insets(id);
    set_viewport_inset_wake_listener(None);
}

#[test]
fn macos_safe_area_points_clamp_and_ignore_non_finite() {
    assert_eq!(
        macos_safe_area_from_points(32.0, 0.0, 0.0, 0.0),
        crate::view::EdgeInsets {
            top: 32,
            right: 0,
            bottom: 0,
            left: 0,
        }
    );
    assert_eq!(
        macos_safe_area_from_points(f64::NAN, -4.0, f64::INFINITY, 2.2),
        crate::view::EdgeInsets {
            top: 0,
            right: 0,
            bottom: 0,
            left: 3,
        }
    );
}
