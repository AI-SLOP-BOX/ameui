//! Minimal zero-dependency Zig binding for the AmeUI C ABI v2 (`include/ame_ui.h`).
//! Link against `libame_ui` (`ame_ui.dll` on Windows) and pass `-Iinclude`.

const std = @import("std");

pub const Runtime = opaque {};
pub const Canvas = opaque {};

pub const draw_rect: u32 = 1;
pub const draw_rounded_rect: u32 = 2;
pub const draw_line: u32 = 3;
pub const draw_circle: u32 = 4;
pub const draw_clip_push: u32 = 5;
pub const draw_clip_pop: u32 = 6;
pub const draw_rect_outline: u32 = 7;
pub const draw_circle_outline: u32 = 8;
pub const draw_rounded_rect_outline: u32 = 9;
pub const draw_ellipse: u32 = 10;
pub const draw_ellipse_outline: u32 = 11;
pub const draw_triangle: u32 = 12;
pub const draw_triangle_outline: u32 = 13;
pub const draw_arc: u32 = 14;
pub const draw_pie: u32 = 15;
pub const draw_quad_bezier: u32 = 16;
pub const draw_pie_outline: u32 = 17;
pub const draw_ring: u32 = 18;
pub const draw_ring_outline: u32 = 19;
pub const draw_capsule: u32 = 20;
pub const draw_capsule_outline: u32 = 21;
pub const draw_cross: u32 = 22;
pub const draw_diamond: u32 = 23;
pub const draw_diamond_outline: u32 = 24;
pub const draw_x_cross: u32 = 25;
pub const draw_checkmark: u32 = 26;
pub const draw_hexagon: u32 = 27;
pub const draw_hexagon_outline: u32 = 28;
pub const draw_star: u32 = 29;
pub const draw_star_outline: u32 = 30;
pub const draw_pentagon: u32 = 31;
pub const draw_pentagon_outline: u32 = 32;
pub const draw_octagon: u32 = 33;
pub const draw_octagon_outline: u32 = 34;
pub const draw_arrow: u32 = 35;
pub const draw_dashed_line: u32 = 36;
pub const draw_parallelogram: u32 = 37;
pub const draw_parallelogram_outline: u32 = 38;
pub const draw_trapezoid: u32 = 39;
pub const draw_trapezoid_outline: u32 = 40;
pub const draw_double_arrow: u32 = 41;
pub const draw_dotted_line: u32 = 42;
pub const draw_chevron: u32 = 43;
pub const draw_right_triangle: u32 = 44;
pub const draw_right_triangle_outline: u32 = 45;
pub const draw_circle_segment: u32 = 46;
pub const draw_regular_polygon: u32 = 47;
pub const draw_regular_polygon_outline: u32 = 48;

