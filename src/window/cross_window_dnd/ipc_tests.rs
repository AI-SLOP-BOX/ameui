// Tests moved out of ipc.rs so the production file stays
// below the inline-test unwrap/clippy targets tracked by #3157.
use super::*;
use std::time::Instant;

fn expect_pointer(reply: DndIpcReply, target: Option<u64>, accepted: bool) {
    assert_eq!(
        reply,
        DndIpcReply::Pointer { target, accepted },
        "unexpected pointer reply"
    );
}

#[cfg(unix)]
#[test]
fn socket_dir_is_private_and_not_pid_predictable() {
    use std::os::unix::fs::PermissionsExt;
    let server = DndIpcServer::start().expect("broker listens");
    let DndIpcEndpoint::Unix(socket_path) = server.endpoint();
    let dir = socket_path.parent().expect("socket parent");
    let name = dir.file_name().unwrap().to_string_lossy();
    assert!(
        !name.contains(&std::process::id().to_string()),
        "socket dir must not embed the pid: {name}"
    );
    assert_eq!(
        std::fs::symlink_metadata(dir).unwrap().permissions().mode() & 0o777,
        0o700
    );
    let dir_buf = dir.to_path_buf();
    drop(server);
    assert!(!dir_buf.exists(), "socket dir removed on shutdown");
}

