use super::*;
use std::ptr;

#[test]
fn draw_cmd_layout_is_32_bytes() {
    assert_eq!(std::mem::size_of::<AmeDrawCmd>(), 32);
}

#[test]
fn ffi_canvas_accessors_match_buffer() {
    let mut canvas = FfiCanvas::new(4, 3).expect("valid dimensions");
    assert_eq!(canvas.size(), (4, 3));
    assert_eq!(canvas.rgba().len(), 4 * 3 * 4);
    assert_eq!(canvas.last_command_count(), 0);
    canvas.execute(&[AmeDrawCmd {
        kind: AME_DRAW_RECT,
        color_rgba: 0x1122_33FF,
        p: [0.0, 0.0, 2.0, 2.0, 0.0, 0.0],
    }]);
    assert_eq!(canvas.last_command_count(), 1);
    assert_eq!(&canvas.rgba()[0..4], &[0x11, 0x22, 0x33, 0xFF]);
}

#[test]
fn canvas_rgba_upload_and_draw_commands_work() {
    // SAFETY: test drives the exported canvas C ABI with handles from `ame_canvas_new` and matching command-buffer lengths, freeing the canvas before the block returns.
    unsafe {
        assert!(ame_canvas_new(0, 10).is_null());
        assert!(ame_canvas_new(u32::MAX, u32::MAX).is_null());

        let canvas = ame_canvas_new(16, 16);
        assert!(!canvas.is_null());
        assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

        let cmds = [
            AmeDrawCmd {
                kind: AME_DRAW_CLIP_PUSH,
                color_rgba: 0,
                p: [2.0, 2.0, 8.0, 8.0, 0.0, 0.0],
            },
            AmeDrawCmd {
                kind: AME_DRAW_RECT,
                color_rgba: 0xFF00_00FF,
                p: [0.0, 0.0, 16.0, 16.0, 0.0, 0.0],
            },
            AmeDrawCmd {
                kind: AME_DRAW_CLIP_POP,
                color_rgba: 0,
                p: [0.0; 6],
            },
            AmeDrawCmd {
                kind: AME_DRAW_CIRCLE,
                color_rgba: 0x00FF_00FF,
                p: [12.0, 12.0, 2.0, 0.0, 0.0, 0.0],
            },
        ];
        assert_eq!(
            ame_canvas_submit_commands(canvas, cmds.as_ptr(), cmds.len()),
            1
        );
        assert_eq!(ame_canvas_command_count(canvas), cmds.len());

        let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
        let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
        assert!(!ptr.is_null());
        assert_eq!((w, h, len), (16, 16, 16 * 16 * 4));
        let buf = std::slice::from_raw_parts(ptr, len);

        // Clipped outside (0,0) stays black
        assert_eq!(&buf[0..4], &[0, 0, 0, 255]);
        // Inside clip (4,4) is red
        let red_idx = (4 * 16 + 4) * 4;
        assert_eq!(&buf[red_idx..red_idx + 4], &[255, 0, 0, 255]);
        // Circle center (12,12) is green
        let green_idx = (12 * 16 + 12) * 4;
        assert_eq!(&buf[green_idx..green_idx + 4], &[0, 255, 0, 255]);

        // Copy out rejects too-small buffer, succeeds for exact size
        let mut small = [0u8; 4];
        assert_eq!(
            ame_canvas_copy_rgba(canvas, small.as_mut_ptr(), small.len()),
            0
        );
        let mut copied = vec![0u8; len];
        assert_eq!(
            ame_canvas_copy_rgba(canvas, copied.as_mut_ptr(), copied.len()),
            1
        );
        assert_eq!(copied.as_slice(), buf);

        // Bad length rejected
        assert_eq!(ame_canvas_set_rgba(canvas, 2, 2, [1u8; 4].as_ptr(), 4), 0);
        // Valid upload replaces buffer
        let pixels = [42u8; 16];
        assert_eq!(
            ame_canvas_set_rgba(canvas, 2, 2, pixels.as_ptr(), pixels.len()),
            1
        );
        let ptr2 = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
        assert_eq!((w, h, len), (2, 2, 16));
        assert_eq!(std::slice::from_raw_parts(ptr2, len), &pixels);

        ame_canvas_free(canvas);
    }
}