/// Fixed-size 32-byte POD draw command matching `AmeDrawCmd` in `include/ame_ui.h`.
pub const DrawCmd = extern struct {
    kind: u32,
    /// Packed `0xRRGGBBAA` color.
    color_rgba: u32,
    p: [6]f32,

    pub fn rect(x: f32, y: f32, w: f32, h: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_rect, .color_rgba = color_rgba, .p = .{ x, y, w, h, 0, 0 } };
    }

    pub fn roundedRect(x: f32, y: f32, w: f32, h: f32, radius: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_rounded_rect, .color_rgba = color_rgba, .p = .{ x, y, w, h, radius, 0 } };
    }

    pub fn line(x0: f32, y0: f32, x1: f32, y1: f32, thickness: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_line, .color_rgba = color_rgba, .p = .{ x0, y0, x1, y1, thickness, 0 } };
    }

    pub fn circle(cx: f32, cy: f32, radius: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_circle, .color_rgba = color_rgba, .p = .{ cx, cy, radius, 0, 0, 0 } };
    }

    pub fn clipPush(x: f32, y: f32, w: f32, h: f32) DrawCmd {
        return .{ .kind = draw_clip_push, .color_rgba = 0, .p = .{ x, y, w, h, 0, 0 } };
    }

    pub fn clipPop() DrawCmd {
        return .{ .kind = draw_clip_pop, .color_rgba = 0, .p = .{ 0, 0, 0, 0, 0, 0 } };
    }

    pub fn rectOutline(x: f32, y: f32, w: f32, h: f32, thickness: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_rect_outline, .color_rgba = color_rgba, .p = .{ x, y, w, h, thickness, 0 } };
    }

    pub fn circleOutline(cx: f32, cy: f32, radius: f32, thickness: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_circle_outline, .color_rgba = color_rgba, .p = .{ cx, cy, radius, thickness, 0, 0 } };
    }

    pub fn roundedRectOutline(x: f32, y: f32, w: f32, h: f32, radius: f32, thickness: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_rounded_rect_outline, .color_rgba = color_rgba, .p = .{ x, y, w, h, radius, thickness } };
    }

    pub fn ellipse(cx: f32, cy: f32, rx: f32, ry: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_ellipse, .color_rgba = color_rgba, .p = .{ cx, cy, rx, ry, 0, 0 } };
    }

    pub fn ellipseOutline(cx: f32, cy: f32, rx: f32, ry: f32, thickness: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_ellipse_outline, .color_rgba = color_rgba, .p = .{ cx, cy, rx, ry, thickness, 0 } };
    }

    pub fn triangle(x0: f32, y0: f32, x1: f32, y1: f32, x2: f32, y2: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_triangle, .color_rgba = color_rgba, .p = .{ x0, y0, x1, y1, x2, y2 } };
    }

    pub fn triangleOutline(x0: f32, y0: f32, x1: f32, y1: f32, x2: f32, y2: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_triangle_outline, .color_rgba = color_rgba, .p = .{ x0, y0, x1, y1, x2, y2 } };
    }

    pub fn arc(cx: f32, cy: f32, radius: f32, start_angle_rad: f32, end_angle_rad: f32, thickness: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_arc, .color_rgba = color_rgba, .p = .{ cx, cy, radius, start_angle_rad, end_angle_rad, thickness } };
    }

    pub fn pie(cx: f32, cy: f32, radius: f32, start_angle_rad: f32, end_angle_rad: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_pie, .color_rgba = color_rgba, .p = .{ cx, cy, radius, start_angle_rad, end_angle_rad, 0 } };
    }

    pub fn quadBezier(x0: f32, y0: f32, cx: f32, cy: f32, x1: f32, y1: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_quad_bezier, .color_rgba = color_rgba, .p = .{ x0, y0, cx, cy, x1, y1 } };
    }

    pub fn pieOutline(cx: f32, cy: f32, radius: f32, start_angle_rad: f32, end_angle_rad: f32, thickness: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_pie_outline, .color_rgba = color_rgba, .p = .{ cx, cy, radius, start_angle_rad, end_angle_rad, thickness } };
    }

    pub fn ring(cx: f32, cy: f32, inner_radius: f32, outer_radius: f32, start_angle_rad: f32, end_angle_rad: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_ring, .color_rgba = color_rgba, .p = .{ cx, cy, inner_radius, outer_radius, start_angle_rad, end_angle_rad } };
    }

    pub fn ringOutline(cx: f32, cy: f32, inner_radius: f32, outer_radius: f32, thickness: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_ring_outline, .color_rgba = color_rgba, .p = .{ cx, cy, inner_radius, outer_radius, thickness, 0 } };
    }

    pub fn capsule(x0: f32, y0: f32, x1: f32, y1: f32, radius: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_capsule, .color_rgba = color_rgba, .p = .{ x0, y0, x1, y1, radius, 0 } };
    }

    pub fn capsuleOutline(x0: f32, y0: f32, x1: f32, y1: f32, radius: f32, thickness: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_capsule_outline, .color_rgba = color_rgba, .p = .{ x0, y0, x1, y1, radius, thickness } };
    }

    pub fn cross(cx: f32, cy: f32, half_size: f32, thickness: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_cross, .color_rgba = color_rgba, .p = .{ cx, cy, half_size, thickness, 0, 0 } };
    }

    pub fn diamond(cx: f32, cy: f32, half_w: f32, half_h: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_diamond, .color_rgba = color_rgba, .p = .{ cx, cy, half_w, half_h, 0, 0 } };
    }

    pub fn diamondOutline(cx: f32, cy: f32, half_w: f32, half_h: f32, thickness: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_diamond_outline, .color_rgba = color_rgba, .p = .{ cx, cy, half_w, half_h, thickness, 0 } };
    }

    pub fn xCross(cx: f32, cy: f32, half_size: f32, thickness: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_x_cross, .color_rgba = color_rgba, .p = .{ cx, cy, half_size, thickness, 0, 0 } };
    }

    pub fn checkmark(cx: f32, cy: f32, size: f32, thickness: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_checkmark, .color_rgba = color_rgba, .p = .{ cx, cy, size, thickness, 0, 0 } };
    }

    pub fn hexagon(cx: f32, cy: f32, radius: f32, rotation_rad: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_hexagon, .color_rgba = color_rgba, .p = .{ cx, cy, radius, rotation_rad, 0, 0 } };
    }

    pub fn hexagonOutline(cx: f32, cy: f32, radius: f32, rotation_rad: f32, thickness: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_hexagon_outline, .color_rgba = color_rgba, .p = .{ cx, cy, radius, rotation_rad, thickness, 0 } };
    }

    pub fn star(cx: f32, cy: f32, outer_radius: f32, inner_radius: f32, rotation_rad: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_star, .color_rgba = color_rgba, .p = .{ cx, cy, outer_radius, inner_radius, rotation_rad, 0 } };
    }

    pub fn starOutline(cx: f32, cy: f32, outer_radius: f32, inner_radius: f32, rotation_rad: f32, thickness: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_star_outline, .color_rgba = color_rgba, .p = .{ cx, cy, outer_radius, inner_radius, rotation_rad, thickness } };
    }

    pub fn pentagon(cx: f32, cy: f32, radius: f32, rotation_rad: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_pentagon, .color_rgba = color_rgba, .p = .{ cx, cy, radius, rotation_rad, 0, 0 } };
    }

    pub fn pentagonOutline(cx: f32, cy: f32, radius: f32, rotation_rad: f32, thickness: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_pentagon_outline, .color_rgba = color_rgba, .p = .{ cx, cy, radius, rotation_rad, thickness, 0 } };
    }

    pub fn octagon(cx: f32, cy: f32, radius: f32, rotation_rad: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_octagon, .color_rgba = color_rgba, .p = .{ cx, cy, radius, rotation_rad, 0, 0 } };
    }

    pub fn octagonOutline(cx: f32, cy: f32, radius: f32, rotation_rad: f32, thickness: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_octagon_outline, .color_rgba = color_rgba, .p = .{ cx, cy, radius, rotation_rad, thickness, 0 } };
    }

    pub fn arrow(x0: f32, y0: f32, x1: f32, y1: f32, head_size: f32, thickness: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_arrow, .color_rgba = color_rgba, .p = .{ x0, y0, x1, y1, head_size, thickness } };
    }

    pub fn dashedLine(x0: f32, y0: f32, x1: f32, y1: f32, thickness: f32, dash_len: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_dashed_line, .color_rgba = color_rgba, .p = .{ x0, y0, x1, y1, thickness, dash_len } };
    }

    pub fn parallelogram(x: f32, y: f32, w: f32, h: f32, skew_x: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_parallelogram, .color_rgba = color_rgba, .p = .{ x, y, w, h, skew_x, 0 } };
    }

    pub fn parallelogramOutline(x: f32, y: f32, w: f32, h: f32, skew_x: f32, thickness: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_parallelogram_outline, .color_rgba = color_rgba, .p = .{ x, y, w, h, skew_x, thickness } };
    }

    pub fn trapezoid(cx: f32, top_y: f32, top_w: f32, bottom_y: f32, bottom_w: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_trapezoid, .color_rgba = color_rgba, .p = .{ cx, top_y, top_w, bottom_y, bottom_w, 0 } };
    }

    pub fn trapezoidOutline(cx: f32, top_y: f32, top_w: f32, bottom_y: f32, bottom_w: f32, thickness: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_trapezoid_outline, .color_rgba = color_rgba, .p = .{ cx, top_y, top_w, bottom_y, bottom_w, thickness } };
    }

    pub fn doubleArrow(x0: f32, y0: f32, x1: f32, y1: f32, head_size: f32, thickness: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_double_arrow, .color_rgba = color_rgba, .p = .{ x0, y0, x1, y1, head_size, thickness } };
    }

    pub fn dottedLine(x0: f32, y0: f32, x1: f32, y1: f32, radius: f32, spacing: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_dotted_line, .color_rgba = color_rgba, .p = .{ x0, y0, x1, y1, radius, spacing } };
    }

    pub fn chevron(cx: f32, cy: f32, size: f32, angle_rad: f32, thickness: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_chevron, .color_rgba = color_rgba, .p = .{ cx, cy, size, angle_rad, thickness, 0 } };
    }

    pub fn rightTriangle(x: f32, y: f32, w: f32, h: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_right_triangle, .color_rgba = color_rgba, .p = .{ x, y, w, h, 0, 0 } };
    }

    pub fn rightTriangleOutline(x: f32, y: f32, w: f32, h: f32, thickness: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_right_triangle_outline, .color_rgba = color_rgba, .p = .{ x, y, w, h, thickness, 0 } };
    }

    pub fn circleSegment(cx: f32, cy: f32, radius: f32, start_angle_rad: f32, end_angle_rad: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_circle_segment, .color_rgba = color_rgba, .p = .{ cx, cy, radius, start_angle_rad, end_angle_rad, 0 } };
    }

    pub fn regularPolygon(cx: f32, cy: f32, radius: f32, sides: f32, rotation_rad: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_regular_polygon, .color_rgba = color_rgba, .p = .{ cx, cy, radius, sides, rotation_rad, 0 } };
    }

    pub fn regularPolygonOutline(cx: f32, cy: f32, radius: f32, sides: f32, rotation_rad: f32, thickness: f32, color_rgba: u32) DrawCmd {
        return .{ .kind = draw_regular_polygon_outline, .color_rgba = color_rgba, .p = .{ cx, cy, radius, sides, rotation_rad, thickness } };
    }
};

