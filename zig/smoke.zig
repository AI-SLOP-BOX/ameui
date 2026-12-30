const std = @import("std");
const ame = @import("ame_ui.zig");

const source = "app Counter { window { title: \"Zig\" size: 640, 480 } bind count: Int = 0; view { Text(\"Count: {count}\") } }";

pub fn main() !void {
    if (ame.ame_ui_abi_version() != 2) return error.UnexpectedAbiVersion;

    var err: ?[*:0]u8 = null;
    const runtime = ame.ame_runtime_new(source, &err) orelse return error.RuntimeCompileFailed;
    defer ame.ame_runtime_free(runtime);

    const name_ptr = ame.ame_runtime_app_name(runtime) orelse return error.MissingAppName;
    const name = std.mem.span(name_ptr);
    defer ame.ame_string_free(name_ptr);
    if (!std.mem.eql(u8, name, "Counter")) return error.UnexpectedAppName;

    if (ame.ame_runtime_set_int(runtime, "count", 42, &err) != 1) return error.SetIntFailed;
    var count: i64 = 0;
    if (ame.ame_runtime_get_int(runtime, "count", &count) != 1 or count != 42) return error.GetIntFailed;

    const canvas = ame.ame_canvas_new(8, 8) orelse return error.CanvasCreateFailed;
    defer ame.ame_canvas_free(canvas);
    if (ame.ame_canvas_clear(canvas, 0x000000FF) != 1) return error.CanvasClearFailed;
    var commands = [_]ame.DrawCmd{ame.DrawCmd.rect(1, 1, 4, 4, 0xFF0000FF)};
    if (!ame.submitCommands(canvas, &commands)) return error.CanvasSubmitFailed;
    if (ame.ame_canvas_command_count(canvas) != 1) return error.CanvasCommandCountMismatch;

    std.debug.print("zig binding smoke OK\n", .{});
}
