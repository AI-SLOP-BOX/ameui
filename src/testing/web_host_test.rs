//! REQ-385: static host-page contract test (target-independent).
mod host_page_tests {
    /// REQ-385: the static host page must reference the exact wasm exports
    /// this runner provides, otherwise the browser host is dead on load.
    #[test]
    fn host_page_references_the_wasm_exports() {
        let page = include_str!("../../web/index.html");
        for export in ["WebHost", "js_canvas_size", "js_resize_canvas"] {
            assert!(
                page.contains(export),
                "host page must import/call wasm export `{export}`"
            );
        }
        let source = include_str!("../web/wasm_runner/mod.rs");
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
        let page = include_str!("../../web/index.html");
        assert!(
            page.contains("init_webgpu("),
            "host page must invoke WebHost.init_webgpu()"
        );

        let runner = format!(
            "{}{}",
            include_str!("../web/wasm_runner/mod.rs"),
            include_str!("../web/wasm_runner/gpu.rs")
        );
        for marker in [
            "pub async fn init_webgpu(",
            "BROWSER_WEBGPU",
            "request_device(",
            "struct WebGpuState",
            "gpu: Option<WebGpuState>",
            "vello::Renderer::new(",
            "render_to_texture(",
            "get_current_texture(",
            "self.blitter",
            ".copy(",
            ".present(",
        ] {
            assert!(
                runner.contains(marker),
                "WebGPU present path lost `{marker}`"
            );
        }
        assert!(
            !runner.contains("let _ = scene;") && !runner.contains("let _ = device;"),
            "WebGPU init must retain and present its scene instead of dropping it"
        );

        // The wasm browser host cannot spawn the native parser worker or the
        // native asset-decode threads. Both guards are part of the fix.
        let compile = include_str!("../lang/compile.rs");
        assert!(
            compile.contains("target_arch = \"wasm32\""),
            "wasm inline parser branch lost"
        );
        let pool = include_str!("../widgets/state/state_types.rs");
        assert!(
            pool.contains("not(target_arch = \"wasm32\")"),
            "wasm thread guard lost"
        );
    }

    /// REQ-385: the full `WidgetRenderer` paint path must feed the scene that
    /// `init_webgpu` presents, not a separate hardcoded baseline scene. A
    /// browser E2E can then assert on the returned node count / scene bounds
    /// and the presented canvas frame.
    #[test]
    fn full_widget_paint_is_wired_from_webgpu_init() {
        let runner = include_str!("../web/wasm_runner/mod.rs");
        for marker in [
            "pub fn paint_scene(",
            "pub fn register_font(",
            "fn record_scene(",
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
            init_body.contains("self.record_scene("),
            "init_webgpu must render the widget scene via record_scene"
        );
        assert!(
            init_body.contains("present_scene("),
            "init_webgpu must present the recorded scene to the surface"
        );
        assert!(
            init_body.contains("{paint}"),
            "init_webgpu must report the paint summary to the host page"
        );
        assert!(
            init_body.contains("presented={}"),
            "init_webgpu must report whether the frame was presented"
        );
    }

    /// REQ-385: the host page resize path reconfigured the retained surface, and
    /// `tools/webgpu_smoke.py` rejects missing draws, blank canvases, and JS panics.
    #[test]
    fn web_host_resize_and_smoke_script_are_hardened() {
        let runner = include_str!("../web/wasm_runner/mod.rs");
        let resize_start = runner
            .find("pub fn resize(")
            .expect("WebHost::resize must exist");
        let resize_body = &runner[resize_start..];
        assert!(
            resize_body.contains("gpu.resize("),
            "WebHost::resize must reconfigure the retained WebGPU surface"
        );

        let smoke = include_str!("../../tools/webgpu_smoke.py");
        for marker in [
            "pageerror",
            "AMEUI PANIC:",
            "draws=",
            "presented=1",
            "server_address[1]",
        ] {
            assert!(smoke.contains(marker), "webgpu_smoke.py lost `{marker}`");
        }
        assert!(
            !smoke.contains("8791"),
            "webgpu_smoke.py must not hardcode a port"
        );
    }

