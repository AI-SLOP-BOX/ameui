//! REQ-385: static host-page contract test (target-independent).
mod host_page_tests {
    /// REQ-385: the static host page must reference the exact wasm exports
    /// this runner provides, otherwise the browser host is dead on load.
    #[test]
    fn host_page_references_the_wasm_exports() {
        let page = include_str!("../web/index.html");
        for export in ["WebHost", "js_canvas_size", "js_resize_canvas"] {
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

    /// REQ-385: the WebGPU present path and its wasm compatibility fixes must
    /// stay wired. Removing any of these markers is a regression the CI pin
    /// catches even though the real browser E2E needs headless Chromium.
    #[test]
    fn webgpu_present_path_is_wired() {
        let page = include_str!("../web/index.html");
        assert!(
            page.contains("init_webgpu("),
            "host page must invoke WebHost.init_webgpu()"
        );

        let runner = include_str!("wasm_runner.rs");
        for marker in [
            "pub async fn init_webgpu(",
            "BROWSER_WEBGPU",
            "request_device(",
            "scene.fill(",
        ] {
            assert!(
                runner.contains(marker),
                "WebGPU present path lost `{marker}`"
            );
        }

        // The wasm browser host cannot spawn the native parser worker or the
        // native asset-decode threads. Both guards are part of the fix.
        let compile = include_str!("lang/compile.rs");
        assert!(
            compile.contains("target_arch = \"wasm32\""),
            "wasm inline parser branch lost"
        );
        let pool = include_str!("widgets/state_types.rs");
        assert!(
            pool.contains("not(target_arch = \"wasm32\")"),
            "wasm thread guard lost"
        );
    }
}
