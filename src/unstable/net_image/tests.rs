use super::*;

const A: &str = "https://images.test/a.png";
const B: &str = "https://images.test/b.png";
const C: &str = "https://images.test/c.png";

fn mock_serving<'a>(urls: impl IntoIterator<Item = &'a str>) -> MockHttp {
    let mut mock = MockHttp::new();
    for (index, url) in urls.into_iter().enumerate() {
        mock.serve(url, vec![index as u8 + 1; 4]);
    }
    mock
}

/// Discriminating pin for the completion condition: a slot starts on the
/// placeholder, and completing the mock fetch both paints the bytes and
/// populates the memory and disk caches. Removing the `deliver` transition
/// or either cache write fails this test.
#[test]
fn completed_mock_fetch_switches_placeholder_to_ready_and_populates_cache() {
    let mut mock = mock_serving([A]);
    mock.serve(A, vec![9, 8, 7]);
    let mut loader = NetImageLoader::with_mock(mock);

    let LoadOutcome::Pending(id) = loader.load(A).expect("https URL loads") else {
        panic!("uncached URL must start pending");
    };
    assert_eq!(loader.display(A), NetImageDisplay::Placeholder);
    assert!(!loader.cache().memory_contains(A));
    assert!(!loader.cache().disk_contains(A));

    assert_eq!(loader.finish(id), FinishOutcome::Ready(3));
    assert_eq!(loader.display(A), NetImageDisplay::Ready(&[9, 8, 7]));
    assert_eq!(
        loader.phase(A),
        Some(&NetImagePhase::Ready {
            id,
            bytes: vec![9, 8, 7]
        })
    );
    assert!(loader.cache().memory_contains(A));
    assert!(loader.cache().disk_contains(A));
    assert_eq!(loader.cache().memory_bytes(), 3);
    assert_eq!(loader.fetcher().take_calls(), 1);
}

/// Discriminating pin for cancellation: the fetcher is notified, a later
/// completion of the cancelled id cannot flip the slot to Ready or fill a
/// cache, and a double cancel is a no-op. Deleting the pending removal or
/// the slot overwrite each fail a different assertion here.
#[test]
fn cancelled_request_never_becomes_ready_and_is_not_cached() {
    let loader = NetImageLoader::with_mock(mock_serving([A]));
    let mut loader = loader;
    let LoadOutcome::Pending(id) = loader.load(A).unwrap() else {
        panic!("first load is pending");
    };

    assert!(loader.cancel(id));
    assert_eq!(loader.phase(A), Some(&NetImagePhase::Cancelled(id)));
    assert_eq!(loader.fetcher().cancellations(), &[A.to_owned()]);
    assert_eq!(loader.finish(id), FinishOutcome::Cancelled);
    assert!(!loader.cancel(id), "cancelling twice is a no-op");
    assert_eq!(loader.display(A), NetImageDisplay::Placeholder);
    assert!(!loader.cache().memory_contains(A));
    assert!(!loader.cache().disk_contains(A));
    assert_eq!(loader.fetcher().take_calls(), 0, "no fetch was handed off");
}