    /// Logical viewport extents must stay inside the same supported range as
    /// the clamped physical framebuffer size (#2931 leftovers).
    #[test]
    fn web_host_clamps_logical_viewport_extents() {
        let runner = include_str!("../web/wasm_runner/mod.rs");
        let resize_start = runner.find("pub fn resize(").expect("resize must exist");
        let resize_body = &runner[resize_start..];
        assert!(
            resize_body.contains("clamp_viewport_dimension(logical_width)")
                && resize_body.contains("clamp_viewport_dimension(logical_height)"),
            "WebHost::resize must clamp the stored logical viewport"
        );

        let size_start = runner
            .find("pub fn logical_canvas_size(")
            .expect("logical_canvas_size must exist");
        let size_end = size_start
            + runner[size_start..]
                .find("\n}")
                .expect("logical_canvas_size body must end");
        let size_body = &runner[size_start..size_end];
        assert!(
            size_body.contains("clamp_web_dimension(w.round().max(1.0))")
                && size_body.contains("clamp_web_dimension(h.round().max(1.0))"),
            "logical_canvas_size must clamp bounding-rect dimensions"
        );

        let canvas_start = runner
            .find("pub fn resize_canvas(")
            .expect("resize_canvas must exist");
        let canvas_body = &runner[canvas_start..];
        assert!(
            canvas_body.contains("clamp_viewport_dimension(logical_width)")
                && canvas_body.contains("clamp_viewport_dimension(logical_height)"),
            "resize_canvas must clamp logical extents before CSS and physical sizing"
        );
    }

    /// The host page and starter must keep the full browser input surface
    /// wired (text insertion, clipboard, pointer capture, focus, teardown), and
    /// `resize` / teardown must not regress to the CSS-pinning or leaked-GPU
    /// paths found in the mobile/web host audit.
    #[test]
    fn web_host_input_and_lifecycle_are_wired() {
        let page = include_str!("../../web/index.html");
        for marker in [
            "beforeinput",
            "clipboard_copy()",
            "clipboard_cut()",
            "clipboard_paste(",
            "setPointerCapture(",
            "ameHost?.focus()",
            "pagehide",
            "disposeHost()",
            "key_composed(",
        ] {
            assert!(page.contains(marker), "web/index.html lost `{marker}`");
        }

        let starter = include_str!("../../examples/web_starter/web/index.html");
        for marker in ["deltaMode", "pagehide", "free()"] {
            assert!(starter.contains(marker), "web starter lost `{marker}`");
        }
        let comp_start = starter
            .find("compositionend")
            .expect("starter must handle compositionend");
        let comp_body = &starter[comp_start..];
        let clear = comp_body
            .find("ime_preedit('', undefined, undefined)")
            .expect("compositionend must clear the preedit before committing");
        let commit = comp_body
            .find("ime_commit(")
            .expect("compositionend must commit the composition");
        assert!(clear < commit, "preedit must be cleared before ime_commit");

        let runner = include_str!("../web/wasm_runner/mod.rs");
        for marker in [
            "resize_should_write_css_style(",
            "self.renderer.edit_key(",
            "self.renderer.move_focus(",
            "AmeEvent::CheckboxChanged",
            "ActionKind::CheckboxChange",
            "self.gpu = None;",
        ] {
            assert!(runner.contains(marker), "WebHost lost `{marker}`");
        }
        let commit_start = runner
            .find("pub fn ime_commit(")
            .expect("ime_commit must exist");
        let commit_body = &runner[commit_start..];
        let commit_end = commit_body
            .find("\n    }")
            .map(|index| &commit_body[..index])
            .unwrap_or(commit_body);
        assert!(
            commit_end.contains("self.renderer.cancel_preedit()"),
            "ime_commit must discard transient preedit before inserting composition data"
        );
        assert!(
            !commit_end.contains("commit_preedit("),
            "ime_commit must not commit a stale preedit snapshot"
        );

        let dispose_start = runner.find("pub fn dispose(").expect("dispose must exist");
        let dispose_body = &runner[dispose_start..];
        assert!(
            dispose_body.contains("self.gpu = None;"),
            "dispose must release retained WebGPU state"
        );
    }

    #[test]
    fn web_starter_only_calls_exported_web_host_methods() {
        let starter = include_str!("../../examples/web_starter/web/index.html");
        let runner = include_str!("../web/wasm_runner/mod.rs");
        for method in [
            "dispose",
            "text_input",
            "clipboard_copy",
            "clipboard_cut",
            "clipboard_paste",
            "focus",
            "file_drag_enter",
            "file_drag_exit",
            "file_drop",
            "pointer_cancel",
            "ime_preedit",
            "ime_commit",
            "blur",
            "wheel",
            "pointer",
            "pointer_move",
        ] {
            assert!(starter.contains(&format!("ameHost.{method}(")));
            assert!(
                runner.contains(&format!("pub fn {method}(")),
                "WebHost must export `{method}`"
            );
        }
    }
}