#[test]
fn canvas_resize_and_outline_commands_work() {
    // SAFETY: test drives the exported canvas C ABI with a handle from `ame_canvas_new` and command buffers sized to the arrays, freeing the canvas before returning.
    unsafe {
        let canvas = ame_canvas_new(4, 4);
        assert!(!canvas.is_null());
        assert_eq!(ame_canvas_resize(canvas, 0, 4), 0);
        assert_eq!(ame_canvas_resize(canvas, 20, 20), 1);
        assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

        let cmds = [
            AmeDrawCmd {
                kind: AME_DRAW_RECT_OUTLINE,
                color_rgba: 0x0000_FFFF,
                p: [1.0, 1.0, 6.0, 6.0, 1.0, 0.0],
            },
            AmeDrawCmd {
                kind: AME_DRAW_CIRCLE_OUTLINE,
                color_rgba: 0xFFFF_00FF,
                p: [14.5, 14.5, 4.0, 1.0, 0.0, 0.0],
            },
        ];
        assert_eq!(
            ame_canvas_submit_commands(canvas, cmds.as_ptr(), cmds.len()),
            1
        );

        let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
        let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
        assert_eq!((w, h, len), (20, 20, 20 * 20 * 4));
        let buf = std::slice::from_raw_parts(ptr, len);

        // Rect outline edge (1,1) is blue, interior (3,3) stays black
        let edge_idx = (20 + 1) * 4;
        assert_eq!(&buf[edge_idx..edge_idx + 4], &[0, 0, 255, 255]);
        let inner_idx = (3 * 20 + 3) * 4;
        assert_eq!(&buf[inner_idx..inner_idx + 4], &[0, 0, 0, 255]);

        // Circle outline center (14,14) stays black, rim (18,14) is yellow
        let center_idx = (14 * 20 + 14) * 4;
        assert_eq!(&buf[center_idx..center_idx + 4], &[0, 0, 0, 255]);
        let rim_idx = (14 * 20 + 18) * 4;
        assert_eq!(&buf[rim_idx..rim_idx + 4], &[255, 255, 0, 255]);

        ame_canvas_free(canvas);
    }
}

#[test]
fn canvas_rounded_rect_outline_leaves_corners_and_center_clear() {
    // SAFETY: test drives the exported canvas C ABI with a handle from `ame_canvas_new` and a single command struct, freeing the canvas before returning.
    unsafe {
        let canvas = ame_canvas_new(24, 24);
        assert!(!canvas.is_null());
        assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

        let cmd = AmeDrawCmd {
            kind: AME_DRAW_ROUNDED_RECT_OUTLINE,
            color_rgba: 0xFF88_00FF,
            p: [2.0, 2.0, 20.0, 20.0, 6.0, 2.0],
        };
        assert_eq!(ame_canvas_submit_commands(canvas, &cmd, 1), 1);

        let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
        let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
        let buf = std::slice::from_raw_parts(ptr, len);

        // Outer bounding corner (2,2) stays black due to corner radius 6
        let corner_idx = (2 * 24 + 2) * 4;
        assert_eq!(&buf[corner_idx..corner_idx + 4], &[0, 0, 0, 255]);
        // Top straight edge midpoint (12,2) is orange
        let edge_idx = (2 * 24 + 12) * 4;
        assert_eq!(&buf[edge_idx..edge_idx + 4], &[255, 136, 0, 255]);
        // Center (12,12) stays black
        let center_idx = (12 * 24 + 12) * 4;
        assert_eq!(&buf[center_idx..center_idx + 4], &[0, 0, 0, 255]);

        ame_canvas_free(canvas);
    }
}

