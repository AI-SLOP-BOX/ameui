use super::*;
use std::{cell::RefCell, rc::Rc};

/// Handler that appends to a shared log, so the primary's sink stays alive
/// after the launch that installed it has been dropped.
fn recorder() -> (
    Rc<RefCell<Vec<DeepLinkEvent>>>,
    impl FnMut(DeepLinkEvent) + 'static,
) {
    let events = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&events);
    (events, move |event| sink.borrow_mut().push(event))
}

#[test]
fn parses_oauth_callback_and_rejects_bad_urls() {
    let link = parse_deep_link("myapp://oauth/callback?code=a%2Bb&tag=x+y&state=xyz#done")
        .expect("valid OAuth callback");
    assert_eq!(link.scheme, "myapp");
    assert_eq!(link.host, "oauth");
    assert_eq!(link.path, "/callback");
    assert_eq!(link.segments, vec!["callback".to_owned()]);
    assert_eq!(link.query_value("code"), Some("a+b"));
    assert_eq!(link.query_value("tag"), Some("x y"));
    assert_eq!(link.query_value("state"), Some("xyz"));
    assert_eq!(link.query_value("missing"), None);
    assert_eq!(link.fragment.as_deref(), Some("done"));
    assert_eq!(
        link.raw,
        "myapp://oauth/callback?code=a%2Bb&tag=x+y&state=xyz#done"
    );

    assert!(matches!(
        validate_deep_link("https://example.com/callback"),
        Err(DeepLinkError::WrongScheme { .. })
    ));
    assert!(matches!(
        validate_deep_link("myappevil://oauth/callback"),
        Err(DeepLinkError::WrongScheme { .. })
    ));
    assert!(matches!(
        validate_deep_link("myapp:/callback"),
        Err(DeepLinkError::InvalidUrl(_))
    ));
    assert!(matches!(
        validate_deep_link("myapp://"),
        Err(DeepLinkError::InvalidUrl(_))
    ));
    assert!(matches!(
        validate_deep_link("myapp://bad host/cb"),
        Err(DeepLinkError::InvalidUrl(_))
    ));
    assert!(matches!(
        validate_deep_link("myapp://oauth?code=%ZZ"),
        Err(DeepLinkError::InvalidEncoding(_))
    ));
    assert!(matches!(
        validate_deep_link("myapp://oauth?code=%FF"),
        Err(DeepLinkError::InvalidEncoding(_))
    ));

    assert!(validate_deep_link_for_scheme("tools://open/file", "tools").is_ok());
    assert!(parse_deep_link_for_scheme("MYAPP://oauth/cb", "myapp").is_ok());
}

// PIN (completion condition): the second launch's URL reaches the first
// instance's handler with its parsed payload, while the resident process
// count stays at 1. Removing the forward, the handler call, or the local
// handler installation each fails a distinct assertion here.
#[test]
fn pin_second_launch_forwards_url_to_primary_handler_without_second_process() {
    let broker = MockIpcBroker::new();
    let (seen, sink) = recorder();
    let primary = SingleInstance::launch(&broker, sink);
    assert!(primary.is_primary());
    assert_eq!(broker.process_count(), 1);
    assert_eq!(broker.primary_pid(), Some(primary.pid()));
    assert_eq!(primary.process_count(), 1);

    let second = SingleInstance::launch(&broker, |_| {
        panic!("the second launch must never install a handler")
    });
    assert_eq!(second.role(), LaunchRole::Secondary);
    assert!(!second.is_primary());
    assert_eq!(broker.launch_count(), 2);
    assert_eq!(broker.process_count(), 1, "no duplicate resident process");
    assert_eq!(seen.borrow().len(), 0, "launching alone delivers nothing");

    let delivery = second
        .open_url("myapp://oauth/callback?code=token-42&state=s1")
        .expect("valid deep link");
    assert_eq!(delivery, Delivery::ForwardedToPrimary);

    {
        let events = seen.borrow();
        assert_eq!(
            events.len(),
            1,
            "the primary handler received the URL exactly once"
        );
        let event = &events[0];
        assert_eq!(event.origin, second.pid());
        assert_eq!(event.link.host, "oauth");
        assert_eq!(event.link.path, "/callback");
        assert_eq!(event.link.segments, vec!["callback".to_owned()]);
        assert_eq!(event.link.query_value("code"), Some("token-42"));
        assert_eq!(event.link.query_value("state"), Some("s1"));

        let delivered = broker.delivered();
        assert_eq!(delivered.len(), 1);
        assert_eq!(delivered[0], *event);
        let forwarded = broker.forwarded();
        assert_eq!(forwarded.len(), 1);
        assert_eq!(forwarded[0], *event);
    }
    assert_eq!(broker.forward_count(), 1);
    assert_eq!(broker.process_count(), 1);
}

