//! E2E regression: `virtual_list_sort_filter.ame` used to panic while lowering
//! (`range end index 4 out of range for slice of length 3`) because a stale
//! requested range was not clamped to the filtered row count.

#[test]
fn virtual_list_filter_with_stale_range_does_not_panic() {
    let mut runtime =
        ame_ui::lang::compile_file("examples/virtual_list_filters/virtual_list_sort_filter.ame")
            .expect("example compiles");
    runtime.set_virtual_list_size("layers", 3);
    let tree = runtime.view_tree().expect("lowers without panic");
    assert!(!tree.root.children.is_empty());
}
