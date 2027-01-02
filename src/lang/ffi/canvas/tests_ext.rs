use super::*;

#[test]
fn canvas_ellipse_and_triangle_render_and_clip() {
    // SAFETY: test drives the exported canvas C ABI with handles from `ame_canvas_new` and command buffers sized to the arrays, freeing the canvas before returning.
    unsafe {
        let canvas = ame_canvas_new(16, 16);
        assert!(!canvas.is_null());
        assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

        let cmds = [
            // Filled red ellipse centered at (4, 8) with rx=3, ry=5
            AmeDrawCmd {
                kind: AME_DRAW_ELLIPSE,
                color_rgba: 0xFF00_00FF,
                p: [4.0, 8.0, 3.0, 5.0, 0.0, 0.0],
            },
            // Stroked green ellipse centered at (11, 8) with rx=4, ry=5, thickness=1.5
            AmeDrawCmd {
                kind: AME_DRAW_ELLIPSE_OUTLINE,
                color_rgba: 0x00FF_00FF,
                p: [11.0, 8.0, 4.0, 5.0, 1.5, 0.0],
            },
            // Blue triangle (CW winding) in top-left clipped to (0,0,8,4)
            AmeDrawCmd {
                kind: AME_DRAW_CLIP_PUSH,
                color_rgba: 0,
                p: [0.0, 0.0, 8.0, 4.0, 0.0, 0.0],
            },
            AmeDrawCmd {
                kind: AME_DRAW_TRIANGLE,
                color_rgba: 0x0000_FFFF,
                p: [0.0, 0.0, 8.0, 0.0, 4.0, 8.0],
            },
            AmeDrawCmd {
                kind: AME_DRAW_CLIP_POP,
                color_rgba: 0,
                p: [0.0; 6],
            },
            // Degenerate collinear triangle should be a no-op
            AmeDrawCmd {
                kind: AME_DRAW_TRIANGLE,
                color_rgba: 0xFFFF_FFFF,
                p: [0.0, 15.0, 8.0, 15.0, 15.0, 15.0],
            },
        ];
        assert_eq!(
            ame_canvas_submit_commands(canvas, cmds.as_ptr(), cmds.len()),
            1
        );

        let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
        let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
        let buf = std::slice::from_raw_parts(ptr, len);
        let px = |x: usize, y: usize| -> &[u8] {
            let i = (y * 16 + x) * 4;
            &buf[i..i + 4]
        };

        // Center of red ellipse is red
        assert_eq!(px(4, 8), &[255, 0, 0, 255]);
        // Center of green ellipse outline stays black (hollow)
        assert_eq!(px(11, 8), &[0, 0, 0, 255]);
        // Edge of green ellipse outline is green
        assert_eq!(px(11, 3), &[0, 255, 0, 255]);
        // Triangle inside clip is blue
        assert_eq!(px(4, 1), &[0, 0, 255, 255]);
        // Triangle below clip stays black
        assert_eq!(px(4, 14), &[0, 0, 0, 255]);
        // Degenerate triangle row stays black
        assert_eq!(px(8, 15), &[0, 0, 0, 255]);

        ame_canvas_free(canvas);
    }
}

#[test]
fn canvas_triangle_outline_and_arc_render_and_clip() {
    // SAFETY: test drives the exported canvas C ABI with handles from `ame_canvas_new` and command buffers sized to the arrays, freeing the canvas before returning.
    unsafe {
        let canvas = ame_canvas_new(24, 24);
        assert!(!canvas.is_null());
        assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

        let cmds = [
            // Hollow red triangle outline
            AmeDrawCmd {
                kind: AME_DRAW_TRIANGLE_OUTLINE,
                color_rgba: 0xFF00_00FF,
                p: [2.0, 2.0, 10.0, 2.0, 6.0, 10.0],
            },
            // Green arc covering 0..PI/2 (bottom-right quadrant in screen coords)
            AmeDrawCmd {
                kind: AME_DRAW_ARC,
                color_rgba: 0x00FF_00FF,
                p: [12.0, 12.0, 7.0, 0.0, std::f32::consts::FRAC_PI_2, 2.0],
            },
        ];
        assert_eq!(
            ame_canvas_submit_commands(canvas, cmds.as_ptr(), cmds.len()),
            1
        );

        let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
        let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
        let buf = std::slice::from_raw_parts(ptr, len);
        let px = |x: usize, y: usize| -> &[u8] {
            let i = (y * 24 + x) * 4;
            &buf[i..i + 4]
        };

        // Top edge of triangle outline is red; interior is black
        assert_eq!(px(6, 2), &[255, 0, 0, 255]);
        assert_eq!(px(6, 5), &[0, 0, 0, 255]);
        // Arc hits right-middle (19, 12) and bottom-middle (12, 19), misses top (12, 5)
        assert_eq!(px(19, 12), &[0, 255, 0, 255]);
        assert_eq!(px(12, 19), &[0, 255, 0, 255]);
        assert_eq!(px(12, 5), &[0, 0, 0, 255]);

        ame_canvas_free(canvas);
    }
}

