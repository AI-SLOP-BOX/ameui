#[cfg(test)]
mod tests {
    use super::super::*;
    use std::sync::Mutex;

    static BACKEND_LOCK: Mutex<()> = Mutex::new(());

    struct Rec {
        sent: Mutex<Vec<String>>,
        cancelled: Mutex<Vec<String>>,
        permission: LocalNotificationPermission,
    }

    impl Rec {
        fn new(permission: LocalNotificationPermission) -> Self {
            Self {
                sent: Mutex::new(Vec::new()),
                cancelled: Mutex::new(Vec::new()),
                permission,
            }
        }
    }

    impl LocalNotificationBackend for Rec {
        fn send(&self, n: &LocalNotification) -> Result<(), String> {
            self.sent.lock().unwrap().push(n.id.clone());
            Ok(())
        }

        fn request_permission(&self) -> LocalNotificationPermission {
            self.permission
        }

        fn permission(&self) -> LocalNotificationPermission {
            self.permission
        }

        fn cancel(&self, id: &str) -> Result<(), String> {
            self.cancelled.lock().unwrap().push(id.to_string());
            Ok(())
        }
    }

    #[test]
    fn validates_and_sends_notification() {
        let b = Rec::new(LocalNotificationPermission::Granted);
        let bad = LocalNotification::new("", "Hi", "");
        assert!(send_local_notification_with(&bad, &b).is_err());
        let ok = LocalNotification {
            channel: Some("downloads".into()),
            ..LocalNotification::new("dl-1", "Done", "Download finished")
        };
        assert!(send_local_notification_with(&ok, &NoopLocalNotificationBackend).is_err());
        send_local_notification_with(&ok, &b).unwrap();
        assert_eq!(b.sent.lock().unwrap().as_slice(), &["dl-1"]);
    }

    #[test]
    fn denies_when_permission_is_denied() {
        let backend = Arc::new(Rec::new(LocalNotificationPermission::Denied));
        let mut manager = LocalNotificationManager::with_backend(backend.clone());
        let error = manager
            .send(LocalNotification::new("n1", "Title", "Body"))
            .unwrap_err();
        assert!(error.contains("denied"));
        assert!(backend.sent.lock().unwrap().is_empty());
        assert!(manager.delivered().is_empty());
        assert_eq!(
            manager.events(),
            &[LocalNotificationEvent::Failed {
                id: "n1".into(),
                reason: "local notification permission was denied".into(),
            }]
        );
    }

    #[test]
    fn requests_permission_transitions_and_delivers() {
        let backend = Arc::new(Rec::new(LocalNotificationPermission::NotDetermined));
        let mut manager = LocalNotificationManager::with_backend(backend.clone());
        assert_eq!(
            manager.permission(),
            LocalNotificationPermission::NotDetermined
        );

        manager.apply_permission_result(LocalNotificationPermission::Granted);
        assert_eq!(manager.permission(), LocalNotificationPermission::Granted);
        assert!(
            !manager
                .send(LocalNotification::new("n1", "Title", "Body"))
                .unwrap()
        );
        assert!(manager.is_delivered("n1"));
        assert_eq!(
            manager.events(),
            &[
                LocalNotificationEvent::PermissionChanged(LocalNotificationPermission::Granted),
                LocalNotificationEvent::Delivered { id: "n1".into() },
            ]
        );
        assert_eq!(
            crate::window_lifecycle::NotificationPermission::from(manager.permission()),
            crate::window_lifecycle::NotificationPermission::Granted
        );
    }

    #[test]
    fn not_determined_requests_permission_and_stops_on_denial() {
        let backend = Arc::new(Rec::new(LocalNotificationPermission::NotDetermined));
        let mut manager = LocalNotificationManager::with_backend(backend);
        assert_eq!(
            manager.request_permission(),
            LocalNotificationPermission::NotDetermined
        );
        assert!(
            manager
                .send(LocalNotification::new("n1", "Title", "Body"))
                .is_err()
        );
        assert!(manager.delivered().is_empty());
    }