comptime {
    if (@sizeOf(DrawCmd) != 32) {
        @compileError("DrawCmd must be exactly 32 bytes to match AmeDrawCmd");
    }
}

pub const abi_version: u32 = 2;
pub const max_canvas_bytes: usize = 256 * 1024 * 1024;

pub const Error = error{AbiVersionMismatch};

/// Reject a native library that does not implement the ABI this binding targets.
pub fn validateAbiVersion(actual: u32) Error!void {
    if (actual != abi_version) return error.AbiVersionMismatch;
}

/// Query and validate the linked library's ABI version before using other symbols.
pub fn ensureAbiCompatible() Error!void {
    try validateAbiVersion(ame_ui_abi_version());
}

pub extern "c" fn ame_ui_abi_version() u32;
pub extern "c" fn ame_runtime_theme(runtime: ?*const Runtime) i32;
pub extern "c" fn ame_runtime_set_theme(runtime: ?*Runtime, theme: i32, error_out: ?*?[*:0]u8) i32;
pub extern "c" fn ame_runtime_new(source: [*:0]const u8, error_out: ?*?[*:0]u8) ?*Runtime;
pub extern "c" fn ame_runtime_new_with_edition(source: [*:0]const u8, edition: u32, error_out: ?*?[*:0]u8) ?*Runtime;
pub extern "c" fn ame_runtime_invoke(runtime: ?*Runtime, action: [*:0]const u8, error_out: ?*?[*:0]u8) i32;
pub extern "c" fn ame_runtime_emit_text_change(runtime: ?*Runtime, action: [*:0]const u8, value: [*:0]const u8, error_out: ?*?[*:0]u8) i32;
pub extern "c" fn ame_runtime_emit_string_action(runtime: ?*Runtime, action: [*:0]const u8, value: [*:0]const u8, error_out: ?*?[*:0]u8) i32;
pub extern "c" fn ame_runtime_emit_checkbox_change(runtime: ?*Runtime, action: [*:0]const u8, checked: i32, error_out: ?*?[*:0]u8) i32;
pub extern "c" fn ame_runtime_emit_number_change(runtime: ?*Runtime, action: [*:0]const u8, value: f64, error_out: ?*?[*:0]u8) i32;
pub extern "c" fn ame_runtime_next_action(runtime: ?*Runtime) ?[*:0]u8;
pub extern "c" fn ame_runtime_next_event_json(runtime: ?*Runtime) ?[*:0]u8;
pub extern "c" fn ame_runtime_view_json(runtime: ?*Runtime) ?[*:0]u8;
pub extern "c" fn ame_runtime_app_name(runtime: ?*const Runtime) ?[*:0]u8;
pub extern "c" fn ame_runtime_get_int(runtime: ?*const Runtime, name: [*:0]const u8, output: *i64) i32;
pub extern "c" fn ame_runtime_get_float(runtime: ?*const Runtime, name: [*:0]const u8, output: *f64) i32;
pub extern "c" fn ame_runtime_get_bool(runtime: ?*const Runtime, name: [*:0]const u8, output: *i32) i32;
pub extern "c" fn ame_runtime_get_string(runtime: ?*const Runtime, name: [*:0]const u8) ?[*:0]u8;
pub extern "c" fn ame_runtime_set_int(runtime: ?*Runtime, name: [*:0]const u8, value: i64, error_out: ?*?[*:0]u8) i32;
pub extern "c" fn ame_runtime_set_float(runtime: ?*Runtime, name: [*:0]const u8, value: f64, error_out: ?*?[*:0]u8) i32;
pub extern "c" fn ame_runtime_set_bool(runtime: ?*Runtime, name: [*:0]const u8, value: i32, error_out: ?*?[*:0]u8) i32;
pub extern "c" fn ame_runtime_set_string(runtime: ?*Runtime, name: [*:0]const u8, value: [*:0]const u8, error_out: ?*?[*:0]u8) i32;
pub extern "c" fn ame_runtime_set_binding_json(runtime: ?*Runtime, name: [*:0]const u8, json: [*:0]const u8, error_out: ?*?[*:0]u8) i32;
pub extern "c" fn ame_runtime_window_json(runtime: ?*const Runtime) ?[*:0]u8;
pub extern "c" fn ame_runtime_free(runtime: ?*Runtime) void;
pub extern "c" fn ame_string_free(value: ?[*:0]u8) void;