#[test]
fn pin_repeated_second_launches_deliver_every_link_in_order() {
    let broker = MockIpcBroker::new();
    let (seen, sink) = recorder();
    let _primary = SingleInstance::launch(&broker, sink);

    for index in 0..3 {
        let second = SingleInstance::launch(&broker, |_| {});
        let url = format!("myapp://oauth/cb?code=c{index}");
        assert_eq!(second.open_url(&url).unwrap(), Delivery::ForwardedToPrimary);
    }

    let codes: Vec<String> = seen
        .borrow()
        .iter()
        .map(|event| event.link.query_value("code").unwrap().to_owned())
        .collect();
    assert_eq!(codes, vec!["c0", "c1", "c2"]);
    assert_eq!(broker.launch_count(), 4);
    assert_eq!(broker.forward_count(), 3);
    assert_eq!(broker.delivered().len(), 3);
    assert_eq!(broker.process_count(), 1);
}

#[test]
fn pin_primary_open_url_is_local_and_not_forwarded() {
    let broker = MockIpcBroker::new();
    let (seen, sink) = recorder();
    let primary = SingleInstance::launch(&broker, sink);

    assert_eq!(
        primary.open_url("myapp://open/doc?id=7").unwrap(),
        Delivery::HandledLocally
    );
    assert_eq!(seen.borrow().len(), 1);
    assert_eq!(seen.borrow()[0].link.query_value("id"), Some("7"));
    assert!(broker.forwarded().is_empty());
    assert_eq!(broker.forward_count(), 0);
    assert_eq!(broker.delivered().len(), 1);
    assert_eq!(broker.process_count(), 1);
}

#[test]
fn pin_invalid_link_is_rejected_before_any_delivery() {
    let broker = MockIpcBroker::new();
    let (seen, sink) = recorder();
    let _primary = SingleInstance::launch(&broker, sink);
    let second = SingleInstance::launch(&broker, |_| {});

    assert!(matches!(
        second.open_url("https://evil.example/callback"),
        Err(DeepLinkError::WrongScheme { .. })
    ));
    assert!(matches!(
        second.open_url("myapp://oauth?code=%GG"),
        Err(DeepLinkError::InvalidEncoding(_))
    ));
    assert!(seen.borrow().is_empty());
    assert!(broker.forwarded().is_empty());
    assert!(broker.delivered().is_empty());
    assert_eq!(broker.forward_count(), 0);
    assert_eq!(broker.process_count(), 1);
}

#[test]
fn pin_cold_start_with_url_delivers_once_to_the_primary() {
    let broker = MockIpcBroker::new();
    let (seen, sink) = recorder();
    let (instance, delivery) =
        SingleInstance::launch_and_open(&broker, "myapp://oauth/cb?code=cold", sink)
            .expect("valid cold-start link");

    assert!(instance.is_primary());
    assert_eq!(delivery, Delivery::HandledLocally);
    assert_eq!(seen.borrow().len(), 1);
    assert_eq!(seen.borrow()[0].link.query_value("code"), Some("cold"));
    assert_eq!(broker.forward_count(), 0);
    assert_eq!(broker.process_count(), 1);
}

#[test]
fn pin_primary_exit_releases_the_lock_for_the_next_launch() {
    let broker = MockIpcBroker::new();
    let (old_seen, old_sink) = recorder();
    {
        let primary = SingleInstance::launch(&broker, old_sink);
        assert_eq!(broker.primary_pid(), Some(primary.pid()));
        assert_eq!(broker.process_count(), 1);
    }
    assert_eq!(broker.primary_pid(), None);
    assert_eq!(broker.process_count(), 0);

    let (seen, sink) = recorder();
    let next = SingleInstance::launch(&broker, sink);
    assert!(next.is_primary());
    assert_ne!(next.pid(), ProcessId::new(0));
    assert_eq!(broker.process_count(), 1);
    assert_eq!(
        next.open_url("myapp://oauth/cb?code=new").unwrap(),
        Delivery::HandledLocally
    );
    assert_eq!(seen.borrow().len(), 1);
    assert!(old_seen.borrow().is_empty(), "the old handler is gone");
    assert_eq!(broker.launch_count(), 2);
}

#[test]
fn pin_secondary_after_primary_exit_reports_no_primary() {
    let broker = MockIpcBroker::new();
    let (seen, sink) = recorder();
    let primary = SingleInstance::launch(&broker, sink);
    let second = SingleInstance::launch(&broker, |_| {});
    drop(primary);

    assert_eq!(
        second.open_url("myapp://oauth/cb?code=x").unwrap(),
        Delivery::NoPrimary
    );
    assert!(seen.borrow().is_empty());
    assert!(broker.forwarded().is_empty());
    assert_eq!(broker.forward_count(), 0);
}

