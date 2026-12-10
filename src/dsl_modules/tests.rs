use super::*;
use std::collections::BTreeMap;

fn user_card() -> ComponentSignature {
    ComponentSignature::new("UserCard")
        .with_arg(ArgDef::required("user", ArgType::Record("User".into())))
        .with_arg(ArgDef::required(
            "tags",
            ArgType::List(Box::new(ArgType::Record("Tag".into()))),
        ))
        .with_arg(ArgDef::optional("title", ArgType::String, "\"User\""))
}

fn complete_supply() -> BTreeMap<String, ArgType> {
    let mut supplied = BTreeMap::new();
    supplied.insert("user".to_owned(), ArgType::Record("User".into()));
    supplied.insert(
        "tags".to_owned(),
        ArgType::List(Box::new(ArgType::Record("Tag".into()))),
    );
    supplied
}

/// PIN (REQ-172): cycles are rejected with the closed path and a reason,
/// without mutating the graph or permitting a topological order.
#[test]
fn import_cycle_is_rejected_with_reason_and_leaves_graph_intact() {
    let a = ModulePath::new("ui/a.ame").unwrap();
    let b = ModulePath::new("ui/b.ame").unwrap();
    let c = ModulePath::new("ui/c.ame").unwrap();
    let mut graph = ImportGraph::new();
    graph.add_import(&a, &b).unwrap();
    graph.add_import(&b, &c).unwrap();
    assert!(graph.detect_cycle().is_none(), "acyclic chain must pass");
    graph.add_import(&c, &a).unwrap();
    let cycle = graph.detect_cycle().expect("a -> b -> c -> a is a cycle");
    assert_eq!(
        cycle.path,
        vec!["ui/a.ame", "ui/b.ame", "ui/c.ame", "ui/a.ame"]
    );
    assert!(cycle.reason.contains("import cycle detected"));
    assert!(cycle.reason.contains("ui/b.ame"));
    assert!(cycle.to_string().contains("ui/c.ame"));
    assert!(graph.resolve_order().is_err());
    assert_eq!(graph.modules().count(), 3, "rejecting is non-destructive");

    let mut self_loop = ImportGraph::new();
    self_loop.add_import(&a, &a).unwrap();
    assert_eq!(
        self_loop.detect_cycle().unwrap().path,
        vec!["ui/a.ame", "ui/a.ame"]
    );
}

/// Specifier resolution and dependency-first ordering (REQ-172), plus the
/// small REQ-182/184/175 descriptors, stay pure and discriminating.
#[test]
fn specifiers_ordering_and_descriptors_are_pinned() {
    let app = ModulePath::new("ui/app.ame").unwrap();
    assert_eq!(
        resolve_import(&app, "./components/header.ame")
            .unwrap()
            .as_str(),
        "ui/components/header.ame"
    );
    assert_eq!(
        resolve_import(&app, "../theme.ame").unwrap().as_str(),
        "theme.ame"
    );
    assert_eq!(
        resolve_import(&app, "row.ame").unwrap().as_str(),
        "ui/row.ame"
    );
    assert!(resolve_import(&app, "../../escape.ame").is_err());
    assert!(ModulePath::new("../x.ame").is_err());

    let theme = ModulePath::new("theme.ame").unwrap();
    let mut acyclic = ImportGraph::new();
    acyclic.add_import(&app, &theme).unwrap();
    let order: Vec<String> = acyclic
        .resolve_order()
        .unwrap()
        .into_iter()
        .map(|p| p.as_str().to_owned())
        .collect();
    assert_eq!(order, vec!["theme.ame", "ui/app.ame"], "deps come first");
    assert_eq!(acyclic.imports_of("ui/app.ame"), vec!["theme.ame"]);

    let wildcard = ActionSignature::wildcard();
    assert!(wildcard.accepts(None));
    assert!(wildcard.accepts(Some(&ArgType::Record("User".into()))));
    let bool_action = ActionSignature::expecting(ArgType::Bool);
    assert!(bool_action.accepts(Some(&ArgType::Bool)));
    assert!(!bool_action.accepts(Some(&ArgType::String)));
    assert!(!bool_action.accepts(None));

    assert!(!SemicolonPolicy::Required.accepts(false, true));
    assert!(SemicolonPolicy::Optional.accepts(false, true));
    assert!(!SemicolonPolicy::AutoInsert.accepts(false, true));
}

