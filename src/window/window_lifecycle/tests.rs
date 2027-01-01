use super::*;
use crate::notification::ToastTone;

/// PIN 1: each action maps to a distinct typed event with payload intact;
/// collapsing variants or dropping `action_id`/`target` fails here.
#[test]
fn notification_action_maps_to_distinct_typed_event() {
    let cases = vec![
        (
            NotificationAction::retry("upload-7"),
            TypedEvent::NotificationRetry {
                action_id: "upload-7".into(),
            },
        ),
        (
            NotificationAction::cancel("upload-7"),
            TypedEvent::NotificationCancel {
                action_id: "upload-7".into(),
            },
        ),
        (
            NotificationAction::open("settings/theme"),
            TypedEvent::NotificationOpened {
                target: "settings/theme".into(),
            },
        ),
        (
            NotificationAction::Dismiss,
            TypedEvent::NotificationDismissed,
        ),
        (
            NotificationAction::Custom {
                name: "snooze".into(),
            },
            TypedEvent::Custom {
                name: "snooze".into(),
            },
        ),
    ];

    for (action, expected) in cases {
        assert_eq!(TypedEvent::from(action.clone()), expected, "{action:?}");
        assert_eq!(action.to_typed_event(), expected, "{action:?}");
    }

    // Same id, different action kind must not collapse.
    assert_ne!(
        NotificationAction::retry("a").to_typed_event(),
        NotificationAction::cancel("a").to_typed_event()
    );
    // The typed event really reaches the delivery result.
    let delivery = NotificationPermission::Granted.deliver(NotificationRequest::new(
        "Sync",
        "Done",
        NotificationAction::retry("upload-7"),
    ));
    assert_eq!(
        delivery.event,
        TypedEvent::NotificationRetry {
            action_id: "upload-7".into()
        }
    );
}

/// PIN 2 (completion condition): denial routes to a safe in-app fallback
/// without panic or dropped state. The typed event and every fallback field
/// match the granted intent, and the original request is untouched.
#[test]
fn permission_denial_yields_safe_fallback_without_losing_state() {
    let request = NotificationRequest::new(
        "Upload failed",
        "Tap to retry",
        NotificationAction::retry("upload-7"),
    )
    .with_tone(ToastTone::Warning);
    let original = request.clone();

    let granted = NotificationPermission::Granted.deliver(request.clone());
    assert_eq!(granted.route, DeliveryRoute::Os);
    assert!(granted.in_app_notice().is_none());
    assert!(!granted.is_in_app_fallback());

    let denied = NotificationPermission::Denied.deliver(request.clone());
    // The typed action survives denial unchanged — this is the core
    // "no dropped state" assertion.
    assert_eq!(denied.event, granted.event);
    assert!(denied.is_in_app_fallback());
    let notice = denied
        .in_app_notice()
        .expect("denial must fall back in-app");
    assert_eq!(notice.title, "Upload failed");
    assert_eq!(notice.body, "Tap to retry");
    assert_eq!(notice.tone, ToastTone::Warning);
    assert_eq!(notice.action, NotificationAction::retry("upload-7"));
    assert_eq!(notice.reason, FallbackReason::PermissionDenied);
    assert_eq!(notice.message(), "Upload failed: Tap to retry");

    // `fallback()` produces the exact same safe notice and is callable
    // directly (no panic on either permission value).
    assert_eq!(&NotificationPermission::Denied.fallback(&request), notice);
    assert_eq!(
        NotificationPermission::Denied
            .fallback_with(&request, FallbackReason::Unsupported)
            .reason,
        FallbackReason::Unsupported
    );
    let _ = NotificationPermission::Granted.fallback(&request);

    // Delivering never mutates the request.
    assert_eq!(request, original);
}

/// PIN 3: closing a parent re-parents surviving children and moves focus;
/// ids are never reused and closing an unknown id is a harmless no-op.
#[test]
fn window_close_reparents_children_moves_focus_and_never_reuses_ids() {
    let mut manager = WindowManager::new();
    let root = manager.create(None).unwrap();
    let child = manager.create(Some(root)).unwrap();
    let grandchild = manager.create(Some(child)).unwrap();
    assert_eq!((root.get(), child.get(), grandchild.get()), (1, 2, 3));
    assert!(manager.get(child).unwrap().is_child_of(root));
    assert_eq!(manager.children_of(child), vec![grandchild]);

    manager.focus(child).unwrap();
    assert_eq!(manager.focused(), Some(child));

    let report = manager.close(child).unwrap();
    assert_eq!(report.reparented, vec![grandchild]);
    assert!(report.focus_moved);
    assert!(!manager.contains(child));
    assert!(manager.get(grandchild).unwrap().is_child_of(root));
    assert_eq!(
        manager.focused(),
        Some(root),
        "focus moves to the surviving parent"
    );
    assert_eq!(manager.len(), 2);

    // Id is not recycled, and an unknown close changes nothing.
    let fresh = manager.create(None).unwrap();
    assert_ne!(fresh, child);
    assert_eq!(fresh.get(), 4);
    assert!(manager.close(child).is_none());
    assert_eq!(manager.len(), 3);
    assert!(manager.focus(child).is_err());
    assert_eq!(manager.focused(), Some(root));
}