#[test]
fn canvas_rounded_rect_line_and_alpha_blend_work() {
    // SAFETY: test drives the exported canvas C ABI with handles from `ame_canvas_new` and command buffers sized to the arrays, freeing the canvas before returning.
    unsafe {
        let canvas = ame_canvas_new(24, 24);
        assert!(!canvas.is_null());
        assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

        let cmds = [
            // Filled rounded rect at (2,2) size 12x12 radius 4
            AmeDrawCmd {
                kind: AME_DRAW_ROUNDED_RECT,
                color_rgba: 0x0080_FFFF,
                p: [2.0, 2.0, 12.0, 12.0, 4.0, 0.0],
            },
            // Horizontal red line along row 20 from x=2 to x=18, thickness 2
            AmeDrawCmd {
                kind: AME_DRAW_LINE,
                color_rgba: 0xFF00_00FF,
                p: [2.0, 20.5, 18.0, 20.5, 2.0, 0.0],
            },
            // Translucent white rect outline (50% alpha) — corners must not double-blend
            AmeDrawCmd {
                kind: AME_DRAW_RECT_OUTLINE,
                color_rgba: 0xFFFF_FF80,
                p: [15.0, 2.0, 6.0, 6.0, 1.0, 0.0],
            },
        ];
        assert_eq!(
            ame_canvas_submit_commands(canvas, cmds.as_ptr(), cmds.len()),
            1
        );

        let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
        let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
        let buf = std::slice::from_raw_parts(ptr, len);

        // Rounded rect outer corner (2,2) stays black; center (8,8) is filled
        let rr_corner = (2 * 24 + 2) * 4;
        assert_eq!(&buf[rr_corner..rr_corner + 4], &[0, 0, 0, 255]);
        let rr_center = (8 * 24 + 8) * 4;
        assert_eq!(&buf[rr_center..rr_center + 4], &[0, 128, 255, 255]);

        // Line midpoint (10,20) is red; outside endpoint (22,20) stays black
        let line_mid = (20 * 24 + 10) * 4;
        assert_eq!(&buf[line_mid..line_mid + 4], &[255, 0, 0, 255]);
        let line_out = (20 * 24 + 22) * 4;
        assert_eq!(&buf[line_out..line_out + 4], &[0, 0, 0, 255]);

        // Translucent stroke corner (15,2) matches straight edge (17,2)
        let stroke_corner = (2 * 24 + 15) * 4;
        let stroke_edge = (2 * 24 + 17) * 4;
        assert_eq!(
            &buf[stroke_corner..stroke_corner + 4],
            &buf[stroke_edge..stroke_edge + 4]
        );
        assert!(buf[stroke_corner] > 0 && buf[stroke_corner] < 200);

        ame_canvas_free(canvas);
    }
}