pub extern "c" fn ame_canvas_new(width: u32, height: u32) ?*Canvas;
pub extern "c" fn ame_canvas_free(canvas: ?*Canvas) void;
pub extern "c" fn ame_canvas_resize(canvas: ?*Canvas, width: u32, height: u32) i32;
pub extern "c" fn ame_canvas_clear(canvas: ?*Canvas, color_rgba: u32) i32;
pub extern "c" fn ame_canvas_set_rgba(canvas: ?*Canvas, width: u32, height: u32, pixels: [*]const u8, byte_len: usize) i32;
pub extern "c" fn ame_canvas_blit_rgba(canvas: ?*Canvas, dst_x: i32, dst_y: i32, src_w: u32, src_h: u32, src_pixels: [*]const u8, src_byte_len: usize) i32;
pub extern "c" fn ame_canvas_blit_rgba_region(canvas: ?*Canvas, src_w: u32, src_h: u32, src_pixels: [*]const u8, src_byte_len: usize, src_x: u32, src_y: u32, region_w: u32, region_h: u32, dst_x: i32, dst_y: i32, dst_w: u32, dst_h: u32) i32;
pub extern "c" fn ame_canvas_copy_rgba(canvas: ?*const Canvas, out_pixels: [*]u8, out_byte_len: usize) i32;
pub extern "c" fn ame_canvas_submit_commands(canvas: ?*Canvas, cmds: [*]const DrawCmd, count: usize) i32;
pub extern "c" fn ame_canvas_rgba_ptr(canvas: ?*const Canvas, out_width: ?*u32, out_height: ?*u32, out_byte_len: ?*usize) ?[*]const u8;
pub extern "c" fn ame_canvas_command_count(canvas: ?*const Canvas) usize;