#[test]
fn canvas_pie_and_quad_bezier_render_correctly() {
    // SAFETY: test drives the exported canvas C ABI with handles from `ame_canvas_new` and command buffers sized to the arrays, freeing the canvas before returning.
    unsafe {
        let canvas = ame_canvas_new(24, 24);
        assert!(!canvas.is_null());
        assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

        let cmds = [
            // Filled red pie slice covering 0..PI/2 (bottom-right quadrant)
            AmeDrawCmd {
                kind: AME_DRAW_PIE,
                color_rgba: 0xFF00_00FF,
                p: [10.0, 10.0, 8.0, 0.0, std::f32::consts::FRAC_PI_2, 0.0],
            },
            // Blue quadratic bezier curve peaking at (12, 1.5) when control is (12, 0) from (2, 20) to (22, 20)
            AmeDrawCmd {
                kind: AME_DRAW_QUAD_BEZIER,
                color_rgba: 0x0000_FFFF,
                p: [2.5, 20.5, 12.5, 0.5, 22.5, 20.5],
            },
        ];
        assert_eq!(
            ame_canvas_submit_commands(canvas, cmds.as_ptr(), cmds.len()),
            1
        );

        let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
        let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
        let buf = std::slice::from_raw_parts(ptr, len);
        let px = |x: usize, y: usize| -> &[u8] {
            let i = (y * 24 + x) * 4;
            &buf[i..i + 4]
        };

        // Inside bottom-right pie wedge is red; top-left quadrant stays black
        assert_eq!(px(13, 13), &[255, 0, 0, 255]);
        assert_eq!(px(6, 6), &[0, 0, 0, 255]);
        // Bezier endpoints (2,20), (22,20) and midpoint t=0.5 -> (12, 10) are blue
        assert_eq!(px(2, 20), &[0, 0, 255, 255]);
        assert_eq!(px(22, 20), &[0, 0, 255, 255]);
        assert_eq!(px(12, 10), &[0, 0, 255, 255]);

        ame_canvas_free(canvas);
    }
}

#[test]
fn canvas_pie_outline_and_ring_render_correctly() {
    // SAFETY: test drives the exported canvas C ABI with handles from `ame_canvas_new` and command buffers sized to the arrays, freeing the canvas before returning.
    unsafe {
        let canvas = ame_canvas_new(24, 24);
        assert!(!canvas.is_null());
        assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

        let cmds = [
            // Red pie outline covering 0..PI/2 from (2.5, 2.5) radius 8, thickness 1.5
            AmeDrawCmd {
                kind: AME_DRAW_PIE_OUTLINE,
                color_rgba: 0xFF00_00FF,
                p: [2.5, 2.5, 8.0, 0.0, std::f32::consts::FRAC_PI_2, 1.5],
            },
            // Green filled ring sector covering PI..2*PI (top half) centered at (12.5, 16.5) inner=3, outer=7
            AmeDrawCmd {
                kind: AME_DRAW_RING,
                color_rgba: 0x00FF_00FF,
                p: [
                    12.5,
                    16.5,
                    3.0,
                    7.0,
                    std::f32::consts::PI,
                    std::f32::consts::TAU,
                ],
            },
        ];
        assert_eq!(
            ame_canvas_submit_commands(canvas, cmds.as_ptr(), cmds.len()),
            1
        );

        let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
        let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
        let buf = std::slice::from_raw_parts(ptr, len);
        let px = |x: usize, y: usize| -> &[u8] {
            let i = (y * 24 + x) * 4;
            &buf[i..i + 4]
        };

        // Pie outline radial edge at (6, 2) is red; interior (5, 5) stays black
        assert_eq!(px(6, 2), &[255, 0, 0, 255]);
        assert_eq!(px(5, 5), &[0, 0, 0, 255]);
        // Ring sector top band (12, 11) is green; inner hole (12, 16) stays black; bottom (12, 21) stays black
        assert_eq!(px(12, 11), &[0, 255, 0, 255]);
        assert_eq!(px(12, 16), &[0, 0, 0, 255]);
        assert_eq!(px(12, 21), &[0, 0, 0, 255]);

        ame_canvas_free(canvas);
    }
}