#[test]
fn canvas_nested_clip_non_finite_and_null_handles_are_safe() {
    // SAFETY: test exercises the exported canvas C ABI's null-handle and non-finite-input guards using valid buffer pointers and canvas handles from `ame_canvas_new`.
    unsafe {
        // Null handle guards
        ame_canvas_free(ptr::null_mut());
        assert_eq!(ame_canvas_resize(ptr::null_mut(), 8, 8), 0);
        assert_eq!(ame_canvas_clear(ptr::null_mut(), 0xFFFF_FFFF), 0);
        assert_eq!(
            ame_canvas_set_rgba(ptr::null_mut(), 1, 1, [0u8; 4].as_ptr(), 4),
            0
        );
        assert_eq!(
            ame_canvas_copy_rgba(ptr::null(), [0u8; 4].as_mut_ptr(), 4),
            0
        );
        assert_eq!(
            ame_canvas_submit_commands(ptr::null_mut(), ptr::null(), 0),
            0
        );
        assert!(
            ame_canvas_rgba_ptr(
                ptr::null(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut()
            )
            .is_null()
        );
        assert_eq!(ame_canvas_command_count(ptr::null()), 0);

        let canvas = ame_canvas_new(16, 16);
        assert!(!canvas.is_null());
        assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

        // Null cmds pointer with non-zero count is rejected
        assert_eq!(ame_canvas_submit_commands(canvas, ptr::null(), 1), 0);

        let cmds = [
            // Nested clips intersect to [4..10, 4..10]
            AmeDrawCmd {
                kind: AME_DRAW_CLIP_PUSH,
                color_rgba: 0,
                p: [2.0, 2.0, 8.0, 8.0, 0.0, 0.0],
            },
            AmeDrawCmd {
                kind: AME_DRAW_CLIP_PUSH,
                color_rgba: 0,
                p: [4.0, 4.0, 10.0, 10.0, 0.0, 0.0],
            },
            AmeDrawCmd {
                kind: AME_DRAW_RECT,
                color_rgba: 0x00FF_FFFF,
                p: [0.0, 0.0, 16.0, 16.0, 0.0, 0.0],
            },
            // Non-finite inputs are ignored cleanly
            AmeDrawCmd {
                kind: AME_DRAW_RECT,
                color_rgba: 0xFF00_00FF,
                p: [f32::NAN, 0.0, 4.0, 4.0, 0.0, 0.0],
            },
            AmeDrawCmd {
                kind: AME_DRAW_LINE,
                color_rgba: 0xFF00_00FF,
                p: [0.0, 0.0, f32::INFINITY, 5.0, 2.0, 0.0],
            },
            // Extra pops cannot pop the root clip
            AmeDrawCmd {
                kind: AME_DRAW_CLIP_POP,
                color_rgba: 0,
                p: [0.0; 6],
            },
            AmeDrawCmd {
                kind: AME_DRAW_CLIP_POP,
                color_rgba: 0,
                p: [0.0; 6],
            },
            AmeDrawCmd {
                kind: AME_DRAW_CLIP_POP,
                color_rgba: 0,
                p: [0.0; 6],
            },
        ];
        assert_eq!(
            ame_canvas_submit_commands(canvas, cmds.as_ptr(), cmds.len()),
            1
        );

        let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
        let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
        let buf = std::slice::from_raw_parts(ptr, len);

        // (3,3) is inside first clip but outside intersection -> stays black
        let outside = (3 * 16 + 3) * 4;
        assert_eq!(&buf[outside..outside + 4], &[0, 0, 0, 255]);
        // (5,5) is inside intersection -> cyan
        let inside = (5 * 16 + 5) * 4;
        assert_eq!(&buf[inside..inside + 4], &[0, 255, 255, 255]);
        // (11,11) is inside second clip but outside first -> stays black
        let outside2 = (11 * 16 + 11) * 4;
        assert_eq!(&buf[outside2..outside2 + 4], &[0, 0, 0, 255]);

        ame_canvas_free(canvas);
    }
}

#[test]
fn canvas_blit_rgba_clips_and_alpha_blends() {
    // SAFETY: test drives the exported canvas C ABI with handles from `ame_canvas_new` and blit buffers sized to the supplied dimensions, freeing the canvas before returning.
    unsafe {
        assert_eq!(
            ame_canvas_blit_rgba(ptr::null_mut(), 0, 0, 1, 1, [0u8; 4].as_ptr(), 4),
            0
        );
        let canvas = ame_canvas_new(8, 8);
        assert!(!canvas.is_null());
        assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

        // Reject mismatched byte length
        assert_eq!(
            ame_canvas_blit_rgba(canvas, 0, 0, 2, 2, [255u8; 4].as_ptr(), 4),
            0
        );

        // 2x2 red sprite, second row 50% alpha, blitted partially off-left at (-1, 2)
        let sprite: [u8; 16] = [
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 128, 255, 255, 255, 0,
        ];
        assert_eq!(
            ame_canvas_blit_rgba(canvas, -1, 2, 2, 2, sprite.as_ptr(), sprite.len()),
            1
        );

        let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
        let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
        let buf = std::slice::from_raw_parts(ptr, len);

        // Sprite (1,0) green lands at canvas (0,2); sprite (0,0) red is clipped
        let g_idx = (2 * 8) * 4;
        assert_eq!(&buf[g_idx..g_idx + 4], &[0, 255, 0, 255]);
        // Sprite (1,1) transparent leaves canvas (0,3) black
        let t_idx = (3 * 8) * 4;
        assert_eq!(&buf[t_idx..t_idx + 4], &[0, 0, 0, 255]);

        ame_canvas_free(canvas);
    }
}

#[test]
fn canvas_blit_rgba_region_crops_scales_and_validates() {
    // SAFETY: test drives the exported canvas C ABI with handles from `ame_canvas_new` and an atlas buffer matching the declared dimensions, freeing the canvas before returning.
    unsafe {
        let canvas = ame_canvas_new(8, 8);
        assert!(!canvas.is_null());
        assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

        // 2x2 atlas: top-left red, top-right green, bottom-left blue, bottom-right transparent
        let atlas: [u8; 16] = [
            255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 0,
        ];

        // Reject null, zero region/dst, out-of-bounds region, and wrong byte length
        assert_eq!(
            ame_canvas_blit_rgba_region(
                ptr::null_mut(),
                2,
                2,
                atlas.as_ptr(),
                atlas.len(),
                0,
                0,
                1,
                1,
                0,
                0,
                2,
                2
            ),
            0
        );
        assert_eq!(
            ame_canvas_blit_rgba_region(
                canvas,
                2,
                2,
                atlas.as_ptr(),
                atlas.len(),
                0,
                0,
                0,
                1,
                0,
                0,
                2,
                2
            ),
            0
        );
        assert_eq!(
            ame_canvas_blit_rgba_region(
                canvas,
                2,
                2,
                atlas.as_ptr(),
                atlas.len(),
                1,
                0,
                2,
                1,
                0,
                0,
                2,
                2
            ),
            0
        );
        assert_eq!(
            ame_canvas_blit_rgba_region(canvas, 2, 2, atlas.as_ptr(), 4, 0, 0, 1, 1, 0, 0, 2, 2),
            0
        );

        // Crop top-right green pixel (1,0,1,1) and scale to 3x3 at (2, 1)
        assert_eq!(
            ame_canvas_blit_rgba_region(
                canvas,
                2,
                2,
                atlas.as_ptr(),
                atlas.len(),
                1,
                0,
                1,
                1,
                2,
                1,
                3,
                3
            ),
            1
        );

        // Crop bottom-left blue pixel (0,1,1,1) and blit partially off-right to (7, 0) size 2x2
        assert_eq!(
            ame_canvas_blit_rgba_region(
                canvas,
                2,
                2,
                atlas.as_ptr(),
                atlas.len(),
                0,
                1,
                1,
                1,
                7,
                0,
                2,
                2
            ),
            1
        );

        let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
        let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
        let buf = std::slice::from_raw_parts(ptr, len);

        // Green scaled region covers (2..5, 1..4)
        for y in 1..4 {
            for x in 2..5 {
                let i = (y * 8 + x) * 4;
                assert_eq!(&buf[i..i + 4], &[0, 255, 0, 255]);
            }
        }
        // Outside green region stays black
        let out_i = (8 + 1) * 4;
        assert_eq!(&buf[out_i..out_i + 4], &[0, 0, 0, 255]);
        // Clipped blue pixel lands at (7,0) and (7,1)
        assert_eq!(&buf[(7) * 4..(7) * 4 + 4], &[0, 0, 255, 255]);
        assert_eq!(&buf[(8 + 7) * 4..(8 + 7) * 4 + 4], &[0, 0, 255, 255]);

        ame_canvas_free(canvas);
    }
}

#[test]
fn canvas_blits_clip_destination_ranges_before_iterating() {
    // SAFETY: test drives the exported canvas C ABI with handles from `ame_canvas_new` and buffers matching the declared dimensions, freeing the canvas before returning.
    unsafe {
        let canvas = ame_canvas_new(8, 8);
        assert!(!canvas.is_null());
        assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);

        let atlas: [u8; 4] = [255, 0, 0, 255];
        // Huge off-canvas destination rectangles must return immediately without touching pixels.
        assert_eq!(
            ame_canvas_blit_rgba_region(
                canvas,
                1,
                1,
                atlas.as_ptr(),
                atlas.len(),
                0,
                0,
                1,
                1,
                i32::MAX,
                i32::MAX,
                u32::MAX,
                u32::MAX,
            ),
            1
        );
        assert_eq!(
            ame_canvas_blit_rgba(
                canvas,
                i32::MAX - 1,
                i32::MAX - 1,
                2,
                2,
                [255u8; 16].as_ptr(),
                16
            ),
            1
        );

        let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
        let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
        let buf = std::slice::from_raw_parts(ptr, len);
        assert!(buf.chunks_exact(4).all(|px| px == [0, 0, 0, 255]));

        // A destination rectangle starting at i32::MIN spanning u32::MAX pixels still
        // intersects the canvas; offset arithmetic must not overflow or wrap.
        assert_eq!(
            ame_canvas_blit_rgba_region(
                canvas,
                1,
                1,
                atlas.as_ptr(),
                atlas.len(),
                0,
                0,
                1,
                1,
                i32::MIN,
                i32::MIN,
                u32::MAX,
                u32::MAX,
            ),
            1
        );
        let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
        let buf = std::slice::from_raw_parts(ptr, len);
        assert!(buf.chunks_exact(4).all(|px| px == [255, 0, 0, 255]));

        ame_canvas_free(canvas);
    }
}