/// Discriminating pin for the cache cap: with room for two entries, loading
/// a third evicts the least recently used one. Re-touching B before the
/// fourth insert must move the victim from A to C, which separates LRU from
/// FIFO. Both memory and disk tiers honor the same rule.
#[test]
fn lru_cap_evicts_least_recently_used_entry_in_both_tiers() {
    let caps = NetImageCaps {
        max_memory_entries: 2,
        max_memory_bytes: 1_000,
        max_disk_entries: 2,
        max_disk_bytes: 1_000,
    };
    let mut loader = NetImageLoader::with_caps(mock_serving([A, B, C]), caps);
    for url in [A, B, C] {
        let LoadOutcome::Pending(id) = loader.load(url).unwrap() else {
            panic!("{url} is not cached yet");
        };
        assert_eq!(loader.finish(id), FinishOutcome::Ready(4));
    }
    assert_eq!(loader.cache().memory_len(), 2);
    assert_eq!(loader.cache().disk_len(), 2);
    assert!(
        !loader.cache().memory_contains(A),
        "A is least recently used"
    );
    assert!(!loader.cache().disk_contains(A));

    // A cache hit on B refreshes its recency without a fetch.
    assert_eq!(
        loader.load(B).unwrap(),
        LoadOutcome::Ready(loader.phase(B).unwrap().id().unwrap())
    );
    assert_eq!(loader.fetcher().take_calls(), 3);

    let d = "https://images.test/d.png";
    loader.fetcher_mut().serve(d, vec![4; 4]);
    let LoadOutcome::Pending(id) = loader.load(d).unwrap() else {
        panic!("D is not cached yet");
    };
    loader.finish(id);
    assert!(
        !loader.cache().memory_contains(C),
        "C is now the LRU victim"
    );
    assert!(!loader.cache().disk_contains(C));
    assert!(loader.cache().memory_contains(B), "touched B survives");
    assert_eq!(loader.cache().memory_len(), 2);
    assert_eq!(loader.cache().disk_len(), 2);
}

/// A byte-bound tier drops the oldest entry until the incoming bytes fit,
/// and refuses a single entry larger than the cap instead of exceeding it.
#[test]
fn byte_cap_is_honored_and_oversized_entry_is_not_cached() {
    let caps = NetImageCaps {
        max_memory_entries: 16,
        max_memory_bytes: 10,
        max_disk_entries: 16,
        max_disk_bytes: 10,
    };
    let mut cache = NetImageCache::new(caps);
    cache.insert(A, vec![0; 6]);
    cache.insert(B, vec![0; 6]);
    assert!(!cache.memory_contains(A));
    assert_eq!(cache.memory_bytes(), 6);
    assert_eq!(cache.disk_bytes(), 6);

    cache.insert(C, vec![0; 11]);
    assert!(!cache.memory_contains(C));
    assert!(!cache.disk_contains(C));
    assert!(cache.memory_bytes() <= caps.max_memory_bytes);
    assert!(cache.disk_bytes() <= caps.max_disk_bytes);
}

/// After memory eviction, a disk hit promotes the bytes without any new
/// fetch: `load` returns Ready and the slot paints immediately.
#[test]
fn disk_hit_promotes_to_memory_without_fetching_again() {
    let caps = NetImageCaps {
        max_memory_entries: 1,
        max_memory_bytes: 1_000,
        max_disk_entries: 2,
        max_disk_bytes: 1_000,
    };
    let mut loader = NetImageLoader::with_caps(mock_serving([A, B]), caps);
    for url in [A, B] {
        let LoadOutcome::Pending(id) = loader.load(url).unwrap() else {
            panic!("{url} is not cached yet");
        };
        loader.finish(id);
    }
    assert!(!loader.cache().memory_contains(A));
    assert!(loader.cache().disk_contains(A));

    assert_eq!(
        loader.load(A).unwrap(),
        LoadOutcome::Ready(loader.phase(A).unwrap().id().unwrap())
    );
    assert_eq!(loader.display(A), NetImageDisplay::Ready(&[1; 4]));
    assert!(loader.cache().memory_contains(A));
    assert_eq!(loader.fetcher().take_calls(), 2, "no third fetch occurred");
}