    #[test]
    fn replaces_notification_with_same_id() {
        let backend = Arc::new(Rec::new(LocalNotificationPermission::Granted));
        let mut manager = LocalNotificationManager::with_backend(backend.clone());
        assert!(
            !manager
                .send(LocalNotification::new("sync", "Syncing", "1/3"))
                .unwrap()
        );
        assert!(
            manager
                .send(LocalNotification::new("sync", "Syncing", "3/3"))
                .unwrap()
        );
        assert_eq!(manager.delivered().len(), 1);
        assert_eq!(manager.delivered()[0].body, "3/3");
        assert_eq!(
            manager.events().last(),
            Some(&LocalNotificationEvent::Replaced { id: "sync".into() })
        );
        assert_eq!(backend.sent.lock().unwrap().len(), 2);
    }

    #[test]
    fn cancels_and_handles_os_dismiss_callbacks() {
        let backend = Arc::new(Rec::new(LocalNotificationPermission::Granted));
        let mut manager = LocalNotificationManager::with_backend(backend.clone());
        manager
            .send(LocalNotification::new("n1", "Title", "Body"))
            .unwrap();
        assert!(!manager.cancel("missing").unwrap());
        assert!(manager.cancel("n1").unwrap());
        assert!(!manager.is_delivered("n1"));
        assert_eq!(backend.cancelled.lock().unwrap().as_slice(), &["n1"]);

        manager
            .send(LocalNotification::new("n2", "Title", "Body"))
            .unwrap();
        let dismissed = manager
            .handle_dismiss("n2")
            .expect("dismissed notification");
        assert_eq!(dismissed.id, "n2");
        assert!(!manager.is_delivered("n2"));
        assert!(
            manager
                .events()
                .contains(&LocalNotificationEvent::Cancelled { id: "n2".into() })
        );
    }

    #[test]
    fn host_bridge_overrides_default_backend() {
        let _guard = BACKEND_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let backend = Arc::new(Rec::new(LocalNotificationPermission::Granted));
        set_local_notification_backend(backend.clone());
        send_local_notification(&LocalNotification::new("bridge", "Title", "Body")).unwrap();
        assert_eq!(backend.sent.lock().unwrap().as_slice(), &["bridge"]);
        clear_local_notification_backend();
        assert!(matches!(
            default_local_notification_backend().permission(),
            LocalNotificationPermission::NotDetermined | LocalNotificationPermission::Denied
        ));
        assert!(matches!(
            default_local_notification_backend().request_permission(),
            LocalNotificationPermission::NotDetermined | LocalNotificationPermission::Denied
        ));
        #[cfg(any(target_os = "linux", test))]
        {
            remember_linux_notification_id("app-1", 42);
            assert_eq!(linux_notification_id("app-1"), Some(42));
            assert_eq!(forget_linux_notification_id("app-1"), Some(42));
            assert_eq!(linux_notification_id("app-1"), None);
        }
    }

    #[test]
    fn builds_platform_notification_payloads() {
        let notification =
            LocalNotification::new("n1", "Done", "Line1\nLine2").with_channel("downloads");
        assert!(applescript_notification_script(&notification).contains(
            "display notification \"Line1\\nLine2\" with title \"Done\" subtitle \"downloads\""
        ));
        let script = powershell_toast_script(&LocalNotification::new("n1", "It's", "Body"));
        assert!(script.contains("CreateToastNotifier('AmeUI')"));
        assert!(script.contains("It''s"));
        let hostile = powershell_toast_script(&LocalNotification::new(
            "n2",
            "It\u{2019}s\nline",
            "Body\u{2018}",
        ));
        assert!(hostile.contains("It''s line"));
        assert!(!hostile.contains('\u{2019}'));
        assert!(!hostile.contains('\u{2018}'));
        assert!(!hostile.contains('\n'));
        assert_eq!(
            notify_send_args(&LocalNotification::new("n1", "T", "B").with_channel("critical")),
            vec![
                "--print-id",
                "--app-name",
                "AmeUI",
                "--urgency",
                "critical",
                "--",
                "T",
                "B"
            ]
        );
        assert_eq!(
            notify_send_args(&LocalNotification::new("n2", "--title", "-body")),
            vec![
                "--print-id",
                "--app-name",
                "AmeUI",
                "--",
                "--title",
                "-body"
            ]
        );
        assert!(notify_send_args(&notification).contains(&"--category=downloads".to_string()));
    }