#[test]
fn canvas_submit_commands_rejects_misaligned_and_oversized_pointer_ranges() {
    // SAFETY: test drives the exported canvas C ABI with a handle from `ame_canvas_new` and deliberately misaligned or oversized ranges to cover its pointer validation.
    unsafe {
        let canvas = ame_canvas_new(4, 4);
        assert!(!canvas.is_null());
        let backing = [
            AmeDrawCmd {
                kind: AME_DRAW_RECT,
                color_rgba: 0xFF00_00FF,
                p: [0.0, 0.0, 4.0, 4.0, 0.0, 0.0],
            },
            AmeDrawCmd {
                kind: AME_DRAW_RECT,
                color_rgba: 0x00FF_00FF,
                p: [0.0, 0.0, 4.0, 4.0, 0.0, 0.0],
            },
        ];
        let misaligned = (backing.as_ptr() as *const u8).add(1).cast::<AmeDrawCmd>();
        assert_eq!(ame_canvas_submit_commands(canvas, misaligned, 1), 0);
        assert_eq!(
            ame_canvas_submit_commands(canvas, backing.as_ptr(), usize::MAX),
            0
        );
        assert_eq!(ame_canvas_submit_commands(canvas, backing.as_ptr(), 1), 1);
        assert_eq!(ame_canvas_command_count(canvas), 1);
        ame_canvas_free(canvas);
    }
}