#[test]
fn only_https_urls_with_an_authority_are_accepted() {
    assert!(validate_net_url(A).is_ok());
    assert_eq!(
        validate_net_url("http://images.test/a.png"),
        Err(NetImageError::UnsupportedUrl(
            "http://images.test/a.png".into()
        ))
    );
    assert_eq!(
        validate_net_url("data:image/png;base64,AAAA"),
        Err(NetImageError::UnsupportedUrl(
            "data:image/png;base64,AAAA".into()
        ))
    );
    assert!(matches!(
        validate_net_url("https:///a.png"),
        Err(NetImageError::InvalidUrl(_))
    ));
    assert!(matches!(
        validate_net_url("https://bad host/a.png"),
        Err(NetImageError::InvalidUrl(_))
    ));

    let mut loader = NetImageLoader::with_mock(MockHttp::new());
    assert!(loader.load("http://images.test/a.png").is_err());
    assert_eq!(loader.phase(A), None);
}

#[test]
fn failed_fetch_reports_failure_and_caches_nothing() {
    let mut loader = NetImageLoader::with_mock(MockHttp::new());
    let LoadOutcome::Pending(id) = loader.load(A).unwrap() else {
        panic!("first load is pending");
    };
    assert_eq!(
        loader.finish(id),
        FinishOutcome::Failed(NetFetchError::NoResponse)
    );
    assert_eq!(loader.display(A), NetImageDisplay::Placeholder);
    assert_eq!(loader.cache().memory_len(), 0);
    assert_eq!(loader.cache().disk_len(), 0);
}

#[test]
fn overwriting_url_enforces_byte_caps_and_evicts() {
    let caps = NetImageCaps {
        max_memory_entries: 4,
        max_memory_bytes: 10,
        max_disk_entries: 4,
        max_disk_bytes: 10,
    };
    let mut cache = NetImageCache::new(caps);
    cache.insert("https://a.example/1.png", vec![1; 4]);
    cache.insert("https://a.example/2.png", vec![2; 4]);
    cache.insert("https://a.example/1.png", vec![3; 8]);
    assert!(cache.memory_bytes() <= 10);
    assert!(cache.disk_bytes() <= 10);
    assert!(!cache.memory_contains("https://a.example/2.png"));

    cache.insert("https://a.example/1.png", vec![4; 11]);
    assert!(!cache.memory_contains("https://a.example/1.png"));
    assert!(cache.memory_bytes() <= 10);
}

/// Regression for #1417: a zero entry cap disables admission for that tier
/// even when byte caps are non-zero, for both non-empty and empty payloads.
#[test]
fn zero_entry_caps_disable_admission_per_tier() {
    let caps = NetImageCaps {
        max_memory_entries: 0,
        max_memory_bytes: 100,
        max_disk_entries: 0,
        max_disk_bytes: 100,
    };
    let mut cache = NetImageCache::new(caps);
    cache.insert(A, vec![1]);
    assert_eq!(cache.memory_len(), 0);
    assert_eq!(cache.disk_len(), 0);

    // Empty payloads must also respect a zero entry cap.
    cache.insert(B, Vec::new());
    assert_eq!(cache.memory_len(), 0);
    assert_eq!(cache.disk_len(), 0);

    // Memory disabled while disk enabled: disk accepts, promotion never admits to memory.
    let caps = NetImageCaps {
        max_memory_entries: 0,
        max_memory_bytes: 100,
        max_disk_entries: 2,
        max_disk_bytes: 100,
    };
    let mut loader = NetImageLoader::with_caps(mock_serving([A]), caps);
    let LoadOutcome::Pending(id) = loader.load(A).unwrap() else {
        panic!("first load is pending");
    };
    assert_eq!(loader.finish(id), FinishOutcome::Ready(4));
    assert_eq!(loader.cache().memory_len(), 0);
    assert_eq!(loader.cache().disk_len(), 1);
    assert!(matches!(loader.load(A).unwrap(), LoadOutcome::Ready(_)));
    assert_eq!(loader.cache().memory_len(), 0);
}

