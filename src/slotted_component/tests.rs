use super::*;

/// A component with one required header, one required body and one optional
/// actions slot — the shape named in the REQ-547 completion condition.
fn card() -> ComponentDef {
    ComponentDef::new("Card")
        .with_slot(SlotDef::required("header"))
        .with_slot(SlotDef::required("body"))
        .with_slot(SlotDef::optional("actions"))
}

fn content(content: &str, a11y: &str) -> SlotContent {
    SlotContent::new(content, a11y)
}

/// PIN (REQ-547): missing required slots are rejected while the optional
/// slot may be omitted. Discriminating: accepting "header only" or
/// rejecting "header + body" both fail here.
#[test]
fn missing_required_slot_is_rejected_but_optional_slot_is_not() {
    let def = card();

    // Both required slots present; the optional one is absent -> valid.
    let complete = SlotBindings::new()
        .supply("header", content("Title", "Card title"))
        .supply("body", content("Text", "Card body"));
    assert_eq!(def.validate_bindings(&complete), Ok(()));

    // Drop the required body: exactly one MissingRequired for "body".
    let partial = SlotBindings::new().supply("header", content("Title", "Card title"));
    let partial_errors = def
        .validate_bindings(&partial)
        .expect_err("body is required");
    assert_eq!(
        partial_errors,
        vec![SlotDiagnostic::new(
            "body",
            SlotDiagnosticKind::MissingRequired,
            1
        )],
        "only the missing required slot should be diagnosed"
    );

    // Empty bindings diagnose both required slots, in declaration order,
    // and never the optional "actions" slot.
    let empty_errors = def
        .validate_bindings(&SlotBindings::new())
        .expect_err("all required missing");
    assert_eq!(
        empty_errors,
        vec![
            SlotDiagnostic::new("header", SlotDiagnosticKind::MissingRequired, 0),
            SlotDiagnostic::new("body", SlotDiagnosticKind::MissingRequired, 1),
        ]
    );
    assert!(!empty_errors.iter().any(|e| e.slot == "actions"));

    // resolve() refuses the same invalid bindings instead of exposing them.
    assert_eq!(resolve(&def, &partial), Err(partial_errors));
}

/// PIN (REQ-547, completion condition): supplied slot content and a11y
/// names are exposed verbatim to the caller in declaration order, together
/// with the caller's state/event binding — nothing is hidden in the part.
#[test]
fn resolve_exposes_supplied_content_and_a11y_names_to_caller() {
    let def = card();
    let bindings = SlotBindings::new()
        .supply("body", content("Body text", "Message body"))
        .supply(
            "actions",
            content("Save", "Save action").with_binding("evt:save"),
        )
        .supply(
            "header",
            content("Header text", "Message title").with_binding("state:title"),
        );

    let resolved = resolve(&def, &bindings).expect("every required slot supplied");

    // Declaration order, not supply order — a caller cannot rely on the
    // order it happened to supply the slots in.
    assert_eq!(
        resolved
            .entries()
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>(),
        vec!["header", "body", "actions"]
    );
    assert_eq!(
        resolved
            .entries()
            .iter()
            .map(|s| s.required)
            .collect::<Vec<_>>(),
        vec![true, true, false]
    );

    // Content / a11y passthrough: distinct values per slot catch any mix-up.
    assert_eq!(resolved.content("header"), Some("Header text"));
    assert_eq!(resolved.content("body"), Some("Body text"));
    assert_eq!(resolved.content("actions"), Some("Save"));
    assert_eq!(resolved.a11y_name("header"), Some("Message title"));
    assert_eq!(resolved.a11y_name("body"), Some("Message body"));
    assert_eq!(resolved.a11y_name("actions"), Some("Save action"));
    assert_eq!(
        resolved.a11y_names().collect::<Vec<_>>(),
        vec!["Message title", "Message body", "Save action"]
    );

    // State/events stay connected via the caller's binding id.
    assert_eq!(resolved.binding("header"), Some(Some("state:title")));
    assert_eq!(resolved.binding("actions"), Some(Some("evt:save")));
    assert_eq!(resolved.binding("body"), Some(None));
    assert_eq!(
        resolved.get("header").unwrap().binding.as_deref(),
        Some("state:title")
    );

    // The component method and the free function agree exactly.
    assert_eq!(resolved, def.resolve(&bindings).unwrap());
}

