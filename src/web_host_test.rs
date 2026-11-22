//! REQ-385: static host-page contract test (target-independent).
mod host_page_tests {
    /// REQ-385: the static host page must reference the exact wasm exports
    /// this runner provides, otherwise the browser host is dead on load.
    #[test]
    fn host_page_references_the_wasm_exports() {
        let page = include_str!("../web/index.html");
        for export in ["compile_program", "js_canvas_size", "js_resize_canvas"] {
            assert!(
                page.contains(export),
                "host page must import/call wasm export `{export}`"
            );
        }
        let source = include_str!("wasm_runner.rs");
        for export in [
            "pub fn compile_program",
            "pub fn js_canvas_size",
            "pub fn js_resize_canvas",
        ] {
            assert!(source.contains(export), "runner must export `{export}`");
        }
    }
}
