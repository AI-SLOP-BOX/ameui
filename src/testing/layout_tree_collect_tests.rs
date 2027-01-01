use super::{CURSOR_CACHE_LEN, intern_custom_cursor};

#[test]
fn interned_cursor_names_are_stable_and_bounded() {
    let first = intern_custom_cursor("pointer");
    let second = intern_custom_cursor("pointer");
    assert_eq!(first, "custom:pointer");
    assert!(std::ptr::eq(first, second));

    for index in 0..200 {
        let name = format!("cursor-{index}");
        assert_eq!(intern_custom_cursor(&name), format!("custom:{name}"));
    }
    let cache_len = super::CURSOR_CACHE_LEN.load(std::sync::atomic::Ordering::Relaxed);
    assert!(cache_len <= 64, "cursor cache grew to {cache_len}");
}