#[test]
fn canvas_extended_primitives_19_to_24_render_correctly() {
    // SAFETY: test drives the exported canvas C ABI with handles from `ame_canvas_new` and command buffers sized to the arrays, freeing the canvas before returning.
    unsafe {
        let canvas = ame_canvas_new(32, 32);
        assert!(!canvas.is_null());
        assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

        let cmds = [
            // 19: Red ring outline at (8.5, 8.5) inner=3, outer=6, thickness=1.5
            AmeDrawCmd {
                kind: AME_DRAW_RING_OUTLINE,
                color_rgba: 0xFF00_00FF,
                p: [8.5, 8.5, 3.0, 6.0, 1.5, 0.0],
            },
            // 20: Green filled capsule from (18.5, 5.5) to (26.5, 5.5), radius=2.5
            AmeDrawCmd {
                kind: AME_DRAW_CAPSULE,
                color_rgba: 0x00FF_00FF,
                p: [18.5, 5.5, 26.5, 5.5, 2.5, 0.0],
            },
            // 21: Blue outlined capsule from (18.5, 13.5) to (26.5, 13.5), radius=3.0, thickness=1.2
            AmeDrawCmd {
                kind: AME_DRAW_CAPSULE_OUTLINE,
                color_rgba: 0x0000_FFFF,
                p: [18.5, 13.5, 26.5, 13.5, 3.0, 1.2],
            },
            // 22: Yellow cross centered at (8.5, 23.5), half_size=4.0, thickness=1.0
            AmeDrawCmd {
                kind: AME_DRAW_CROSS,
                color_rgba: 0xFFFF_00FF,
                p: [8.5, 23.5, 4.0, 1.0, 0.0, 0.0],
            },
            // 23: Cyan filled diamond centered at (20.5, 24.5), hw=4.0, hh=4.0
            AmeDrawCmd {
                kind: AME_DRAW_DIAMOND,
                color_rgba: 0x00FF_FFFF,
                p: [20.5, 24.5, 4.0, 4.0, 0.0, 0.0],
            },
            // 24: Magenta outlined diamond centered at (28.5, 24.5), hw=3.0, hh=4.0, thickness=1.0
            AmeDrawCmd {
                kind: AME_DRAW_DIAMOND_OUTLINE,
                color_rgba: 0xFF00_FFFF,
                p: [28.5, 24.5, 3.0, 4.0, 1.0, 0.0],
            },
        ];
        assert_eq!(
            ame_canvas_submit_commands(canvas, cmds.as_ptr(), cmds.len()),
            1
        );

        let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
        let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
        let buf = std::slice::from_raw_parts(ptr, len);
        let px = |x: usize, y: usize| -> &[u8] {
            let i = (y * 32 + x) * 4;
            &buf[i..i + 4]
        };

        // Ring outline hits outer (14, 8) and inner (11, 8), leaves center (8, 8) black
        assert_eq!(px(14, 8), &[255, 0, 0, 255]);
        assert_eq!(px(11, 8), &[255, 0, 0, 255]);
        assert_eq!(px(8, 8), &[0, 0, 0, 255]);
        // Filled capsule center (22, 5) is green
        assert_eq!(px(22, 5), &[0, 255, 0, 255]);
        // Outlined capsule top edge (22, 10) is blue, center (22, 13) is black
        assert_eq!(px(22, 10), &[0, 0, 255, 255]);
        assert_eq!(px(22, 13), &[0, 0, 0, 255]);
        // Cross center (8, 23) and arms (5, 23), (8, 20) are yellow; corner (5, 20) is black
        assert_eq!(px(8, 23), &[255, 255, 0, 255]);
        assert_eq!(px(5, 23), &[255, 255, 0, 255]);
        assert_eq!(px(8, 20), &[255, 255, 0, 255]);
        assert_eq!(px(5, 20), &[0, 0, 0, 255]);
        // Filled diamond center (20, 24) is cyan; corner (16, 20) is black
        assert_eq!(px(20, 24), &[0, 255, 255, 255]);
        assert_eq!(px(16, 20), &[0, 0, 0, 255]);
        // Outlined diamond top vertex (28, 20) is magenta; center (28, 24) is black
        assert_eq!(px(28, 20), &[255, 0, 255, 255]);
        assert_eq!(px(28, 24), &[0, 0, 0, 255]);

        ame_canvas_free(canvas);
    }
}

