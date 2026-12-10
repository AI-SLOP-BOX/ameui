//! Public reachability proof for `deep_link`: an EXTERNAL crate can parse an
//! `ame://` URL, build the App event, and name the App hook — the capability is
//! no longer trapped inside its own module's unit tests.

use ame_ui::deep_link::{AME_SCHEME, DeepLink, parse_ame_deep_link};
use ame_ui::event::AmeEvent;

#[test]
fn external_host_can_parse_and_wrap_an_ame_deep_link() {
    assert_eq!(AME_SCHEME, "ame");
    let link: DeepLink =
        parse_ame_deep_link("ame://open/file?name=readme.txt").expect("valid ame:// URL parses");
    assert_eq!(link.scheme, "ame");
    assert_eq!(link.host, "open");
    assert_eq!(link.path, "/file");
    assert!(
        link.query
            .iter()
            .any(|(k, v)| k == "name" && v == "readme.txt")
    );

    // The parsed link can be wrapped into the real App event from outside.
    let event = AmeEvent::DeepLink(link.clone());
    match event {
        AmeEvent::DeepLink(got) => assert_eq!(got.raw, link.raw),
        _ => panic!("DeepLink event variant did not round-trip"),
    }
}

#[test]
fn malformed_or_wrong_scheme_is_rejected_externally() {
    assert!(parse_ame_deep_link("not a url").is_err());
    assert!(parse_ame_deep_link("https://example.com").is_err());
}
