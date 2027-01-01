use super::*;
use std::sync::{Arc, Mutex};

#[test]
fn host_graph_modal_blocks_primary_and_cascade_closes() {
    let sent = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&sent);
    let manager = WindowManager::new(move |cmd| {
        sink.lock().unwrap().push(cmd);
        true
    });

    let mut host = MultiWindowHost::new();
    host.set_manager(manager.clone());
    let primary_winit = WindowId::from(1u64);
    host.register_primary(primary_winit);
    assert!(manager.is_open(PRIMARY_WINDOW_KEY));
    assert_eq!(
        manager.focused_window_key().as_deref(),
        Some(PRIMARY_WINDOW_KEY)
    );

    let modal_winit = WindowId::from(2u64);
    let modal_id = host
        .record_secondary_in_graph(
            "settings".to_owned(),
            Some(PRIMARY_WINDOW_KEY),
            WindowKind::Modal,
            modal_winit,
        )
        .expect("modal child creation");
    assert!(host.graph.is_blocked(host.primary_graph_id.unwrap()));
    assert!(host.key_is_blocked(PRIMARY_WINDOW_KEY));
    assert!(!host.key_is_blocked("settings"));
    assert_eq!(host.graph.focused(), Some(modal_id));
    assert_eq!(manager.focused_window_key().as_deref(), Some("settings"));
    assert_eq!(
        manager.open_window_keys(),
        vec![PRIMARY_WINDOW_KEY.to_owned(), "settings".to_owned()]
    );

    let popup_winit = WindowId::from(3u64);
    host.record_secondary_in_graph(
        "settings_popup".to_owned(),
        Some("settings"),
        WindowKind::Popup,
        popup_winit,
    )
    .expect("popup child creation");

    // Focusing the blocked primary window must leave focus on the modal.
    host.handle_focus_changed(primary_winit, true, None);
    assert_eq!(host.graph.focused(), Some(modal_id));
    assert_eq!(manager.focused_window_key().as_deref(), Some("settings"));

    // Closing the modal cascades to its popup child and restores primary focus.
    host.close_by_key("settings", None);
    assert_eq!(
        manager.open_window_keys(),
        vec![PRIMARY_WINDOW_KEY.to_owned()]
    );
    assert_eq!(
        manager.focused_window_key().as_deref(),
        Some(PRIMARY_WINDOW_KEY)
    );
}

#[test]
fn cross_window_registration_tracks_primary_secondary_and_teardown() {
    let mut host = MultiWindowHost::new();
    let primary = WindowId::from(21u64);
    let secondary = WindowId::from(22u64);
    host.register_primary(primary);
    let text = vec![crate::cross_window_dnd::PayloadType::text()];
    host.register_cross_window_window_for_id(
        primary,
        text.clone(),
        Some(crate::cross_window_dnd::WindowGeometry::new(
            0.0, 0.0, 300.0, 200.0,
        )),
    );
    host.register_cross_window_window_for_id(
        secondary,
        text.clone(),
        Some(crate::cross_window_dnd::WindowGeometry::new(
            400.0, 0.0, 300.0, 200.0,
        )),
    );
    assert_eq!(host.cross_window_dnd().windows().len(), 2);
    let primary_dnd = host.dnd_window_ids[&primary];
    let secondary_dnd = host.dnd_window_ids[&secondary];
    assert_eq!(
        host.cross_window_dnd().window_at(10.0, 10.0),
        Some(primary_dnd)
    );
    assert_eq!(
        host.cross_window_dnd().window_at(410.0, 10.0),
        Some(secondary_dnd)
    );

    host.cross_window_dnd_mut()
        .begin(crate::cross_window_dnd::TypedPayload::text(
            "payload",
            primary_dnd,
        ))
        .expect("registered source starts a drag");
    let update = host
        .cross_window_dnd_mut()
        .pointer_moved(410.0, 10.0)
        .expect("pointer over secondary");
    assert_eq!(update.target, Some(secondary_dnd));
    assert!(update.accepted);

    host.refresh_cross_window_bounds_for_id(
        secondary,
        Some(crate::cross_window_dnd::WindowGeometry::new(
            800.0, 0.0, 300.0, 200.0,
        )),
    );
    assert_eq!(host.cross_window_dnd().window_at(410.0, 10.0), None);
    assert_eq!(
        host.cross_window_dnd().window_at(10.0, 10.0),
        Some(primary_dnd)
    );
    assert_eq!(
        host.cross_window_dnd().window_at(810.0, 10.0),
        Some(secondary_dnd)
    );

    host.unregister_cross_window_window_for_id(secondary);
    assert!(host.cross_window_dnd().window(secondary_dnd).is_none());
    assert!(host.dnd_window_ids.get(&secondary).is_none());
    assert!(
        !host.cross_window_dnd().is_active(),
        "removing the hovered target cancels the active drag"
    );
    host.cross_window_dnd_mut()
        .begin(crate::cross_window_dnd::TypedPayload::text(
            "payload",
            primary_dnd,
        ))
        .expect("source re-registers its drag");
    assert!(host.cross_window_dnd().is_active());
    host.unregister_cross_window_window_for_id(primary);
    assert!(!host.cross_window_dnd().is_active());
    assert!(host.cross_window_dnd().windows().is_empty());
}

