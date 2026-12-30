use super::*;

#[test]
fn current_view_tree_version_matches_latest_schema_filename() {
    let current_version = ViewTree::CURRENT_VERSION;
    assert_eq!(
        current_version, 80,
        "ViewTree::CURRENT_VERSION should match the latest schema version"
    );
    let schema_str = include_str!("../../../schemas/ame-view-tree-v80.schema.json");
    let schema: serde_json::Value =
        serde_json::from_str(schema_str).expect("v80 schema JSON is valid");
    assert!(schema.is_object());
    let current_schema: serde_json::Value =
        serde_json::from_str(include_str!("../../../schemas/ame-view-tree.schema.json"))
            .expect("current schema JSON is valid");
    assert_eq!(
        current_schema, schema,
        "current schema and v80 snapshot must describe the same contract"
    );
    let progress_morph = schema["$defs"]["viewKind"]["oneOf"]
        .as_array()
        .expect("viewKind variants")
        .iter()
        .find(|variant| variant["properties"]["type"]["const"] == "progress_morph")
        .expect("progress_morph variant");
    assert_eq!(
        progress_morph["additionalProperties"],
        serde_json::json!(false),
        "progress_morph must reject unknown properties"
    );
}

#[test]
fn control_constructors_remain_available_through_view_module() {
    let _ = view::Badge("New");
    let _ = view::ColorPicker("#336699");
    let _ = view::Pagination(1, 3);
    let _ = view::Accordion("Details", View::Text("Body".to_owned()));
    let _ = view::Stepper(1.0, 0.5, 0.0, 5.0);
    let _ = view::DatePicker("2026-11-11");
    let _ = view::Slider(0.5, 0.0..=1.0);
    let _ = view::DragValue(0.5, 0.0..=1.0);
}

