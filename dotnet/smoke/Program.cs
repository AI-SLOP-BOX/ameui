using System;
using AmeUI;

const string source = """
app Counter {
  window { title: "DotNet" size: 640, 480 }
  bind count: Int = 0;
  view { Text("Count: {count}") }
}
""";

if (AmeNative.ame_ui_abi_version() != 2)
{
    Console.Error.WriteLine($"unexpected ABI version {AmeNative.ame_ui_abi_version()}");
    return 1;
}

var error = IntPtr.Zero;
var runtime = AmeNative.ame_runtime_new(source, ref error);
if (runtime == IntPtr.Zero)
{
    Console.Error.WriteLine(AmeNative.TakeOwnedString(error) ?? "failed to compile Ame source");
    return 1;
}

try
{
    var appName = AmeNative.TakeOwnedString(AmeNative.ame_runtime_app_name(runtime));
    if (appName != "Counter")
    {
        Console.Error.WriteLine($"unexpected app name {appName}");
        return 1;
    }

    if (AmeNative.ame_runtime_get_int(runtime, "count", out var before) != 1 || before != 0)
    {
        Console.Error.WriteLine($"unexpected initial count {before}");
        return 1;
    }

    if (AmeNative.ame_runtime_set_int(runtime, "count", 42, ref error) != 1 ||
        AmeNative.ame_runtime_get_int(runtime, "count", out var after) != 1 ||
        after != 42)
    {
        Console.Error.WriteLine(AmeNative.TakeOwnedString(error) ?? "set/get int failed");
        return 1;
    }
}
finally
{
    AmeNative.ame_runtime_free(runtime);
}

var canvas = AmeNative.ame_canvas_new(8, 8);
if (canvas == IntPtr.Zero)
{
    Console.Error.WriteLine("failed to create canvas");
    return 1;
}

try
{
    if (AmeNative.ame_canvas_clear(canvas, 0x000000FF) != 1 ||
        AmeNative.ame_canvas_submit_commands(canvas, [new AmeDrawCmd { Kind = AmeDrawKind.Rect, ColorRgba = 0xFF0000FF, P0 = 1, P1 = 1, P2 = 4, P3 = 4 }], 1) != 1 ||
        AmeNative.ame_canvas_command_count(canvas) != 1)
    {
        Console.Error.WriteLine("canvas round trip failed");
        return 1;
    }
}
finally
{
    AmeNative.ame_canvas_free(canvas);
}

Console.WriteLine("dotnet binding smoke OK");
return 0;