/// PIN 4: reparent rejects self/cycle/unknown without mutation; re-applying
/// the current parent is a successful no-op.
#[test]
fn reparent_rejects_cycles_and_unknown_without_mutation() {
    let mut manager = WindowManager::new();
    let a = manager.create(None).unwrap();
    let b = manager.create(Some(a)).unwrap();
    let c = manager.create(Some(b)).unwrap();
    let before = manager.clone();

    assert_eq!(manager.reparent(a, Some(a)), Err(WindowError::Cycle));
    assert_eq!(manager.reparent(a, Some(c)), Err(WindowError::Cycle));
    assert_eq!(
        manager.reparent(b, Some(WindowId(999))),
        Err(WindowError::UnknownParent)
    );
    assert_eq!(
        manager.reparent(WindowId(999), None),
        Err(WindowError::UnknownWindow)
    );
    assert_eq!(manager.windows, before.windows);

    // Moving c to a is legal; re-applying it is a no-op.
    assert_eq!(manager.reparent(c, Some(a)), Ok(()));
    assert!(manager.get(c).unwrap().is_child_of(a));
    assert_eq!(manager.reparent(c, Some(a)), Ok(()));
    assert!(manager.get(c).unwrap().is_child_of(a));
    assert_eq!(manager.reparent(c, None), Ok(()));
    assert!(manager.get(c).unwrap().is_root());
}

/// PIN 5: tray sync is exact/idempotent and detects changes in every field
/// (icon, tooltip, visibility, menu label/enabled/order).
#[test]
fn tray_sync_is_exact_idempotent_and_detects_every_field() {
    let base = TrayState::new("icon-idle", "Ready").with_items(vec![
        TrayMenuItem::new("open", "Open"),
        TrayMenuItem::new("quit", "Quit"),
    ]);
    let mut current = base.clone();
    assert!(!TrayState::sync(&mut current, &base));

    let mut desired = base.clone();
    desired.icon = "icon-busy".into();
    assert!(TrayState::sync(&mut current, &desired));
    assert_eq!(current, desired);
    assert!(!TrayState::sync(&mut current, &desired));

    desired.tooltip = "Stopped".into();
    assert!(TrayState::sync(&mut current, &desired));
    desired = desired.hidden();
    assert!(TrayState::sync(&mut current, &desired));
    desired.items[1] = TrayMenuItem::new("quit", "Quit app");
    assert!(TrayState::sync(&mut current, &desired));
    desired.items[1].enabled = false;
    assert!(TrayState::sync(&mut current, &desired));
    desired.items.reverse();
    assert!(TrayState::sync(&mut current, &desired));
    assert_eq!(current, desired);
    assert!(!TrayState::sync(&mut current, &desired));
}

/// PIN 6: tray derives from windows; closing the last one updates menu/tooltip.
#[test]
fn tray_state_tracks_window_lifecycle() {
    let mut manager = WindowManager::new();
    let window = manager.create(None).unwrap();
    manager.focus(window).unwrap();
    let desired = TrayState::from_windows(&manager, "ame");
    assert_eq!(desired.items.len(), 1);
    assert_eq!(desired.items[0].id, "window-1");
    assert_eq!(desired.tooltip, "ame — Window 1");

    let mut mirror = TrayState::new("ame", "boot");
    assert!(TrayState::sync(&mut mirror, &desired));
    assert!(!TrayState::sync(
        &mut mirror,
        &TrayState::from_windows(&manager, "ame")
    ));

    manager.close(window).unwrap();
    let empty = TrayState::from_windows(&manager, "ame");
    assert_eq!(empty.items.len(), 1);
    assert!(!empty.items[0].enabled);
    assert_eq!(empty.tooltip, "ame");
    assert!(TrayState::sync(&mut mirror, &empty));
    assert_eq!(mirror, empty);
}