#[test]
fn canvas_extended_primitives_25_to_30_render_correctly() {
    // SAFETY: test drives the exported canvas C ABI with handles from `ame_canvas_new` and command buffers sized to the arrays, freeing the canvas before returning.
    unsafe {
        let canvas = ame_canvas_new(48, 48);
        assert!(!canvas.is_null());
        assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

        let cmds = [
            // 25: Red X-cross centered at (8.5, 8.5), half_size=4.0, thickness=1.5
            AmeDrawCmd {
                kind: AME_DRAW_X_CROSS,
                color_rgba: 0xFF00_00FF,
                p: [8.5, 8.5, 4.0, 1.5, 0.0, 0.0],
            },
            // 26: Green checkmark centered at (24.5, 8.5), size=10.0, thickness=1.5
            AmeDrawCmd {
                kind: AME_DRAW_CHECKMARK,
                color_rgba: 0x00FF_00FF,
                p: [24.5, 8.5, 10.0, 1.5, 0.0, 0.0],
            },
            // 27: Blue filled hexagon centered at (10.5, 24.5), radius=6.0, rot=0.0
            AmeDrawCmd {
                kind: AME_DRAW_HEXAGON,
                color_rgba: 0x0000_FFFF,
                p: [10.5, 24.5, 6.0, 0.0, 0.0, 0.0],
            },
            // 28: Yellow outlined hexagon centered at (26.5, 24.5), radius=6.0, rot=0.0, t=1.5
            AmeDrawCmd {
                kind: AME_DRAW_HEXAGON_OUTLINE,
                color_rgba: 0xFFFF_00FF,
                p: [26.5, 24.5, 6.0, 0.0, 1.5, 0.0],
            },
            // 29: Cyan filled 5-point star centered at (12.5, 39.5), outer=6.0, inner=2.5, rot=-PI/2
            AmeDrawCmd {
                kind: AME_DRAW_STAR,
                color_rgba: 0x00FF_FFFF,
                p: [12.5, 39.5, 6.0, 2.5, -std::f32::consts::FRAC_PI_2, 0.0],
            },
            // 30: Magenta outlined 5-point star centered at (32.5, 39.5), outer=6.0, inner=2.5, rot=-PI/2, t=1.5
            AmeDrawCmd {
                kind: AME_DRAW_STAR_OUTLINE,
                color_rgba: 0xFF00_FFFF,
                p: [32.5, 39.5, 6.0, 2.5, -std::f32::consts::FRAC_PI_2, 1.5],
            },
        ];
        assert_eq!(
            ame_canvas_submit_commands(canvas, cmds.as_ptr(), cmds.len()),
            1
        );

        let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
        let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
        let buf = std::slice::from_raw_parts(ptr, len);
        let px = |x: usize, y: usize| -> &[u8] {
            let i = (y * 48 + x) * 4;
            &buf[i..i + 4]
        };

        // X-cross hits center (8, 8) and diagonal (5, 5), misses side (5, 8)
        assert_eq!(px(8, 8), &[255, 0, 0, 255]);
        assert_eq!(px(5, 5), &[255, 0, 0, 255]);
        assert_eq!(px(5, 8), &[0, 0, 0, 255]);
        // Checkmark hits vertex (23, 12) and misses top-left (20, 5)
        assert_eq!(px(23, 12), &[0, 255, 0, 255]);
        assert_eq!(px(20, 5), &[0, 0, 0, 255]);
        // Filled hexagon hits center (10, 24), misses outside corner (4, 18)
        assert_eq!(px(10, 24), &[0, 0, 255, 255]);
        assert_eq!(px(4, 18), &[0, 0, 0, 255]);
        // Outlined hexagon hits right vertex (32, 24), leaves center (26, 24) black
        assert_eq!(px(32, 24), &[255, 255, 0, 255]);
        assert_eq!(px(26, 24), &[0, 0, 0, 255]);
        // Filled star hits center (12, 39) and top spike (12, 35)
        assert_eq!(px(12, 39), &[0, 255, 255, 255]);
        assert_eq!(px(12, 35), &[0, 255, 255, 255]);
        // Outlined star hits top spike (32, 34), leaves center (32, 39) black
        assert_eq!(px(32, 34), &[255, 0, 255, 255]);
        assert_eq!(px(32, 39), &[0, 0, 0, 255]);

        ame_canvas_free(canvas);
    }
}