    #[test]
    fn builds_interactive_toast_xml_and_history_scripts() {
        let actions = ToastActions {
            buttons: vec![
                ToastButton {
                    id: "reply".into(),
                    label: "Reply <&>".into(),
                    activation_uri: None,
                },
                ToastButton {
                    id: "open".into(),
                    label: "Open".into(),
                    activation_uri: Some("https://example.com".into()),
                },
            ],
            input: Some(ToastInput {
                id: "message".into(),
                placeholder: "Type a reply".into(),
            }),
        };
        let xml = windows_toast_xml("Title & <x>", "Body \"q\"", Some(&actions)).unwrap();
        assert!(xml.contains("<text>Title &amp; &lt;x&gt;</text>"));
        assert!(xml.contains("placeHolderContent=\"Type a reply\""));
        assert!(xml.contains("activationType=\"protocol\""));
        assert!(xml.contains("content=\"Reply &lt;&amp;&gt;\""));

        let bad_id = ToastActions {
            buttons: vec![ToastButton {
                id: "bad id".into(),
                label: "X".into(),
                activation_uri: None,
            }],
            input: None,
        };
        assert!(windows_toast_xml("T", "B", Some(&bad_id)).is_err());
        let dup = ToastActions {
            buttons: vec![
                ToastButton {
                    id: "a".into(),
                    label: "A".into(),
                    activation_uri: None,
                },
                ToastButton {
                    id: "a".into(),
                    label: "B".into(),
                    activation_uri: None,
                },
            ],
            input: None,
        };
        assert!(windows_toast_xml("T", "B", Some(&dup)).is_err());
        assert!(windows_toast_xml("T\n", "B", None).is_err());

        let script = windows_toast_history_script(&ToastHistoryOp::RemoveTag {
            tag: "msg".into(),
            group: "chat".into(),
        })
        .unwrap();
        assert!(script.contains("History.Remove('msg', 'chat')"));
        assert!(
            windows_toast_history_script(&ToastHistoryOp::Clear)
                .unwrap()
                .contains("History.Clear()")
        );
        assert!(
            windows_toast_history_script(&ToastHistoryOp::RemoveGroup {
                group: "a'b".into()
            })
            .is_err()
        );
    }

    #[test]
    fn native_backend_smoke_runs_when_enabled() {
        if std::env::var_os("AMEUI_PLATFORM_SMOKE").is_none() {
            return;
        }
        let notification = LocalNotification::new("ameui-smoke", "AmeUI smoke", "hello");
        let _ = send_local_notification_with(&notification, &NativeLocalNotificationBackend);
    }

    #[test]
    fn native_permission_helpers_map_platform_values() {
        use crate::platform::local_notification::{
            android_notification_channel_id, local_notification_status_from_raw,
        };
        assert_eq!(
            local_notification_status_from_raw(0),
            LocalNotificationPermission::NotDetermined
        );
        assert_eq!(
            local_notification_status_from_raw(1),
            LocalNotificationPermission::Denied
        );
        assert_eq!(
            local_notification_status_from_raw(2),
            LocalNotificationPermission::Granted
        );
        assert_eq!(android_notification_channel_id(None), "default");
        assert_eq!(android_notification_channel_id(Some("  ")), "default");
        assert_eq!(
            android_notification_channel_id(Some("downloads")),
            "downloads"
        );
    }
}