#[test]
fn built_tree_matches_current_json_schema_and_round_trips() {
    let tree = View::VStack(vec![
            View::HStack(vec![View::Text("Horizontal".to_owned())]),
            View::grid(
                2,
                12,
                vec![View::Text("Grid one".to_owned()), View::Text("Grid two".to_owned())],
            ),
            View::Card(vec![
                View::Title("Heading".to_owned()),
                View::Caption("Details".to_owned()),
            ]),
            View::ScrollView {
                height: 120,
                follow_bottom: false,
                scroll_to: None,
                children: vec![View::Text("Scrollable".to_owned())],
            },
            View::virtual_list(
                120,
                24,
                2,
                [(StableKey::from("row-1"), View::Text("Virtual row".to_owned()))],
            ),
            View::Text("Padded".to_owned()).padding_insets(EdgeInsets::vertical_horizontal(8, 12)),
            View::Text("Framed".to_owned()).frame(Some(180), Some(42)),
            View::Text("Constrained".to_owned())
                .layout_limits(Some(96), Some(240), Some(32), None),
            View::Text("Aligned".to_owned()).align(CrossAlignment::End),
            View::Text("Hello".to_owned()),
            View::Checkbox(CheckboxView::new("Enable sync", true).action_id("sync.changed")),
            View::Image {
                source: "data:image/png;base64,AA==".to_owned(),
                width: 16,
                height: 16,
                fit: ImageFit::Contain,
                corner_radius: None,
                tint: None,
            },
            ImageWithFit("data:image/png;base64,AA==", 20, 12, ImageFit::Cover),
            View::Svg {
                source: "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 1 1\"><circle cx=\"0.5\" cy=\"0.5\" r=\"0.5\"/></svg>".to_owned(),
                width: 24,
                height: 24,
                fit: ImageFit::Contain,
                primary: None,
                secondary: None,
            },
            SvgWithFit(
                "<svg xmlns=\"http://www.w3.org/2000/svg\" viewBox=\"0 0 1 1\"/>",
                16,
                28,
                ImageFit::Fill,
            ),
                View::TextField(
                    TextFieldView::new("draft", "Task name")
                        .change_action_id("document.title.changed")
                        .submit_action_id("document.title.submit"),
                ),
            View::TextArea(
                TextAreaView::new("First line\nSecond line", "Notes")
                    .height(220)
                    .change_action_id("note.body.changed")
                    .submit_action_id("note.body.submit"),
            ),
            View::If {
                condition: true,
                then_view: Box::new(View::VStack(vec![View::Button(
                    ButtonView::new("Save").action_id("document.save"),
                )])),
                else_view: Some(Box::new(View::Text("Hidden".to_owned()))),
            },
            for_each(
                vec![("one", "First"), ("two", "Second")],
                |item| item.0,
                |item| View::Text(item.1.to_owned()),
            ),
            View::Stepper(
                crate::view::StepperView::new(2.5, 0.5, 0.0, 10.0).action_id("amount.changed"),
            ),
            View::Accordion(
                crate::view::AccordionView::new("Details", View::Text("Body".to_owned()))
                    .expanded(true),
            ),
            View::Pagination(
                crate::view::PaginationView::new(2, 9).action_id("page.changed"),
            ),
            View::Badge(crate::view::BadgeView::new("New").tone(crate::view::BadgeTone::Primary)),
        ])
        .build()
        .expect("view builds")
        .tree;

    validate_schema(&tree);
    let json = serde_json::to_string(&tree).expect("tree serializes");
    let restored: ViewTree = serde_json::from_str(&json).expect("tree deserializes");
    assert_eq!(restored, tree);
    restored.validate_version().expect("version is supported");
    restored.validate().expect("tree invariants are valid");
    fn find(node: &ViewNode, matches: impl Fn(&ViewKind) -> bool + Copy) -> Option<&ViewNode> {
        if matches(&node.kind) {
            return Some(node);
        }
        node.children.iter().find_map(|child| find(child, matches))
    }
    let button = find(&restored.root, |kind| {
        matches!(kind, ViewKind::Button { .. })
    })
    .expect("button is present");
    let field = find(&restored.root, |kind| {
        matches!(kind, ViewKind::TextField { .. })
    })
    .expect("text field is present");
    let area = find(&restored.root, |kind| {
        matches!(kind, ViewKind::TextArea { .. })
    })
    .expect("text area is present");
    assert_eq!(restored.button_action_id(button.id), Some("document.save"));
    let checkbox = find(&restored.root, |kind| {
        matches!(kind, ViewKind::Checkbox { .. })
    })
    .expect("checkbox exists");
    assert_eq!(
        restored.checkbox_action_id(checkbox.id),
        Some("sync.changed")
    );
    let stepper = find(&restored.root, |kind| {
        matches!(kind, ViewKind::Stepper { .. })
    })
    .expect("stepper is present");
    assert_eq!(
        restored.stepper_action_id(stepper.id),
        Some("amount.changed")
    );
    let pagination = find(&restored.root, |kind| {
        matches!(kind, ViewKind::Pagination { .. })
    })
    .expect("pagination is present");
    assert_eq!(
        restored.pagination_action_id(pagination.id),
        Some("page.changed")
    );
    assert_eq!(
        restored.text_change_action_id(field.id),
        Some("document.title.changed")
    );
    assert_eq!(
        restored.text_submit_action_id(field.id),
        Some("document.title.submit")
    );
    assert_eq!(
        restored.text_change_action_id(area.id),
        Some("note.body.changed")
    );
    assert_eq!(
        restored.text_submit_action_id(area.id),
        Some("note.body.submit")
    );
}

#[test]
fn unsupported_tree_versions_are_rejected() {
    let mut tree = View::Text("hello".to_owned()).build().unwrap().tree;
    tree.version += 1;
    assert_eq!(
        tree.validate_version(),
        Err(UnsupportedViewTreeVersion {
            found: ViewTree::CURRENT_VERSION + 1,
            supported: ViewTree::CURRENT_VERSION,
        })
    );
    assert!(tree.validate().is_err());
}