#[test]
fn canvas_extended_primitives_31_to_36_render_correctly() {
    // SAFETY: test drives the exported canvas C ABI with handles from `ame_canvas_new` and command buffers sized to the arrays, freeing the canvas before returning.
    unsafe {
        let canvas = ame_canvas_new(64, 48);
        assert!(!canvas.is_null());
        assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

        let cmds = [
            // 31: Red filled pentagon centered at (10.5, 10.5), r=6.0, rot=-PI/2
            AmeDrawCmd {
                kind: AME_DRAW_PENTAGON,
                color_rgba: 0xFF00_00FF,
                p: [10.5, 10.5, 6.0, -std::f32::consts::FRAC_PI_2, 0.0, 0.0],
            },
            // 32: Green outlined pentagon centered at (28.5, 10.5), r=6.0, rot=-PI/2, t=1.5
            AmeDrawCmd {
                kind: AME_DRAW_PENTAGON_OUTLINE,
                color_rgba: 0x00FF_00FF,
                p: [28.5, 10.5, 6.0, -std::f32::consts::FRAC_PI_2, 1.5, 0.0],
            },
            // 33: Blue filled octagon centered at (10.5, 28.5), r=6.0, rot=0.0
            AmeDrawCmd {
                kind: AME_DRAW_OCTAGON,
                color_rgba: 0x0000_FFFF,
                p: [10.5, 28.5, 6.0, 0.0, 0.0, 0.0],
            },
            // 34: Yellow outlined octagon centered at (28.5, 28.5), r=6.0, rot=0.0, t=1.5
            AmeDrawCmd {
                kind: AME_DRAW_OCTAGON_OUTLINE,
                color_rgba: 0xFFFF_00FF,
                p: [28.5, 28.5, 6.0, 0.0, 1.5, 0.0],
            },
            // 35: Cyan arrow from (40.5, 12.5) to (58.5, 12.5), head=6.0, t=2.0
            AmeDrawCmd {
                kind: AME_DRAW_ARROW,
                color_rgba: 0x00FF_FFFF,
                p: [40.5, 12.5, 58.5, 12.5, 6.0, 2.0],
            },
            // 36: Magenta dashed line from (40.5, 30.5) to (60.5, 30.5), t=1.5, dash=4.0
            AmeDrawCmd {
                kind: AME_DRAW_DASHED_LINE,
                color_rgba: 0xFF00_FFFF,
                p: [40.5, 30.5, 60.5, 30.5, 1.5, 4.0],
            },
        ];
        assert_eq!(
            ame_canvas_submit_commands(canvas, cmds.as_ptr(), cmds.len()),
            1
        );

        let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
        let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
        let buf = std::slice::from_raw_parts(ptr, len);
        let px = |x: usize, y: usize| -> &[u8] {
            let i = (y * 64 + x) * 4;
            &buf[i..i + 4]
        };

        // Filled pentagon hits center (10, 10)
        assert_eq!(px(10, 10), &[255, 0, 0, 255]);
        // Outlined pentagon hits top vertex (28, 4), leaves center (28, 10) black
        assert_eq!(px(28, 4), &[0, 255, 0, 255]);
        assert_eq!(px(28, 10), &[0, 0, 0, 255]);
        // Filled octagon hits center (10, 28)
        assert_eq!(px(10, 28), &[0, 0, 255, 255]);
        // Outlined octagon hits right vertex (34, 28), leaves center (28, 28) black
        assert_eq!(px(34, 28), &[255, 255, 0, 255]);
        assert_eq!(px(28, 28), &[0, 0, 0, 255]);
        // Arrow hits shaft (45, 12) and arrowhead interior (55, 12)
        assert_eq!(px(45, 12), &[0, 255, 255, 255]);
        assert_eq!(px(55, 12), &[0, 255, 255, 255]);
        // Dashed line hits first dash (42, 30), skips gap (46, 30), hits second dash (50, 30)
        assert_eq!(px(42, 30), &[255, 0, 255, 255]);
        assert_eq!(px(46, 30), &[0, 0, 0, 255]);
        assert_eq!(px(50, 30), &[255, 0, 255, 255]);

        ame_canvas_free(canvas);
    }
}