fn wait_until(mut condition: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(2);
    while Instant::now() < deadline {
        if condition() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    condition()
}

// Integration test over a real local socket: two window clients register,
// negotiate acceptance, deliver, reject and cancel through the broker.
#[test]
fn two_window_clients_negotiate_deliver_and_cancel_over_real_ipc() {
    let server = DndIpcServer::start().expect("broker listens");
    let mut window_a = DndIpcClient::connect(server.endpoint()).expect("window A connects");
    let mut window_b = DndIpcClient::connect(server.endpoint()).expect("window B connects");

    assert_eq!(
        window_a
            .register(
                1,
                &["text/plain"],
                Some(WindowGeometry::new(0.0, 0.0, 400.0, 300.0))
            )
            .unwrap(),
        DndIpcReply::Ok
    );
    assert_eq!(
        window_b
            .register(
                2,
                &["text/plain"],
                Some(WindowGeometry::new(500.0, 0.0, 400.0, 300.0))
            )
            .unwrap(),
        DndIpcReply::Ok
    );

    let payload = TypedPayload::text("hello", WindowId(1));
    assert_eq!(window_a.begin(&payload).unwrap(), DndIpcReply::Ok);
    // Still over the source window: rejects its own drag.
    expect_pointer(window_a.pointer(100.0, 100.0).unwrap(), Some(1), false);
    // Moved into window B: accept negotiation succeeds.
    expect_pointer(window_a.pointer(550.0, 100.0).unwrap(), Some(2), true);
    assert_eq!(
        window_a.drop_at(550.0, 100.0).unwrap(),
        DndIpcReply::Dropped {
            delivery: Some(IpcDelivery {
                target: 2,
                kind: "text/plain".to_owned(),
                data: "hello".to_owned(),
                source: 1,
            }),
        }
    );
    assert_eq!(
        window_b.request(&DndIpcRequest::Status).unwrap(),
        DndIpcReply::Status {
            active: false,
            target: None,
            accepted: false,
        }
    );

    // Rejecting typed key: accepted=false and drop cancels with no delivery.
    let image = TypedPayload::new(PayloadType::new("image/png"), "bytes", WindowId(1));
    window_a.begin(&image).unwrap();
    expect_pointer(window_a.pointer(550.0, 100.0).unwrap(), Some(2), false);
    assert_eq!(
        window_a.drop_at(550.0, 100.0).unwrap(),
        DndIpcReply::Dropped { delivery: None }
    );

    // Explicit cancel leaves no active drag; unregistering mid-drag cancels.
    window_a.begin(&payload).unwrap();
    expect_pointer(window_a.pointer(550.0, 100.0).unwrap(), Some(2), true);
    assert_eq!(
        window_a.cancel().unwrap(),
        DndIpcReply::Cancelled { cancelled: true }
    );
    assert_eq!(
        window_a.cancel().unwrap(),
        DndIpcReply::Cancelled { cancelled: false }
    );
    window_a.begin(&payload).unwrap();
    window_b
        .request(&DndIpcRequest::Unregister { window: 2 })
        .unwrap();
    expect_pointer(window_a.pointer(550.0, 100.0).unwrap(), None, false);
    assert_eq!(
        window_a.request(&DndIpcRequest::Status).unwrap(),
        DndIpcReply::Status {
            active: true,
            target: None,
            accepted: false,
        }
    );
    window_a.cancel().unwrap();
}

#[test]
fn disconnected_client_windows_are_unregistered_and_drag_cancelled() {
    let server = DndIpcServer::start().expect("broker listens");
    let mut window_a = DndIpcClient::connect(server.endpoint()).expect("A connects");
    let mut window_b = DndIpcClient::connect(server.endpoint()).expect("B connects");
    window_a
        .register(
            1,
            &["text/plain"],
            Some(WindowGeometry::new(0.0, 0.0, 300.0, 200.0)),
        )
        .unwrap();
    window_b
        .register(
            2,
            &["text/plain"],
            Some(WindowGeometry::new(400.0, 0.0, 300.0, 200.0)),
        )
        .unwrap();
    window_a
        .begin(&TypedPayload::text("bye", WindowId(1)))
        .unwrap();
    expect_pointer(window_a.pointer(450.0, 50.0).unwrap(), Some(2), true);

    drop(window_b);
    assert!(wait_until(|| {
        server.broker_snapshot().window(WindowId(2)).is_none()
    }));
    assert!(wait_until(|| !server.broker_snapshot().is_active()));
    assert!(server.broker_snapshot().window(WindowId(1)).is_some());

    drop(window_a);
    assert!(wait_until(|| {
        server.broker_snapshot().window(WindowId(1)).is_none()
    }));
}

#[test]
fn connections_only_control_windows_they_own() {
    let server = DndIpcServer::start().expect("broker listens");
    let mut window_a = DndIpcClient::connect(server.endpoint()).expect("A connects");
    let mut window_b = DndIpcClient::connect(server.endpoint()).expect("B connects");
    window_a.register(1, &["text/plain"], None).unwrap();
    window_b
        .register(
            2,
            &["text/plain"],
            Some(WindowGeometry::new(400.0, 0.0, 300.0, 200.0)),
        )
        .unwrap();

    assert!(matches!(
        window_b
            .request(&DndIpcRequest::Unregister { window: 1 })
            .unwrap(),
        DndIpcReply::Error { .. }
    ));
    assert!(matches!(
        window_b.register(1, &["text/plain"], None).unwrap(),
        DndIpcReply::Error { .. }
    ));
    assert!(matches!(
        window_b
            .request(&DndIpcRequest::Begin {
                kind: "text/plain".to_owned(),
                data: "hijack".to_owned(),
                source: 1,
            })
            .unwrap(),
        DndIpcReply::Error { .. }
    ));
    assert!(server.broker_snapshot().window(WindowId(1)).is_some());

    window_a
        .begin(&TypedPayload::text("mine", WindowId(1)))
        .unwrap();
    assert!(matches!(
        window_b.pointer(450.0, 50.0).unwrap(),
        DndIpcReply::Error { .. }
    ));
    assert!(server.broker_snapshot().is_active());
    window_a.cancel().unwrap();
}

#[test]
fn oversized_request_line_is_rejected_and_connection_closed() {
    let server = DndIpcServer::start().expect("broker listens");
    let mut stream = match server.endpoint() {
        #[cfg(unix)]
        DndIpcEndpoint::Unix(path) => RawStream::connect(path).unwrap(),
        #[cfg(not(unix))]
        DndIpcEndpoint::Tcp(address) => RawStream::connect(address).unwrap(),
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let oversized = vec![b'a'; MAX_IPC_LINE_BYTES + 1];
    let _ = stream.write_all(&oversized);
    let _ = stream.write_all(b"\n");
    let mut reader = BufReader::new(stream);
    let mut response = String::new();
    reader.read_line(&mut response).unwrap();
    assert!(
        response.contains("exceeds") && response.contains("limit"),
        "unexpected oversized response: {response}"
    );
    let mut next = String::new();
    assert_eq!(
        reader.read_line(&mut next).unwrap(),
        0,
        "server closes connection"
    );

    let mut healthy = DndIpcClient::connect(server.endpoint()).expect("server still accepts");
    assert_eq!(
        healthy.request(&DndIpcRequest::Status).unwrap(),
        DndIpcReply::Status {
            active: false,
            target: None,
            accepted: false,
        }
    );
}

#[test]
fn connection_cap_is_enforced_and_slots_are_reaped() {
    let server = DndIpcServer::start().expect("broker listens");
    let mut clients = Vec::new();
    for _ in 0..MAX_CONNECTIONS {
        clients.push(DndIpcClient::connect(server.endpoint()).expect("within cap"));
    }
    let mut extra = DndIpcClient::connect(server.endpoint()).expect("socket connects");
    assert!(
        extra.request(&DndIpcRequest::Status).is_err(),
        "connection beyond the cap is closed"
    );
    drop(clients.pop().expect("one client"));

    let deadline = Instant::now() + Duration::from_secs(2);
    let mut replacement = None;
    while Instant::now() < deadline && replacement.is_none() {
        if let Ok(mut client) = DndIpcClient::connect(server.endpoint())
            && client.request(&DndIpcRequest::Status).is_ok()
        {
            replacement = Some(client);
        }
        if replacement.is_none() {
            std::thread::sleep(Duration::from_millis(10));
        }
    }
    assert!(
        replacement.is_some(),
        "reaped slot accepts a new connection"
    );
}

#[test]
fn server_drop_is_bounded_with_idle_client_connected() {
    let server = DndIpcServer::start().expect("broker listens");
    let _client = DndIpcClient::connect(server.endpoint()).expect("client connects");
    let started = Instant::now();
    drop(server);
    assert!(started.elapsed() < Duration::from_secs(3));
}

#[cfg(unix)]
#[test]
fn unix_socket_is_private_to_the_owner() {
    use std::os::unix::fs::PermissionsExt;
    let server = DndIpcServer::start().expect("broker listens");
    let DndIpcEndpoint::Unix(path) = server.endpoint();
    let file_metadata = std::fs::symlink_metadata(path).unwrap();
    assert_eq!(file_metadata.permissions().mode() & 0o777, 0o600);
    let dir = path.parent().expect("socket directory");
    let dir_metadata = std::fs::symlink_metadata(dir).unwrap();
    assert_eq!(dir_metadata.permissions().mode() & 0o777, 0o700);
    let path = path.clone();
    drop(server);
    assert!(!path.exists());
}