#[test]
fn disabled_controls_are_explicit_in_the_shared_v46_tree() {
    let tree = View::VStack(vec![
        View::Button(ButtonView::new("Unavailable").disabled(true)),
        View::Checkbox(CheckboxView::new("Unavailable toggle", false).disabled(true)),
    ])
    .build()
    .expect("button tree builds")
    .tree;
    assert!(matches!(
        tree.root.children[0].kind,
        ViewKind::Button { disabled: true, .. }
    ));
    assert!(matches!(
        tree.root.children[1].kind,
        ViewKind::Checkbox { disabled: true, .. }
    ));
    validate_schema(&tree);
    let encoded = serde_json::to_value(&tree).expect("tree serializes");
    assert_eq!(
        encoded["root"]["children"][0]["kind"]["value"]["disabled"],
        true
    );
    assert_eq!(
        encoded["root"]["children"][1]["kind"]["value"]["disabled"],
        true
    );
}

#[test]
fn view_macro_expresses_cross_axis_alignment() {
    let tree = crate::view! {
        VStack {
            Align(End) {
                Text("Trailing")
            }
        }
    }
    .build()
    .expect("aligned view builds")
    .tree;
    assert!(matches!(
        tree.root.children[0].kind,
        ViewKind::Aligned {
            alignment: CrossAlignment::End
        }
    ));
    validate_schema(&tree);
}

#[test]
fn view_macro_expresses_disabled_buttons() {
    let tree = crate::view! {
        VStack {
            Button("Unavailable").disabled(true)
        }
    }
    .build()
    .expect("disabled button builds")
    .tree;
    assert!(matches!(
        tree.root.children[0].kind,
        ViewKind::Button { disabled: true, .. }
    ));
    validate_schema(&tree);
}

#[test]
fn view_macro_expresses_disabled_checkboxes() {
    let tree = crate::view! {
        VStack {
            Checkbox("Unavailable toggle", false).disabled(true)
        }
    }
    .build()
    .expect("disabled checkbox builds")
    .tree;
    assert!(matches!(
        tree.root.children[0].kind,
        ViewKind::Checkbox { disabled: true, .. }
    ));
    validate_schema(&tree);
}

#[test]
fn shared_tree_validation_rejects_duplicate_routing_ids_and_bad_paths() {
    let mut tree = View::VStack(vec![
        View::Text("first".into()),
        View::Text("second".into()),
    ])
    .build()
    .unwrap()
    .tree;
    tree.validate().expect("built tree validates");

    let mut duplicate_id = tree.clone();
    duplicate_id.root.children[1].id = duplicate_id.root.children[0].id;
    assert!(
        duplicate_id
            .validate()
            .unwrap_err()
            .contains("duplicate node ID")
    );

    let mut wrong_path = tree.clone();
    wrong_path.root.children[1].identity = wrong_path.root.children[0].identity.clone();
    assert!(
        wrong_path
            .validate()
            .unwrap_err()
            .contains("identity path inconsistent")
    );

    tree.root.children.pop();
    tree.validate()
        .expect("removing a subtree leaves a valid tree");
}

#[test]
fn shared_tree_validation_rejects_values_outside_runtime_contract() {
    let mut tree = View::ProgressBar(100).build().unwrap().tree;
    tree.root.kind = ViewKind::ProgressBar { value: 101 };
    assert!(tree.validate().unwrap_err().contains("progress value"));

    assert!(matches!(
        View::Button(ButtonView::new("Save").action_id("")).build(),
        Err(ViewBuildError::InvalidTree(error)) if error.contains("action IDs")
    ));

    let mut tree = View::MaxWidth {
        width: 10,
        child: Box::new(View::Text("child".into())),
    }
    .build()
    .unwrap()
    .tree;
    tree.root.identity.segments.push(NodePathSegment::Slot(0));
    assert!(tree.validate().unwrap_err().contains("root node identity"));
}