/// Regression for #1415: superseded same-URL finish/fail/cancel cannot
/// overwrite the newer pending or ready slot or consume the mock response.
#[test]
fn superseded_same_url_completion_failure_and_cancel_are_ignored() {
    let mut mock = MockHttp::new();
    mock.serve(A, vec![7, 8, 9]);
    let mut loader = NetImageLoader::with_mock(mock);

    let LoadOutcome::Pending(id1) = loader.load(A).unwrap() else {
        panic!("first load is pending");
    };
    let LoadOutcome::Pending(id2) = loader.load(A).unwrap() else {
        panic!("second load is pending");
    };
    assert_ne!(id1, id2);
    assert_eq!(loader.pending_len(), 1);

    // Old id cannot finish, fail, or cancel the active slot.
    assert_eq!(loader.finish(id1), FinishOutcome::Unknown);
    assert_eq!(
        loader.fail(id1, NetFetchError::Transport),
        FinishOutcome::Unknown
    );
    assert!(!loader.cancel(id1));
    assert_eq!(loader.phase(A), Some(&NetImagePhase::Pending(id2)));
    assert_eq!(loader.fetcher().take_calls(), 0);
    assert!(loader.fetcher().cancellations().is_empty());

    // Newer id still receives the scripted response cleanly.
    assert_eq!(loader.finish(id2), FinishOutcome::Ready(3));
    assert_eq!(loader.display(A), NetImageDisplay::Ready(&[7, 8, 9]));
    assert_eq!(loader.fetcher().take_calls(), 1);
}

/// Regression for #1418: slot budget bounds retained image slots independently
/// of LRU cache caps, and release/prune reclaim slot and pending metadata.
#[test]
fn slot_budget_and_release_bound_retained_bytes() {
    let caps = NetImageCaps {
        max_memory_entries: 1,
        max_memory_bytes: 1,
        max_disk_entries: 1,
        max_disk_bytes: 1,
    };
    let mut mock = MockHttp::new();
    for i in 0..20 {
        mock.serve(format!("https://images.test/{i}.png"), vec![i as u8; 64]);
    }
    let mut loader = NetImageLoader::with_caps(mock, caps);
    loader.set_slot_budget(2, 128);

    for i in 0..20 {
        let url = format!("https://images.test/{i}.png");
        let LoadOutcome::Pending(id) = loader.load(&url).unwrap() else {
            panic!("{url} should start pending");
        };
        assert_eq!(loader.finish(id), FinishOutcome::Ready(64));
        assert!(loader.slot_len() <= 2);
        assert!(loader.slot_bytes() <= 128);
    }

    assert_eq!(loader.cache().memory_bytes(), 0);
    assert_eq!(loader.cache().disk_bytes(), 0);
    assert!(loader.release("https://images.test/19.png"));
    assert_eq!(loader.slot_len(), 1);
    assert_eq!(loader.slot_bytes(), 64);

    // Oversized payload relative to slot byte cap is rejected instead of retained.
    loader
        .fetcher_mut()
        .serve("https://images.test/huge.png", vec![9; 256]);
    let LoadOutcome::Pending(huge_id) = loader.load("https://images.test/huge.png").unwrap() else {
        panic!("huge should start pending");
    };
    assert_eq!(
        loader.finish(huge_id),
        FinishOutcome::Failed(NetFetchError::Transport)
    );
    assert!(loader.slot_bytes() <= 128);
    assert_eq!(loader.prune_terminal_slots(), 1);
    assert_eq!(loader.pending_len(), 0);
}