/// PIN (REQ-547): an unsupplied optional slot is simply absent from the
/// resolved view; required slots are always present.
#[test]
fn optional_slot_absent_when_not_supplied() {
    let def = card();
    let bindings = SlotBindings::new()
        .supply("header", content("H", "Header"))
        .supply("body", content("B", "Body"));

    let resolved = def.resolve(&bindings).unwrap();
    assert_eq!(resolved.len(), 2);
    assert!(resolved.get("actions").is_none());
    assert_eq!(resolved.content("actions"), None);
    assert_eq!(resolved.a11y_name("actions"), None);
    assert_eq!(resolved.binding("actions"), None);
    assert_eq!(
        resolved
            .entries()
            .iter()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>(),
        vec!["header", "body"]
    );
}

/// PIN (REQ-547, type checking): undeclared and duplicate supplies are
/// rejected, and resolve() cannot be tricked into emitting them.
#[test]
fn unknown_and_duplicate_supplies_are_rejected() {
    let def = card();

    let unknown = SlotBindings::new()
        .supply("header", content("H", "Header"))
        .supply("body", content("B", "Body"))
        .supply("footer", content("F", "Footer"));
    assert_eq!(
        def.validate_bindings(&unknown),
        Err(vec![SlotDiagnostic::new(
            "footer",
            SlotDiagnosticKind::UnknownSlot,
            2
        )])
    );
    assert_eq!(
        def.resolve(&unknown),
        Err(vec![SlotDiagnostic::new(
            "footer",
            SlotDiagnosticKind::UnknownSlot,
            2
        )])
    );

    let duplicate = SlotBindings::new()
        .supply("header", content("H1", "First"))
        .supply("body", content("B", "Body"))
        .supply("header", content("H2", "Second"));
    assert_eq!(
        def.validate_bindings(&duplicate),
        Err(vec![SlotDiagnostic::new(
            "header",
            SlotDiagnosticKind::DuplicateSupply,
            2
        )])
    );
}

/// PIN (REQ-547): malformed declarations are diagnosed too, so slot names
/// are checked on both the definition and use side.
#[test]
fn malformed_declarations_are_diagnosed() {
    let empty = ComponentDef::new("Bad")
        .with_slot(SlotDef::required(""))
        .with_slot(SlotDef::optional(""));
    assert_eq!(
        empty.validate_declaration(),
        Err(vec![
            SlotDiagnostic::new("", SlotDiagnosticKind::EmptySlotName, 0),
            SlotDiagnostic::new("", SlotDiagnosticKind::EmptySlotName, 1),
            SlotDiagnostic::new("", SlotDiagnosticKind::DuplicateSlot, 1),
        ])
    );

    let duplicated = ComponentDef::new("Bad")
        .with_slot(SlotDef::required("header"))
        .with_slot(SlotDef::optional("header"));
    assert_eq!(
        duplicated.validate_declaration(),
        Err(vec![SlotDiagnostic::new(
            "header",
            SlotDiagnosticKind::DuplicateSlot,
            1
        )])
    );
    assert_eq!(
        duplicated.validate_bindings(&SlotBindings::new()),
        Err(vec![
            SlotDiagnostic::new("header", SlotDiagnosticKind::DuplicateSlot, 1),
            SlotDiagnostic::new("header", SlotDiagnosticKind::MissingRequired, 0),
        ])
    );
}

/// Slot declarations distinguish required from optional and expose them in
/// declaration order; diagnostics render to a useful check-time message.
#[test]
fn slot_definitions_and_diagnostics_are_introspectable() {
    let def = card();
    assert!(def.slot("header").unwrap().is_required());
    assert!(!def.slot("actions").unwrap().is_required());
    assert!(def.slot("missing").is_none());
    assert_eq!(
        def.required_slots()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>(),
        vec!["header", "body"]
    );
    assert_eq!(
        def.optional_slots()
            .map(|s| s.name.as_str())
            .collect::<Vec<_>>(),
        vec!["actions"]
    );
    assert_eq!(def.slots[0], SlotDef::required("header"));

    let bindings = SlotBindings::new()
        .supply("body", content("B", "Body"))
        .supply("header", content("H", "Header"));
    assert_eq!(bindings.len(), 2);
    assert!(!bindings.is_empty());
    assert_eq!(bindings.names().collect::<Vec<_>>(), vec!["body", "header"]);
    assert_eq!(bindings.get("header").unwrap().content, "H");

    let diagnostic = SlotDiagnostic::new("body", SlotDiagnosticKind::MissingRequired, 1);
    assert!(diagnostic.to_string().contains("body"));
    assert!(diagnostic.to_string().contains("required"));
}
