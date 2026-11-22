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

    /// REQ-385: the residual piece — full `WidgetRenderer` paint on wasm — must
    /// exist as `WebHost::paint_scene` and be invoked from `init_webgpu`. A
    /// browser E2E can then assert on the returned node count / scene bounds
    /// instead of only observing adapter/device acquisition.
    #[test]
    fn full_widget_paint_is_wired_from_webgpu_init() {
        let runner = include_str!("wasm_runner.rs");
        for marker in [
            "pub fn paint_scene(",
            "view_tree_node_count(&tree.root)",
            "self.renderer",
            ".draw(",
            "crate::widgets::WidgetRenderer::new()",
            "nodes={node_count} bounds=0,0,{width}x{height}",
        ] {
            assert!(
                runner.contains(marker),
                "WebHost::paint_scene lost `{marker}`"
            );
        }
        let init_start = runner
            .find("pub async fn init_webgpu(")
            .expect("init_webgpu must exist");
        let init_body = &runner[init_start..];
        assert!(
            init_body.contains("self.paint_scene("),
            "init_webgpu must call WebHost::paint_scene"
        );
        assert!(
            init_body.contains("{paint}"),
            "init_webgpu must report the paint summary to the host page"
        );
    }
}