#[test]
fn shared_tree_deserialization_rejects_unknown_contract_fields() {
    let tree = View::Button(ButtonView::new("Save")).build().unwrap().tree;
    let mut encoded = serde_json::to_value(tree).unwrap();
    encoded["unexpected"] = serde_json::json!(true);
    assert!(serde_json::from_value::<ViewTree>(encoded).is_err());

    let tree = View::Button(ButtonView::new("Save")).build().unwrap().tree;
    let mut encoded = serde_json::to_value(tree).unwrap();
    encoded["root"]["kind"]["unexpected"] = serde_json::json!(true);
    assert!(serde_json::from_value::<ViewTree>(encoded).is_err());

    let tree = View::Button(ButtonView::new("Save")).build().unwrap().tree;
    let mut encoded = serde_json::to_value(tree).unwrap();
    encoded["root"]["kind"]["value"]["unexpected"] = serde_json::json!(true);
    assert!(serde_json::from_value::<ViewTree>(encoded).is_err());

    let tree = View::VStack(vec![View::Text("Child".into())])
        .build()
        .unwrap()
        .tree;
    let mut encoded = serde_json::to_value(tree).unwrap();
    encoded["root"]["children"][0]["identity"]["segments"][0]["extra"] = serde_json::json!(1);
    assert!(serde_json::from_value::<ViewTree>(encoded).is_err());
}

#[test]
fn shared_tree_null_optional_actions_match_the_schema() {
    let tree = View::Button(ButtonView::new("Save")).build().unwrap().tree;
    let mut encoded = serde_json::to_value(tree).unwrap();
    encoded["root"]["kind"]["value"]["action_id"] = serde_json::Value::Null;
    let restored: ViewTree = serde_json::from_value(encoded).unwrap();
    restored.validate().unwrap();
    validate_schema(&restored);
}

#[test]
fn view_macro_accepts_conditional_without_else() {
    let built = crate::view! {
        VStack {
            If(true) {
                Text("visible")
            }
        }
    }
    .build()
    .expect("conditional view builds");

    assert!(matches!(
        built.tree.root.children[0].kind,
        ViewKind::Conditional { .. }
    ));
    assert_eq!(built.tree.root.children[0].children.len(), 1);
}

#[test]
fn view_macro_builds_layout_limits() {
    let tree = crate::view! {
        VStack {
            LayoutLimits(Some(120), Some(360), None, Some(240)) {
                Text("constrained")
            }
        }
    }
    .build()
    .expect("tree builds");
    assert!(matches!(
        tree.tree.root.children[0].kind,
        ViewKind::LayoutLimits {
            min_width: Some(120),
            max_width: Some(360),
            min_height: None,
            max_height: Some(240)
        }
    ));
}

#[test]
fn view_macro_builds_a_grid_in_the_shared_tree() {
    let tree = crate::view! {
        Grid(columns: 2, spacing: 10) {
            Text("One")
            Text("Two")
            Text("Three")
        }
    }
    .build()
    .unwrap()
    .tree;
    assert!(matches!(
        tree.root.kind,
        ViewKind::Grid {
            columns: 2,
            spacing: 10
        }
    ));
    assert_eq!(tree.root.children.len(), 3);
    tree.validate().unwrap();
}

#[test]
fn view_macro_checkbox_callback_stays_in_rust_action_registry() {
    let called = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    let callback_state = called.clone();
    let mut built = crate::view! {
        VStack {
            Checkbox("Enable sync", false)
                .action_id("settings.sync.changed")
                .on_toggle(move |checked| {
                callback_state.store(checked, std::sync::atomic::Ordering::SeqCst);
            })
        }
    }
    .build()
    .expect("tree builds");
    let checkbox = &built.tree.root.children[0];
    assert_eq!(
        built.tree.checkbox_action_id(checkbox.id),
        Some("settings.sync.changed")
    );
    assert!(built.actions.invoke_checkbox_change(checkbox.id, true));
    assert!(called.load(std::sync::atomic::Ordering::SeqCst));
    assert!(matches!(
        checkbox.kind,
        ViewKind::Checkbox { checked: false, .. }
    ));
}