/// Submit a Zig slice of `DrawCmd` directly with zero JSON overhead.
pub fn submitCommands(canvas: *Canvas, cmds: []const DrawCmd) bool {
    return ame_canvas_submit_commands(canvas, cmds.ptr, cmds.len) == 1;
}

/// Checked RGBA8 byte length for a canvas size, matching the native allocation cap.
pub fn checkedRgbaByteLen(width: u32, height: u32) ?usize {
    if (width == 0 or height == 0) return null;
    const pixels = std.math.mul(usize, @as(usize, width), @as(usize, height)) catch return null;
    const bytes = std.math.mul(usize, pixels, 4) catch return null;
    return if (bytes <= max_canvas_bytes) bytes else null;
}

/// Borrow the canvas RGBA8 buffer directly (valid until resize/set_rgba/free).
pub fn rgbaSlice(canvas: *const Canvas) ?[]const u8 {
    var w: u32 = 0;
    var h: u32 = 0;
    var len: usize = 0;
    const ptr = ame_canvas_rgba_ptr(canvas, &w, &h, &len) orelse return null;
    const expected = checkedRgbaByteLen(w, h) orelse return null;
    if (len != expected) return null;
    if (len > std.math.maxInt(isize)) return null;
    return ptr[0..len];
}

test "DrawCmd is 32 bytes" {
    try std.testing.expectEqual(@as(usize, 32), @sizeOf(DrawCmd));
}

test "ABI version matches the C header" {
    try std.testing.expectEqual(@as(u32, 2), abi_version);
    try validateAbiVersion(abi_version);
    try std.testing.expectError(error.AbiVersionMismatch, validateAbiVersion(0));
    try std.testing.expectError(error.AbiVersionMismatch, validateAbiVersion(abi_version + 1));
}

test "checkedRgbaByteLen rejects zero, overflow, and oversized buffers" {
    try std.testing.expectEqual(@as(?usize, 16 * 16 * 4), checkedRgbaByteLen(16, 16));
    try std.testing.expectEqual(@as(?usize, null), checkedRgbaByteLen(0, 16));
    try std.testing.expectEqual(@as(?usize, null), checkedRgbaByteLen(16, 0));
    try std.testing.expectEqual(@as(?usize, null), checkedRgbaByteLen(std.math.maxInt(u32), std.math.maxInt(u32)));
    try std.testing.expectEqual(@as(?usize, null), checkedRgbaByteLen(0x4000, 0x4000));
}