#[test]
fn canvas_extended_primitives_37_to_42_render_correctly() {
    // SAFETY: test drives the exported canvas C ABI with handles from `ame_canvas_new` and command buffers sized to the arrays, freeing the canvas before returning.
    unsafe {
        let canvas = ame_canvas_new(64, 48);
        assert!(!canvas.is_null());
        assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

        let cmds = [
            AmeDrawCmd {
                kind: AME_DRAW_PARALLELOGRAM,
                color_rgba: 0xFF00_00FF,
                p: [4.0, 4.0, 12.0, 10.0, 4.0, 0.0],
            },
            AmeDrawCmd {
                kind: AME_DRAW_PARALLELOGRAM_OUTLINE,
                color_rgba: 0x00FF_00FF,
                p: [24.0, 4.0, 12.0, 10.0, 4.0, 1.5],
            },
            AmeDrawCmd {
                kind: AME_DRAW_TRAPEZOID,
                color_rgba: 0x0000_FFFF,
                p: [12.0, 22.0, 8.0, 34.0, 16.0, 0.0],
            },
            AmeDrawCmd {
                kind: AME_DRAW_TRAPEZOID_OUTLINE,
                color_rgba: 0xFFFF_00FF,
                p: [32.0, 22.0, 8.0, 34.0, 16.0, 1.5],
            },
            AmeDrawCmd {
                kind: AME_DRAW_DOUBLE_ARROW,
                color_rgba: 0x00FF_FFFF,
                p: [42.5, 12.5, 60.5, 12.5, 5.0, 2.0],
            },
            AmeDrawCmd {
                kind: AME_DRAW_DOTTED_LINE,
                color_rgba: 0xFF00_FFFF,
                p: [44.5, 30.5, 60.5, 30.5, 1.5, 6.0],
            },
        ];
        assert_eq!(
            ame_canvas_submit_commands(canvas, cmds.as_ptr(), cmds.len()),
            1
        );

        let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
        let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
        let buf = std::slice::from_raw_parts(ptr, len);
        let px = |x: usize, y: usize| -> &[u8] {
            let i = (y * 64 + x) * 4;
            &buf[i..i + 4]
        };

        // Filled parallelogram hits center (12, 9)
        assert_eq!(px(12, 9), &[255, 0, 0, 255]);
        // Outlined parallelogram hits top edge (32, 4), leaves center (32, 9) black
        assert_eq!(px(32, 4), &[0, 255, 0, 255]);
        assert_eq!(px(32, 9), &[0, 0, 0, 255]);
        // Filled trapezoid hits center (12, 28)
        assert_eq!(px(12, 28), &[0, 0, 255, 255]);
        // Outlined trapezoid hits top edge (32, 22), leaves center (32, 28) black
        assert_eq!(px(32, 22), &[255, 255, 0, 255]);
        assert_eq!(px(32, 28), &[0, 0, 0, 255]);
        // Double arrow hits left head (45, 12), shaft (51, 12), right head (57, 12)
        assert_eq!(px(45, 12), &[0, 255, 255, 255]);
        assert_eq!(px(51, 12), &[0, 255, 255, 255]);
        assert_eq!(px(57, 12), &[0, 255, 255, 255]);
        // Dotted line hits first dot (44, 30), skips gap (47, 30), hits second dot (50, 30)
        assert_eq!(px(44, 30), &[255, 0, 255, 255]);
        assert_eq!(px(47, 30), &[0, 0, 0, 255]);
        assert_eq!(px(50, 30), &[255, 0, 255, 255]);

        ame_canvas_free(canvas);
    }
}