#[test]
fn duplicate_and_unsafe_numeric_keys_fail_tree_build() {
    let duplicate = View::ForEach(vec![
        (StableKey::from("same"), View::Text("a".to_owned())),
        (StableKey::from("same"), View::Text("b".to_owned())),
    ])
    .build();
    assert!(matches!(
        duplicate,
        Err(ViewBuildError::DuplicateKey { .. })
    ));

    let unsafe_key = for_each(
        [9_007_199_254_740_992_u64],
        |value| *value,
        |value| View::Text(value.to_string()),
    )
    .build();
    assert!(matches!(
        unsafe_key,
        Err(ViewBuildError::UnsafeIntegerKey { .. })
    ));

    let virtual_list = View::virtual_list(
        200,
        40,
        1,
        [(
            StableKey::from(u64::MAX),
            View::Text("unrepresentable key".to_owned()),
        )],
    )
    .build();
    assert!(matches!(
        virtual_list,
        Err(ViewBuildError::UnsafeIntegerKey { .. })
    ));
}

#[test]
fn clone_macro_captures_variables() {
    let s = "hello".to_string();
    let num = 42;
    let closure = crate::clone!(s, num => move |extra: i32| {
        format!("{s} {num} {extra}")
    });
    assert_eq!(closure(10), "hello 42 10");
    assert_eq!(s, "hello"); // Verify original variable was cloned and not moved
}

#[test]
fn table_builds_and_conforms_to_schema() {
    let columns = vec![
        TableColumn::new("ID").width(80),
        TableColumn::new("Name").width(200),
        TableColumn::new("Status"),
    ];

    let rows = (0..100).map(|i| {
        (
            StableKey::from(i as u64),
            vec![
                View::Text(format!("#{i}")),
                View::Text(format!("Item {i}")),
                View::Text("Active".to_string()),
            ],
        )
    });

    let table_view = View::table(400, 36, columns, rows);
    let built = table_view.build().expect("table builds valid view tree");
    validate_schema(&built.tree);
}

#[test]
fn horizontal_virtual_list_builds_and_conforms_to_schema() {
    let markers = vec![
        (StableKey::from(42), View::Text("Marker A".to_owned())),
        (StableKey::from(43), View::Text("Marker B".to_owned())),
    ];
    let built =
        View::horizontal_virtual_list_windowed(400, 48, 80, 1, 42, 40, "markers.source", markers)
            .build()
            .expect("horizontal virtual list builds");
    validate_schema(&built.tree);
}

#[test]
fn horizontal_virtual_list_variable_width_builds_and_conforms_to_schema() {
    // variable_width declares item_width: null; the schema must accept that
    // and the kind validator must reject nonzero item_width in that mode.
    let markers = (0..4)
        .map(|id| (StableKey::from(100 + id), View::Text(format!("{id}"))))
        .collect::<Vec<_>>();
    let built = View::horizontal_virtual_list_variable_windowed(
        300,
        48,
        1,
        1000,
        400,
        "markers.source",
        markers,
    )
    .build()
    .expect("variable-width horizontal virtual list builds");
    validate_schema(&built.tree);
    assert!(matches!(
        built.tree.root.kind,
        crate::view::ViewKind::HorizontalVirtualList {
            item_width: None,
            variable_width: true,
            ..
        }
    ));
}

#[test]
fn navigation_item_builds_and_conforms_to_schema() {
    let icon = View::Text("icon".to_owned());
    let item = View::navigation_item("Home", icon, 240, true, "sidebar", "home", "go_home");
    let built = item.build().expect("navigation item builds");
    validate_schema(&built.tree);
}

#[test]
fn breadcrumb_builds_and_navigates() {
    let breadcrumb = crate::view::Breadcrumb(
        vec![
            crate::view::BreadcrumbItem::new("Home", "/"),
            crate::view::BreadcrumbItem::new("Settings", "/settings"),
            crate::view::BreadcrumbItem::new("Profile", "/settings/profile"),
        ],
        "navigate",
    );
    let built = breadcrumb
        .build()
        .expect("breadcrumb builds valid view tree");
    validate_schema(&built.tree);
}