#[test]
fn canvas_pathological_dash_and_dot_spans_terminate_and_clip() {
    // SAFETY: test drives the exported canvas C ABI with handles from `ame_canvas_new` and finite command buffers, freeing the canvas before returning.
    unsafe {
        let canvas = ame_canvas_new(32, 8);
        assert!(!canvas.is_null());
        assert_eq!(ame_canvas_clear(canvas, 0x0000_00FF), 1);
        let cmds = [
            AmeDrawCmd {
                kind: AME_DRAW_DASHED_LINE,
                color_rgba: 0xFFFF_FFFF,
                p: [-1.0e30, 2.5, 1.0e30, 2.5, 1.0, 1.0],
            },
            AmeDrawCmd {
                kind: AME_DRAW_DOTTED_LINE,
                color_rgba: 0xFFFF_FFFF,
                p: [-1.0e30, 6.5, 1.0e30, 6.5, 1.0, 2.0],
            },
        ];
        assert_eq!(
            ame_canvas_submit_commands(canvas, cmds.as_ptr(), cmds.len()),
            1
        );
        assert_eq!(ame_canvas_command_count(canvas), 2);

        let (mut w, mut h, mut len) = (0u32, 0u32, 0usize);
        let ptr = ame_canvas_rgba_ptr(canvas, &mut w, &mut h, &mut len);
        let buf = std::slice::from_raw_parts(ptr, len);
        let row_painted = |row: usize| {
            (0..32).any(|x| {
                let i = (row * 32 + x) * 4;
                buf[i..i + 4] == [255, 255, 255, 255]
            })
        };
        assert!(row_painted(2));
        assert!(row_painted(6));
        ame_canvas_free(canvas);
    }
}