/// PIN (REQ-173): composite `Record`/`List` args are accepted, omitted
/// optional args bind to defaults, and bad supplies are diagnosed.
#[test]
fn composite_args_are_accepted_and_defaults_are_applied() {
    let resolved = user_card().resolve(&complete_supply()).unwrap();
    assert_eq!(resolved.len(), 3);
    assert_eq!(
        resolved
            .entries()
            .iter()
            .map(|arg| arg.name.as_str())
            .collect::<Vec<_>>(),
        vec!["user", "tags", "title"]
    );
    assert_eq!(
        resolved.effective_type("tags"),
        Some(&ArgType::List(Box::new(ArgType::Record("Tag".into()))))
    );
    assert_eq!(
        resolved.get("title").unwrap().source,
        ArgSource::Default("\"User\"".into())
    );
    assert_eq!(
        resolved.defaulted().collect::<Vec<_>>(),
        vec![("title", "\"User\"")]
    );
    assert_eq!(resolved.get("user").unwrap().source, ArgSource::Supplied);

    let sig = user_card();
    let mut partial = BTreeMap::new();
    partial.insert("user".to_owned(), ArgType::Record("User".into()));
    assert_eq!(
        sig.resolve(&partial),
        Err(vec![ArgDiagnostic::new(
            "tags",
            ArgDiagnosticKind::MissingRequired,
            1,
            ""
        )])
    );
    let mut bad = complete_supply();
    bad.insert("extra".to_owned(), ArgType::Int);
    bad.insert("user".to_owned(), ArgType::String);
    assert_eq!(
        sig.resolve(&bad),
        Err(vec![
            ArgDiagnostic::new("extra", ArgDiagnosticKind::UnknownArg, 0, ""),
            ArgDiagnostic::new(
                "user",
                ArgDiagnosticKind::TypeMismatch,
                2,
                "expected Record(User), found String"
            ),
        ])
    );
    assert!(
        sig.resolve(&bad).unwrap_err()[1]
            .to_string()
            .contains("Record(User), found String")
    );

    let malformed = ComponentSignature::new("Bad")
        .with_arg(ArgDef::required("x", ArgType::Int))
        .with_arg(ArgDef::required("x", ArgType::Int));
    assert_eq!(
        malformed.validate_declaration(),
        Err(vec![ArgDiagnostic::new(
            "x",
            ArgDiagnosticKind::DuplicateArg,
            1,
            ""
        )])
    );
}

/// PIN (REQ-183): escaped braces render literally, substituted values are
/// never re-parsed, and unknown/invalid placeholders are diagnosed.
#[test]
fn placeholders_substitute_with_escaping_and_report_unknown() {
    let template = Template::new("Hi {name}, count={count}, {{x}} and }}").unwrap();
    assert_eq!(template.placeholder_names(), vec!["name", "count"]);
    let mut values = BTreeMap::new();
    values.insert("name".to_owned(), "{injected}".to_owned());
    values.insert("count".to_owned(), "3".to_owned());
    assert_eq!(
        template.substitute(&values).unwrap(),
        "Hi {injected}, count=3, {x} and }",
        "escaped braces render literally and values are not re-parsed"
    );
    assert!(
        template
            .substitute_with(|n| if n == "name" {
                Some("Ame".into())
            } else {
                None
            })
            .is_err()
    );
    assert_eq!(
        template
            .substitute_with(|name| Some(name.to_owned()))
            .unwrap(),
        "Hi name, count=count, {x} and }"
    );

    assert!(Template::new("Hi {name").is_err());
    assert!(Template::new("Hi } there").is_err());
    assert!(Template::new("Hi {}").is_err());
    assert!(Template::new("Hi {bad-name}").is_err());
    assert!(Delimiters::new('{', '{').is_err());

    let dotted = Template::new("{task.title}").unwrap();
    assert_eq!(dotted.placeholder_names(), vec!["task.title"]);
    let mut dotted_values = BTreeMap::new();
    dotted_values.insert("task.title".to_owned(), "Ship".to_owned());
    assert_eq!(dotted.substitute(&dotted_values).unwrap(), "Ship");

    let custom =
        Template::with_delimiters("Hello <name>!", Delimiters::new('<', '>').unwrap()).unwrap();
    let mut custom_values = BTreeMap::new();
    custom_values.insert("name".to_owned(), "Ame".to_owned());
    assert_eq!(custom.substitute(&custom_values).unwrap(), "Hello Ame!");
    assert_eq!(custom.delimiters(), Delimiters::new('<', '>').unwrap());
}