#[test]
fn app_hero_launcher_builds_and_conforms_to_schema() {
    let hero = crate::view::AppHeroLauncher(
        "Kagari Studio",
        "Next-generation VFX & motion graphics editor",
        vec![
            crate::view::HeroAction::primary("新規プロジェクト", "project.new"),
            crate::view::HeroAction::secondary("プロジェクトを開く...", "project.open"),
        ],
        vec![crate::view::HeroLink::new(
            "素材からコンポジションを作成...",
            "project.import_media",
        )],
    );
    let built = hero.build().expect("hero launcher builds valid view tree");
    validate_schema(&built.tree);
}

#[test]
fn menu_bar_builds_and_conforms_to_schema() {
    let menu_bar = crate::view::MenuBar(vec![
        crate::view::MenuBarMenu::new(
            "ファイル(F)",
            vec![
                crate::view::MenuBarItem::new("新規...", "file.new").shortcut("Ctrl+N"),
                crate::view::MenuBarItem::new("開く...", "file.open").shortcut("Ctrl+O"),
                crate::view::MenuBarItem::new("保存", "file.save")
                    .shortcut("Ctrl+S")
                    .disabled(true),
            ],
        ),
        crate::view::MenuBarMenu::new(
            "編集(E)",
            vec![
                crate::view::MenuBarItem::new("元に戻す", "edit.undo").shortcut("Ctrl+Z"),
                crate::view::MenuBarItem::new("やり直す", "edit.redo").shortcut("Ctrl+Y"),
            ],
        ),
    ]);
    let built = menu_bar.build().expect("menu bar builds valid view tree");
    validate_schema(&built.tree);
}

#[test]
fn tree_view_builds_and_conforms_to_schema() {
    let tree = crate::view::TreeView(
        vec![
            crate::view::TreeNode::branch(
                "src",
                "src",
                vec![
                    crate::view::TreeNode::leaf("main.rs", "main.rs").icon("📄"),
                    crate::view::TreeNode::leaf("lib.rs", "lib.rs").icon("📄"),
                ],
            ),
            crate::view::TreeNode::leaf("Cargo.toml", "Cargo.toml").icon("⚙️"),
        ],
        vec!["src"],
        400,
        28,
        "tree.toggle",
        "tree.select",
    );
    let built = tree.build().expect("tree view builds valid view tree");
    validate_schema(&built.tree);
}

#[test]
fn opacity_declarative_and_macro_builds() {
    let view_fade = View::Text("Hello".to_string()).fade_in(300, Easing::EaseInOut);
    let built = View::from(view_fade).build().expect("fade_in builds");
    validate_schema(&built.tree);

    let v = crate::view! {
        VStack {
            Opacity(0.5, animate: (250, Easing::EaseOut)) {
                Text("Animated Opacity")
            }
            Opacity(0.8) {
                Text("Static Opacity")
            }
        }
    };
    let built_macro = v.build().expect("macro opacity builds");
    validate_schema(&built_macro.tree);
}

/// REQ-500 pin: an over-limit `ForEach` must be diagnosed at build time
/// instead of allocating an unbounded number of view nodes/IDs. If the cap is
/// removed, the `unwrap_err` below panics because the tree builds fine.
#[test]
fn foreach_expansion_beyond_the_safety_cap_is_diagnosed() {
    let over_limit = (0..=crate::cap_policy::MAX_FOR_ENTRIES)
        .map(|index| (StableKey::from(index as u64), View::Text(index.to_string())))
        .collect();
    let error = View::ForEach(over_limit)
        .build()
        .err()
        .expect("cap applies");
    assert!(matches!(error, ViewBuildError::InvalidTree(_)), "{error}");
    let rendered = error.to_string();
    assert!(rendered.contains("safety cap"), "{rendered}");
    assert!(
        rendered.contains(&(crate::cap_policy::MAX_FOR_ENTRIES + 1).to_string()),
        "{rendered}"
    );

    // Exactly at the cap remains legal (guards against an off-by-one cap).
    let at_limit = (0..crate::cap_policy::MAX_FOR_ENTRIES)
        .map(|index| (StableKey::from(index as u64), View::Text(index.to_string())))
        .collect();
    assert!(View::ForEach(at_limit).build().is_ok());
}
