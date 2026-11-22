//! REQ-499 tests: Markdown link targets are scheme-allowlisted at lowering
//! time, so a disallowed target can never reach the host as a Link span (and
//! therefore can never produce an open/navigation event).

use super::*;

fn lowered(source: &str) -> Vec<TextSpan> {
    parse_markdown_spans(source).expect("lowers to spans")
}

#[test]
fn req499_helper_allows_only_http_and_https_with_authority() {
    for allowed in [
        "https://example.com",
        "http://example.com/path?q=1",
        "HTTPS://EXAMPLE.COM",
        "HtTp://example.com/#frag",
    ] {
        assert!(
            is_allowed_link_target(allowed),
            "expected allowed target: {allowed}"
        );
    }

    for blocked in [
        "javascript:alert(1)",
        "JAVASCRIPT:alert(1)",
        "JavaScript://alert(1)",
        "file:///etc/passwd",
        "data:text/html,<script>alert(1)</script>",
        "vbscript:msgbox(1)",
        "  https://example.com",
        "\thttps://example.com",
        "https ://example.com",
        "https:example.com",
        "https://",
        "//example.com",
        "docs/page.html",
        "#section",
        "?q=1",
        "",
    ] {
        assert!(
            !is_allowed_link_target(blocked),
            "expected blocked target: {blocked}"
        );
    }
}

#[test]
fn req499_pin_javascript_link_is_plain_https_link_is_link() {
    // Discriminating pin: bypassing the guard in `parse_markdown_spans` makes
    // the first assertion fail (the label becomes a Link with a target).
    let dangerous = lowered("[run](javascript:evil)");
    assert_eq!(dangerous.len(), 1, "one span for the dangerous label");
    assert_eq!(dangerous[0].text, "run");
    assert_eq!(
        dangerous[0].style,
        TextSpanStyle::Plain,
        "javascript: links must not be Link spans"
    );
    assert_eq!(
        dangerous[0].target, None,
        "javascript: links must carry no openable target"
    );

    let safe = lowered("[docs](https://example.com)");
    assert_eq!(safe.len(), 1, "one span for the safe label");
    assert_eq!(safe[0].text, "docs");
    assert_eq!(safe[0].style, TextSpanStyle::Link);
    assert_eq!(safe[0].target.as_deref(), Some("https://example.com"));
}

#[test]
fn req499_pin_end_to_end_compile_lowers_scheme_allowlist() {
    let runtime = crate::lang::compile(
        "req499.ame",
        r#"
app Req499 {
  window { title: "Req499" size: 400, 200 min_size: 200, 100 }
  view {
    Markdown("[run](javascript:evil) [docs](https://example.com)")
  }
}
"#,
    )
    .expect("compiles");
    let tree = runtime.view_tree().expect("lowers to a view tree");

    fn collect(node: &crate::view::ViewNode, spans: &mut Vec<TextSpan>) {
        if let crate::view::ViewKind::Markdown { spans: found } = &node.kind {
            spans.extend(found.iter().cloned());
        }
        for child in &node.children {
            collect(child, spans);
        }
    }
    let mut spans = Vec::new();
    collect(&tree.root, &mut spans);

    assert!(
        spans
            .iter()
            .all(|span| span.target.as_deref() != Some("javascript:evil")),
        "no lowered span may carry a javascript: target: {spans:?}"
    );
    assert!(
        spans.iter().any(|span| {
            span.style == TextSpanStyle::Link
                && span.target.as_deref() == Some("https://example.com")
        }),
        "a genuine https: link must remain a Link span: {spans:?}"
    );
}
