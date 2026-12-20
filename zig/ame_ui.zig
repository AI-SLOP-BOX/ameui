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

/// Fixed-size 32-byte POD draw command matching `AmeDrawCmd` in `include/ame_ui.h`.
pub const DrawCmd = extern struct {
    kind: u32,
    /// Packed `0xRRGGBBAA` color.
    color_rgba: u32,
    p: [6]f32,
};

comptime {
    if (@sizeOf(DrawCmd) != 32) {
        @compileError("DrawCmd must be exactly 32 bytes to match AmeDrawCmd");
    }
}

pub extern "c" fn ame_ui_abi_version() u32;
pub extern "c" fn ame_runtime_theme(runtime: ?*const Runtime) i32;
pub extern "c" fn ame_runtime_set_theme(runtime: ?*Runtime, theme: i32, error_out: ?*?*[*:0]u8) i32;
pub extern "c" fn ame_runtime_new(source: [*:0]const u8, error_out: ?*?[*:0]u8) ?*Runtime;
pub extern "c" fn ame_runtime_new_with_edition(source: [*:0]const u8, edition: u32, error_out: ?*?[*:0]u8) ?*Runtime;
pub extern "c" fn ame_runtime_invoke(runtime: ?*Runtime, action: [*:0]const u8, error_out: ?*?[*:0]u8) i32;
pub extern "c" fn ame_runtime_emit_text_change(runtime: ?*Runtime, action: [*:0]const u8, value: [*:0]const u8, error_out: ?*?[*:0]u8) i32;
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
pub extern "c" fn ame_canvas_copy_rgba(canvas: ?*const Canvas, out_pixels: [*]u8, out_byte_len: usize) i32;
pub extern "c" fn ame_canvas_submit_commands(canvas: ?*Canvas, cmds: [*]const DrawCmd, count: usize) i32;
pub extern "c" fn ame_canvas_rgba_ptr(canvas: ?*const Canvas, out_width: ?*u32, out_height: ?*u32, out_byte_len: ?*usize) ?[*]const u8;
pub extern "c" fn ame_canvas_command_count(canvas: ?*const Canvas) usize;

/// Submit a Zig slice of `DrawCmd` directly with zero JSON overhead.
pub fn submitCommands(canvas: *Canvas, cmds: []const DrawCmd) bool {
    return ame_canvas_submit_commands(canvas, cmds.ptr, cmds.len) == 1;
}

/// Borrow the canvas RGBA8 buffer directly (valid until resize/set_rgba/free).
pub fn rgbaSlice(canvas: *const Canvas) ?[]const u8 {
    var w: u32 = 0;
    var h: u32 = 0;
    var len: usize = 0;
    const ptr = ame_canvas_rgba_ptr(canvas, &w, &h, &len) orelse return null;
    return ptr[0..len];
}

test "DrawCmd is 32 bytes" {
    try std.testing.expectEqual(@as(usize, 32), @sizeOf(DrawCmd));
}
