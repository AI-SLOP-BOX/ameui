use super::*;

#[test]
fn preserves_exact_mime_types_for_android_filters() {
    let png = [FileDialogFilter {
        name: "PNG".into(),
        extensions: vec!["png".into()],
    }];
    assert_eq!(android_mime_type_for_filters(&png), "image/png");
    assert_eq!(
        android_exact_mime_types_for_filters(&png),
        vec!["image/png"]
    );

    let mixed = [FileDialogFilter {
        name: "Docs".into(),
        extensions: vec!["png".into(), "pdf".into()],
    }];
    assert_eq!(android_mime_type_for_filters(&mixed), "*/*");
    assert_eq!(
        android_exact_mime_types_for_filters(&mixed),
        vec!["image/png", "application/pdf"]
    );

    let json = [FileDialogFilter {
        name: "JSON".into(),
        extensions: vec![".JSON".into()],
    }];
    assert_eq!(android_mime_type_for_filters(&json), "application/json");

    let unknown = [FileDialogFilter {
        name: "Unknown".into(),
        extensions: vec!["xyz".into()],
    }];
    assert_eq!(android_mime_type_for_filters(&unknown), "*/*");
    assert_eq!(android_mime_type_for_filters(&[]), "*/*");
}

#[test]
fn exact_and_spec_mime_mappings_agree_for_document_extensions() {
    for (ext, expected) in [
        ("md", "text/markdown"),
        ("toml", "application/toml"),
        ("yaml", "application/yaml"),
        ("yml", "application/yaml"),
    ] {
        let filters = [FileDialogFilter {
            name: ext.into(),
            extensions: vec![ext.into()],
        }];
        assert_eq!(android_mime_spec_for_filters(&filters), (expected, vec![]));
        assert_eq!(
            android_exact_mime_types_for_filters(&filters),
            vec![expected]
        );
        assert_eq!(android_mime_type_for_filters(&filters), expected);
    }

    let mixed = [FileDialogFilter {
        name: "Text".into(),
        extensions: vec!["md".into(), "toml".into()],
    }];
    assert_eq!(
        android_mime_spec_for_filters(&mixed),
        ("text/*", vec!["text/markdown", "application/toml"])
    );
    assert_eq!(
        android_mime_type_for_filters(&mixed),
        "text/*",
        "mixed exact MIME types within one category must widen to the category"
    );
}