/// Regression for #3023: a zero slot entry budget must not report Ready while
/// dropping the slot; the slot would paint only the placeholder.
#[test]
fn zero_entry_slot_budget_never_reports_ready_while_dropping_slot() {
    let mut mock = MockHttp::new();
    mock.serve(A, vec![7; 64]);
    let mut loader = NetImageLoader::with_caps(mock, NetImageCaps::default());
    loader.set_slot_budget(0, 1024);

    let LoadOutcome::Pending(id) = loader.load(A).unwrap() else {
        panic!("uncached URL must start pending");
    };
    assert_eq!(
        loader.finish(id),
        FinishOutcome::Failed(NetFetchError::Transport),
        "a slot that cannot be retained must not report Ready"
    );
    assert_eq!(loader.display(A), NetImageDisplay::Placeholder);
    assert!(matches!(loader.phase(A), Some(NetImagePhase::Failed { .. })));

    let mut mock = MockHttp::new();
    mock.serve(A, vec![9; 32]);
    let mut loader = NetImageLoader::with_caps(mock, NetImageCaps::default());
    let LoadOutcome::Pending(id) = loader.load(A).unwrap() else {
        panic!("first load is pending");
    };
    assert_eq!(loader.finish(id), FinishOutcome::Ready(32));
    loader.set_slot_budget(0, 1024);
    assert!(
        matches!(loader.load(A), Err(NetImageError::PayloadTooLarge(32))),
        "a cache hit that cannot be retained must not report Ready"
    );
    assert_eq!(loader.display(A), NetImageDisplay::Placeholder);
}

/// A cache hit whose bytes exceed the slot byte budget cannot become a ready
/// slot, so `load` must not claim `LoadOutcome::Ready` for a slot that only
/// paints a placeholder.
#[test]
fn cache_hit_over_the_slot_budget_is_reported_as_an_error() {
    let caps = NetImageCaps {
        max_memory_entries: 4,
        max_memory_bytes: 1_000,
        max_disk_entries: 4,
        max_disk_bytes: 1_000,
    };
    let mut mock = MockHttp::new();
    mock.serve(A, vec![7; 64]);
    let mut loader = NetImageLoader::with_caps(mock, caps);
    let LoadOutcome::Pending(id) = loader.load(A).unwrap() else {
        panic!("first load is pending");
    };
    assert_eq!(loader.finish(id), FinishOutcome::Ready(64));

    loader.set_slot_budget(4, 32);
    assert_eq!(
        loader.load(A),
        Err(NetImageError::PayloadTooLarge(64)),
        "an oversized cached payload must not be reported ready"
    );
    assert_eq!(loader.display(A), NetImageDisplay::Placeholder);
    assert!(matches!(
        loader.phase(A),
        Some(NetImagePhase::Failed {
            error: NetFetchError::Transport,
            ..
        })
    ));
}

#[test]
fn authority_rejects_userinfo_and_ambiguous_host_forms() {
    assert_eq!(
        validate_net_url("https://@/a.png"),
        Err(NetImageError::InvalidUrl("https://@/a.png".into()))
    );
    assert_eq!(
        validate_net_url("https://user@/a.png"),
        Err(NetImageError::InvalidUrl("https://user@/a.png".into()))
    );
    assert_eq!(
        validate_net_url("https://images.test\u{7}/a.png"),
        Err(NetImageError::InvalidUrl(
            "https://images.test\u{7}/a.png".into()
        ))
    );
    // Userinfo is rejected even with a valid host: it leaks credentials into
    // URLs and lets parsers disagree about which host is being contacted.
    for url in [
        "https://user@images.test/a.png",
        "https://user:pass@images.test/a.png",
        "https://images.test@127.0.0.1/a.png",
        "https://images.test\\@127.0.0.1/a.png",
        // Legacy numeric forms curl would parse as an IPv4 literal.
        "https://0177.0.0.1/a.png",
        "https://0x7f000001/a.png",
        "https://2130706433/a.png",
        "https://127.1/a.png",
        // Malformed ports and hosts.
        "https://images.test:0/a.png",
        "https://images.test:70000/a.png",
        "https://[::1/a.png",
        "https://images..test/a.png",
    ] {
        assert_eq!(
            validate_net_url(url),
            Err(NetImageError::InvalidUrl(url.into())),
            "{url} must be rejected"
        );
    }
    assert!(validate_net_url("https://images.test:8443/a.png").is_ok());
    assert!(validate_net_url("https://[2606:4700:4700::1111]/a.png").is_ok());
}
