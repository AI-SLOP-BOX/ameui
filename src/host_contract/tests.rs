use super::*;

fn empty_requirement() -> HostContract {
    HostContract::require(MIN_SUPPORTED_VERSION, HostCapabilities::empty())
}

// --- success pins -------------------------------------------------------

#[test]
fn negotiate_accepts_a_baseline_v3_host_with_the_minimal_requirement() {
    let result = negotiate(
        &HostContract::host_at(MIN_SUPPORTED_VERSION),
        &HostContract::baseline_requirement(),
    )
    .expect("a v3 host with baseline capabilities must negotiate");
    assert_eq!(result.version, 3);
    assert_eq!(result.available, HostCapabilities::baseline());
    assert_eq!(result.required, HostCapabilities::baseline());
    assert!(result.supports(Capability::Bindings));
    assert!(result.requires(Capability::Bindings));
    assert!(!result.supports(Capability::Docking));
    assert!(!result.requires(Capability::Docking));
    assert_eq!(
        result.summary(),
        "protocol v3 (3 available / 3 required capabilities)"
    );
}

#[test]
fn negotiate_accepts_every_version_in_the_supported_window() {
    for version in MIN_SUPPORTED_VERSION..=MAX_SUPPORTED_VERSION {
        let result = negotiate(
            &HostContract::host_at(version),
            &HostContract::baseline_requirement(),
        );
        assert!(result.is_ok(), "v{version} was rejected: {result:?}");
        assert_eq!(result.expect("checked above").version, version);
    }
}

#[test]
fn negotiate_accepts_an_empty_requirement_from_any_supported_host() {
    // A host may speak a version without the application needing any flag.
    let result = negotiate(&HostContract::host_at(10), &empty_requirement())
        .expect("no required capability must always succeed");
    assert_eq!(result.version, 10);
    assert_eq!(result.required, HostCapabilities::empty());
    assert!(result.summary().contains("0 required"));
}

// --- backward compatibility (older requirement, newer host) ------------

#[test]
fn backward_compat_a_v10_host_serves_a_v3_requirement() {
    let result = negotiate(
        &HostContract::host_at(MAX_SUPPORTED_VERSION),
        &HostContract::baseline_requirement(),
    )
    .expect("a newer host must satisfy an older requirement");
    assert_eq!(result.version, 10);
    assert!(result.supports(Capability::Docking));
    assert!(!result.requires(Capability::Docking));
}