#[test]
fn canvas_extended_primitives_43_to_48_render_correctly() {
    // SAFETY: test drives the exported canvas C ABI with handles from `ame_canvas_new` and command buffers sized to the arrays, freeing the canvas before returning.
    unsafe {
        let canvas = ame_canvas_new(64, 48);
        assert!(!canvas.is_null());
        assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

        let cmds = [
            AmeDrawCmd {
                kind: AME_DRAW_CHEVRON,
                color_rgba: 0xFF00_00FF,
                p: [10.5, 10.5, 8.0, 0.0, 2.0, 0.0],
            },
            AmeDrawCmd {
                kind: AME_DRAW_RIGHT_TRIANGLE,
                color_rgba: 0x00FF_00FF,
                p: [22.0, 4.0, 12.0, 12.0, 0.0, 0.0],
            },
            AmeDrawCmd {
                kind: AME_DRAW_RIGHT_TRIANGLE_OUTLINE,
                color_rgba: 0x0000_FFFF,
                p: [40.0, 4.0, 12.0, 12.0, 1.5, 0.0],
            },
            AmeDrawCmd {
                kind: AME_DRAW_CIRCLE_SEGMENT,
                color_rgba: 0xFFFF_00FF,
                p: [12.0, 32.0, 8.0, 0.0, std::f32::consts::PI, 0.0],
            },
            AmeDrawCmd {
                kind: AME_DRAW_REGULAR_POLYGON,
                color_rgba: 0x00FF_FFFF,
                p: [32.0, 32.0, 7.0, 7.0, -std::f32::consts::FRAC_PI_2, 0.0],
            },
            AmeDrawCmd {
                kind: AME_DRAW_REGULAR_POLYGON_OUTLINE,
                color_rgba: 0xFF00_FFFF,
                p: [52.0, 32.0, 7.0, 7.0, -std::f32::consts::FRAC_PI_2, 1.5],
            },
        ];
        assert_eq!(
            ame_canvas_submit_commands(canvas, cmds.as_ptr(), cmds.len()),
            1
        );

        let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
        let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
        let buf = std::slice::from_raw_parts(ptr, len);
        let px = |x: usize, y: usize| -> &[u8] {
            let i = (y * 64 + x) * 4;
            &buf[i..i + 4]
        };

        // Chevron tip near (14, 10)
        assert_eq!(px(14, 10), &[255, 0, 0, 255]);
        // Filled right triangle hits bottom-left interior (25, 13), misses top-right (32, 5)
        assert_eq!(px(25, 13), &[0, 255, 0, 255]);
        assert_eq!(px(32, 5), &[0, 0, 0, 255]);
        // Outlined right triangle hits left edge (40, 10), leaves interior (43, 13) black
        assert_eq!(px(40, 10), &[0, 0, 255, 255]);
        assert_eq!(px(43, 13), &[0, 0, 0, 255]);
        // Circle segment (bottom half y >= 32) hits (12, 36), misses top half (12, 28)
        assert_eq!(px(12, 36), &[255, 255, 0, 255]);
        assert_eq!(px(12, 28), &[0, 0, 0, 255]);
        // Filled regular heptagon hits center (32, 32)
        assert_eq!(px(32, 32), &[0, 255, 255, 255]);
        // Outlined regular heptagon hits top vertex (52, 25), leaves center (52, 32) black
        assert_eq!(px(52, 25), &[255, 0, 255, 255]);
        assert_eq!(px(52, 32), &[0, 0, 0, 255]);

        ame_canvas_free(canvas);
    }
}