#[test]
fn clear_all_resets_cross_window_broker_and_registration_ids() {
    let mut host = MultiWindowHost::new();
    let primary = WindowId::from(30u64);
    let secondary = WindowId::from(31u64);
    host.register_primary(primary);
    host.register_cross_window_window_for_id(
        primary,
        vec![crate::cross_window_dnd::PayloadType::text()],
        Some(crate::cross_window_dnd::WindowGeometry::new(
            0.0, 0.0, 100.0, 100.0,
        )),
    );
    host.register_cross_window_window_for_id(
        secondary,
        vec![crate::cross_window_dnd::PayloadType::text()],
        Some(crate::cross_window_dnd::WindowGeometry::new(
            200.0, 0.0, 100.0, 100.0,
        )),
    );
    let primary_dnd = host.dnd_window_ids[&primary];
    host.cross_window_dnd_mut()
        .begin(crate::cross_window_dnd::TypedPayload::text(
            "payload",
            primary_dnd,
        ))
        .unwrap();
    assert!(host.cross_window_dnd().is_active());

    host.clear_all();
    assert!(host.cross_window_dnd().windows().is_empty());
    assert!(!host.cross_window_dnd().is_active());
    assert!(host.dnd_window_ids.is_empty());

    let resumed = WindowId::from(40u64);
    host.register_cross_window_window_for_id(
        resumed,
        vec![crate::cross_window_dnd::PayloadType::text()],
        Some(crate::cross_window_dnd::WindowGeometry::new(
            0.0, 0.0, 100.0, 100.0,
        )),
    );
    assert_eq!(
        host.dnd_window_ids[&resumed],
        crate::cross_window_dnd::WindowId(1),
        "registration ids restart after teardown"
    );
}

#[test]
fn nonactivating_and_popup_secondary_windows_do_not_steal_focus() {
    assert!(should_focus_secondary_on_open(WindowKind::Normal, false));
    assert!(should_focus_secondary_on_open(WindowKind::Modal, false));
    assert!(!should_focus_secondary_on_open(WindowKind::Popup, false));
    assert!(!should_focus_secondary_on_open(WindowKind::Normal, true));
    assert!(!should_focus_secondary_on_open(WindowKind::Modal, true));
}

#[test]
fn clear_all_clears_primary_tracking_and_snapshot() {
    let manager = WindowManager::new(|_| true);
    let mut host = MultiWindowHost::new();
    host.set_manager(manager.clone());
    let primary_winit = WindowId::from(10u64);
    host.register_primary(primary_winit);
    assert!(manager.is_open(PRIMARY_WINDOW_KEY));

    host.clear_all();
    assert!(!manager.is_open(PRIMARY_WINDOW_KEY));
    assert_eq!(manager.focused_window_key(), None);
    assert!(host.primary_graph_id.is_none());
    assert!(host.key_to_graph.is_empty());
    assert!(host.graph_to_key.is_empty());
    assert!(host.winit_to_key.is_empty());
    assert!(WindowManager::native_window(PRIMARY_WINDOW_KEY).is_none());
}