#[test]
fn backward_compat_a_capability_raises_the_minimum_version() {
    let requirement = HostContract::require(
        MIN_SUPPORTED_VERSION,
        HostCapabilities::from_flags(&[Capability::Bindings, Capability::Gestures]),
    );
    // v6 host satisfies the declared floor but gestures arrived in v7.
    let too_old = negotiate(&HostContract::host_at(6), &requirement).unwrap_err();
    match &too_old {
        ContractError::VersionTooOld {
            host,
            required_min,
            raised_by,
        } => {
            assert_eq!(*host, 6);
            assert_eq!(*required_min, 7);
            assert_eq!(*raised_by, Some(Capability::Gestures));
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(too_old.reason().contains("gestures"));
    let ok = negotiate(&HostContract::host_at(7), &requirement)
        .expect("v7 introduced gestures and must satisfy the raised floor");
    assert_eq!(ok.version, 7);
    assert!(ok.requires(Capability::Gestures));
}

// --- forward compatibility (newer host, runtime ceiling) ----------------

#[test]
fn forward_compat_the_newest_supported_host_is_accepted() {
    let result = negotiate(
        &HostContract::host_at(MAX_SUPPORTED_VERSION),
        &HostContract::require(
            MAX_SUPPORTED_VERSION,
            HostCapabilities::from_flags(&[Capability::Docking]),
        ),
    )
    .expect("v10 is the advertised ceiling and must be accepted");
    assert_eq!(result.version, MAX_SUPPORTED_VERSION);
    assert!(result.supports(Capability::Docking));
}

#[test]
fn forward_compat_a_host_beyond_the_ceiling_is_rejected_with_a_clear_reason() {
    let host_version = MAX_SUPPORTED_VERSION + 1;
    let err = negotiate(
        &HostContract::host_at(host_version),
        &HostContract::baseline_requirement(),
    )
    .expect_err("a host beyond the supported ceiling must be rejected");
    match &err {
        ContractError::VersionTooNew { host, max } => {
            assert_eq!(*host, host_version);
            assert_eq!(*max, MAX_SUPPORTED_VERSION);
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(err.reason().contains("11"));
    assert!(err.reason().contains("10"));
}

// --- rejection pins -----------------------------------------------------

#[test]
fn negotiate_rejects_a_host_below_the_runtime_floor() {
    let err = negotiate(
        &HostContract::host_at(MIN_SUPPORTED_VERSION - 1),
        &empty_requirement(),
    )
    .expect_err("a pre-v3 host must be rejected before any capability check");
    assert!(matches!(
        err,
        ContractError::BelowRuntimeFloor { host: 2, min: 3 }
    ));
}

#[test]
fn negotiate_rejects_an_impossible_requirement_window() {
    let err = negotiate(
        &HostContract::host_at(MAX_SUPPORTED_VERSION),
        &HostContract::require(MAX_SUPPORTED_VERSION + 1, HostCapabilities::empty()),
    )
    .expect_err("a requirement above the ceiling cannot be satisfied");
    assert!(matches!(err, ContractError::RequirementOutOfRange { .. }));
    assert!(err.reason().contains("supported window"));
}

#[test]
fn negotiate_rejects_missing_capabilities_in_canonical_order() {
    let host_caps = HostCapabilities::all()
        .without(Capability::FileDragDrop.flag())
        .without(Capability::Gestures.flag());
    let host = HostContract::offer(MAX_SUPPORTED_VERSION, host_caps);
    let requirement = HostContract::require(
        MIN_SUPPORTED_VERSION,
        HostCapabilities::from_flags(&[
            Capability::Gestures,
            Capability::Bindings,
            Capability::FileDragDrop,
        ]),
    );
    let err = negotiate(&host, &requirement)
        .expect_err("a host missing mandatory flags must be rejected");
    match &err {
        ContractError::MissingCapabilities { missing } => {
            assert_eq!(
                *missing,
                vec![Capability::FileDragDrop, Capability::Gestures]
            );
        }
        other => panic!("unexpected error: {other:?}"),
    }
    let reason = err.reason();
    assert!(reason.contains("file-drag-drop"), "{reason}");
    assert!(reason.contains("gestures"), "{reason}");
    assert!(
        reason.find("file-drag-drop").unwrap() < reason.find("gestures").unwrap(),
        "diagnostics must be deterministic: {reason}"
    );
}

#[test]
fn negotiate_rejects_a_host_advertising_a_future_capability() {
    // v9 host carrying the v10 docking flag is a malformed contract, not a
    // version-negotiation success: reject it with the introducing version.
    let host = HostContract::offer(9, HostCapabilities::all());
    let err = negotiate(&host, &HostContract::baseline_requirement())
        .expect_err("a future capability at v9 must be rejected");
    match &err {
        ContractError::HostAdvertisesFutureCapability {
            capability,
            host_version,
            since,
        } => {
            assert_eq!(*capability, Capability::Docking);
            assert_eq!(*host_version, 9);
            assert_eq!(*since, 10);
        }
        other => panic!("unexpected error: {other:?}"),
    }
    assert!(err.reason().contains("introduced in v10"));
}

// --- flag helpers -------------------------------------------------------

#[test]
fn capability_flags_roundtrip_and_use_stable_names() {
    for cap in Capability::ALL {
        assert_eq!(cap.flag().bits().count_ones(), 1, "{cap}");
        assert_eq!(HostCapabilities::from_flags(&[cap]), cap.flag());
        assert_eq!(Capability::parse(cap.as_str()), Some(cap));
        assert_eq!(cap.to_string(), cap.as_str());
        assert!(cap.since_version() >= MIN_SUPPORTED_VERSION);
        assert!(cap.since_version() <= MAX_SUPPORTED_VERSION);
    }
    assert_eq!(
        HostCapabilities::from_flags(&Capability::ALL),
        HostCapabilities::all()
    );
    assert!(Capability::parse("not-a-capability").is_none());
}

#[test]
fn capability_sets_reject_unknown_bits_and_are_idempotent() {
    assert!(HostCapabilities::from_bits(HostCapabilities::ALL_BITS).is_some());
    assert!(HostCapabilities::from_bits(HostCapabilities::ALL_BITS | (1 << 31)).is_none());
    let none = HostCapabilities::empty();
    let set = none
        .with(Capability::Bindings.flag())
        .with(Capability::Bindings.flag());
    assert_eq!(set, HostCapabilities::BINDINGS);
    assert_eq!(set.without(Capability::Bindings.flag()), none);
    assert_eq!(set.missing_from(none), vec![Capability::Bindings]);
    assert!(set.missing_from(HostCapabilities::all()).is_empty());
}

#[test]
fn through_version_never_advertises_a_future_capability() {
    for version in 0..=u16::MAX {
        let set = HostCapabilities::through_version(version);
        assert!(
            set.first_inconsistent_with(version).is_none(),
            "v{version} advertised a future capability"
        );
    }
    assert_eq!(
        HostCapabilities::through_version(2),
        HostCapabilities::empty()
    );
    assert_eq!(
        HostCapabilities::through_version(3),
        HostCapabilities::baseline()
    );
    assert_eq!(
        HostCapabilities::through_version(10),
        HostCapabilities::all()
    );
}

// --- constants and diagnostics -----------------------------------------

#[test]
#[allow(clippy::assertions_on_constants)]
fn protocol_constants_form_a_valid_window() {
    assert!(MIN_SUPPORTED_VERSION <= NATIVE_VERSION);
    assert!(NATIVE_VERSION <= MAX_SUPPORTED_VERSION);
    assert_eq!(MIN_SUPPORTED_VERSION, 3);
    assert_eq!(MAX_SUPPORTED_VERSION, 10);
}

#[test]
fn every_contract_error_has_a_nonempty_stable_reason() {
    let errors = vec![
        ContractError::BelowRuntimeFloor { host: 2, min: 3 },
        ContractError::VersionTooOld {
            host: 5,
            required_min: 7,
            raised_by: Some(Capability::Gestures),
        },
        ContractError::VersionTooNew { host: 11, max: 10 },
        ContractError::RequirementOutOfRange { min: 99 },
        ContractError::MissingCapabilities {
            missing: vec![Capability::Themes],
        },
        ContractError::HostAdvertisesFutureCapability {
            capability: Capability::Docking,
            host_version: 9,
            since: 10,
        },
    ];
    for err in errors {
        let reason = err.reason();
        assert!(!reason.is_empty());
        assert_eq!(err.to_string(), reason);
    }
}
