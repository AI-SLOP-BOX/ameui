//! #3168: the crate root must keep a small, tiered public surface. Internal
//! pure-slice modules live under the hidden `unstable` tier instead of being
//! declared flat at the root.

#[test]
fn root_pub_mod_count_stays_below_budget() {
    let lib = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"))
        .expect("read src/lib.rs");
    let pub_mods = lib
        .lines()
        .filter(|line| line.starts_with("pub mod "))
        .count();
    assert!(
        pub_mods <= 60,
        "src/lib.rs exposes {pub_mods} root `pub mod`s; keep internal modules under `unstable`"
    );
    assert!(lib.contains("pub mod unstable;"), "hidden unstable tier must exist");
}

#[test]
fn unstable_tier_keeps_moved_modules_addressable() {
    let unstable = std::fs::read_to_string(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/src/unstable/mod.rs"
    ))
    .expect("read src/unstable/mod.rs");
    let modules = unstable
        .lines()
        .filter(|line| line.starts_with("pub mod "))
        .count();
    assert!(modules >= 50, "expected the pure-slice modules in `unstable`");
}

fn items_hidden_by_doc_attribute(lib: &str) -> Vec<String> {
    let lines: Vec<&str> = lib.lines().collect();
    let mut hidden = Vec::new();
    for (index, line) in lines.iter().enumerate() {
        let item = line.trim();
        if !(item.starts_with("pub mod ") || item.starts_with("pub use ")) {
            continue;
        }
        let mut cursor = index;
        let mut doc_hidden = false;
        while cursor > 0 {
            cursor -= 1;
            let candidate = lines[cursor].trim();
            if candidate.is_empty() || candidate.starts_with("//") {
                continue;
            }
            if candidate.starts_with("#[") {
                if candidate == "#[doc(hidden)]" {
                    doc_hidden = true;
                }
                continue;
            }
            break;
        }
        if doc_hidden {
            hidden.push(item.to_owned());
        }
    }
    hidden
}

#[test]
fn dangling_doc_hidden_attributes_do_not_hide_public_items() {
    let lib = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/src/lib.rs"))
        .expect("read src/lib.rs");
    let hidden = items_hidden_by_doc_attribute(&lib);
    for public_item in [
        "pub use infra::cap_policy;",
        "pub mod ink_canvas;",
        "pub use window::notification;",
    ] {
        assert!(
            !hidden.iter().any(|item| item == public_item),
            "{public_item} must stay documented; a dangling #[doc(hidden)] from a moved module is hiding it"
        );
    }
}