#[test]
fn panicking_primary_handler_is_restored_for_later_links() {
    let broker = MockIpcBroker::new();
    let seen = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&seen);
    let primary = SingleInstance::launch(&broker, move |event| {
        let first = sink.borrow().is_empty();
        sink.borrow_mut().push(event);
        if first {
            panic!("handler panic");
        }
    });

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        primary.open_url("myapp://oauth/cb?code=1")
    }));
    assert!(result.is_err());
    assert_eq!(seen.borrow().len(), 1);

    assert_eq!(
        primary.open_url("myapp://oauth/cb?code=2").unwrap(),
        Delivery::HandledLocally
    );
    let codes: Vec<String> = seen
        .borrow()
        .iter()
        .map(|event| event.link.query_value("code").unwrap().to_owned())
        .collect();
    assert_eq!(codes, vec!["1", "2"]);
    assert_eq!(broker.process_count(), 1);
}

#[test]
fn handler_runs_while_primary_lock_is_still_held_against_reentrant_launch() {
    let broker = MockIpcBroker::new();
    let seen = Rc::new(RefCell::new(None));
    let sink = Rc::clone(&seen);
    let handler_broker = broker.clone();
    let primary = SingleInstance::launch(&broker, move |_| {
        let nested = SingleInstance::launch(&handler_broker, |_| {});
        *sink.borrow_mut() = Some((
            handler_broker.primary_pid(),
            handler_broker.process_count(),
            nested.role(),
        ));
    });
    let pid = primary.pid();
    primary
        .open_url("myapp://oauth/cb?code=reentrant")
        .expect("valid link");
    assert_eq!(
        *seen.borrow(),
        Some((Some(pid), 1, LaunchRole::Secondary)),
        "a re-entrant launch inside the handler must see the live primary lock"
    );
    assert_eq!(broker.process_count(), 1);
    assert_eq!(broker.primary_pid(), Some(pid));
}

#[test]
fn dropping_primary_inside_handler_releases_lock_and_does_not_resurrect_it() {
    let broker = MockIpcBroker::new();
    let slot: Rc<RefCell<Option<SingleInstance>>> = Rc::new(RefCell::new(None));
    let slot_in_handler = Rc::clone(&slot);
    let primary = SingleInstance::launch(&broker, move |_| {
        slot_in_handler.borrow_mut().take();
    });
    *slot.borrow_mut() = Some(primary);
    let secondary = SingleInstance::launch(&broker, |_| {});
    assert_eq!(
        secondary
            .open_url("myapp://oauth/cb?code=quit")
            .expect("valid link"),
        Delivery::ForwardedToPrimary
    );
    assert_eq!(
        broker.process_count(),
        0,
        "dropping the primary inside its handler must release the lock"
    );
    assert_eq!(broker.primary_pid(), None);
    assert!(SingleInstance::launch(&broker, |_| {}).is_primary());
}

#[test]
fn parses_ame_scheme_and_envelope_roundtrips() {
    let link = parse_ame_deep_link("ame://oauth/callback?code=a%2Bb&state=s#done").unwrap();
    assert_eq!(link.scheme, "ame");
    assert_eq!(link.host, "oauth");
    assert_eq!(link.query_value("code"), Some("a+b"));
    assert_eq!(link.query_value("state"), Some("s"));
    assert_eq!(link.fragment.as_deref(), Some("done"));
    assert!(matches!(
        parse_ame_deep_link("https://example.com/cb"),
        Err(DeepLinkError::WrongScheme { .. })
    ));

    let wire = encode_deep_link_message("ame://oauth/cb?code=1");
    assert_eq!(
        decode_deep_link_message(&wire),
        Some("ame://oauth/cb?code=1")
    );
    assert_eq!(decode_deep_link_message("ordinary host message"), None);
}

#[test]
fn oversized_decoded_control_and_error_redaction_are_enforced() {
    let oversized = format!("myapp://app/{}", "a".repeat(MAX_DEEP_LINK_LEN));
    assert!(matches!(
        parse_deep_link(&oversized),
        Err(DeepLinkError::InvalidUrl(_))
    ));
    let rendered = parse_deep_link(&oversized).unwrap_err().to_string();
    assert!(
        rendered.len() < MAX_DEEP_LINK_LEN,
        "oversized link must not be echoed unbounded into errors (got {} bytes)",
        rendered.len()
    );
    let rendered = parse_deep_link(&format!("myapp://{}", "é".repeat(MAX_DEEP_LINK_LEN)))
        .unwrap_err()
        .to_string();
    assert!(rendered.len() < MAX_DEEP_LINK_LEN);
    assert!(rendered.ends_with('…') || rendered.contains("[redacted]"));
    assert!(parse_deep_link("myapp://app/path%00name").is_err());
    assert!(parse_deep_link("myapp://app?code=a%0Ab").is_err());
    assert!(parse_deep_link("myapp://app#frag%0D").is_err());

    let err = parse_deep_link("myapp://bad host?code=SECRET#token").unwrap_err();
    let rendered = err.to_string();
    assert!(!rendered.contains("SECRET"));
    let err = parse_deep_link("myapp://oauth?code=SECRET%ZZ").unwrap_err();
    let rendered = err.to_string();
    assert!(!rendered.contains("SECRET"));
}
