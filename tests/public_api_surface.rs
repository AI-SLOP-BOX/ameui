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
