// Minimal dependency-free C# P/Invoke binding for the AmeUI C ABI v2 (include/ame_ui.h).
using System;
using System.Runtime.InteropServices;

namespace AmeUI;

public static class AmeDrawKind
{
    public const uint Rect = 1;
    public const uint RoundedRect = 2;
    public const uint Line = 3;
    public const uint Circle = 4;
    public const uint ClipPush = 5;
    public const uint ClipPop = 6;
    public const uint RectOutline = 7;
    public const uint CircleOutline = 8;
    public const uint RoundedRectOutline = 9;
    public const uint Ellipse = 10;
    public const uint EllipseOutline = 11;
    public const uint Triangle = 12;
    public const uint TriangleOutline = 13;
    public const uint Arc = 14;
    public const uint Pie = 15;
    public const uint QuadBezier = 16;
    public const uint PieOutline = 17;
    public const uint Ring = 18;
    public const uint RingOutline = 19;
    public const uint Capsule = 20;
    public const uint CapsuleOutline = 21;
    public const uint Cross = 22;
    public const uint Diamond = 23;
    public const uint DiamondOutline = 24;
    public const uint XCross = 25;
    public const uint Checkmark = 26;
    public const uint Hexagon = 27;
    public const uint HexagonOutline = 28;
    public const uint Star = 29;
    public const uint StarOutline = 30;
    public const uint Pentagon = 31;
    public const uint PentagonOutline = 32;
    public const uint Octagon = 33;
    public const uint OctagonOutline = 34;
    public const uint Arrow = 35;
    public const uint DashedLine = 36;
    public const uint Parallelogram = 37;
    public const uint ParallelogramOutline = 38;
    public const uint Trapezoid = 39;
    public const uint TrapezoidOutline = 40;
    public const uint DoubleArrow = 41;
    public const uint DottedLine = 42;
    public const uint Chevron = 43;
    public const uint RightTriangle = 44;
    public const uint RightTriangleOutline = 45;
    public const uint CircleSegment = 46;
    public const uint RegularPolygon = 47;
    public const uint RegularPolygonOutline = 48;
}

/// <summary>Fixed-size 32-byte POD draw command matching AmeDrawCmd in include/ame_ui.h.</summary>
[StructLayout(LayoutKind.Sequential)]
public struct AmeDrawCmd
{
    public uint Kind;
    public uint ColorRgba;
    public float P0;
    public float P1;
    public float P2;
    public float P3;
    public float P4;
    public float P5;

    public static AmeDrawCmd Rect(float x, float y, float w, float h, uint colorRgba) =>
        new() { Kind = AmeDrawKind.Rect, ColorRgba = colorRgba, P0 = x, P1 = y, P2 = w, P3 = h };

    public static AmeDrawCmd RoundedRect(float x, float y, float w, float h, float radius, uint colorRgba) =>
        new() { Kind = AmeDrawKind.RoundedRect, ColorRgba = colorRgba, P0 = x, P1 = y, P2 = w, P3 = h, P4 = radius };

    public static AmeDrawCmd Line(float x0, float y0, float x1, float y1, float thickness, uint colorRgba) =>
        new() { Kind = AmeDrawKind.Line, ColorRgba = colorRgba, P0 = x0, P1 = y0, P2 = x1, P3 = y1, P4 = thickness };

    public static AmeDrawCmd Circle(float cx, float cy, float radius, uint colorRgba) =>
        new() { Kind = AmeDrawKind.Circle, ColorRgba = colorRgba, P0 = cx, P1 = cy, P2 = radius };

    public static AmeDrawCmd ClipPush(float x, float y, float w, float h) =>
        new() { Kind = AmeDrawKind.ClipPush, ColorRgba = 0, P0 = x, P1 = y, P2 = w, P3 = h };

    public static AmeDrawCmd ClipPop() =>
        new() { Kind = AmeDrawKind.ClipPop, ColorRgba = 0 };

    public static AmeDrawCmd RectOutline(float x, float y, float w, float h, float thickness, uint colorRgba) =>
        new() { Kind = AmeDrawKind.RectOutline, ColorRgba = colorRgba, P0 = x, P1 = y, P2 = w, P3 = h, P4 = thickness };

    public static AmeDrawCmd RoundedRectOutline(float x, float y, float w, float h, float radius, float thickness, uint colorRgba) =>
        new() { Kind = AmeDrawKind.RoundedRectOutline, ColorRgba = colorRgba, P0 = x, P1 = y, P2 = w, P3 = h, P4 = radius, P5 = thickness };

    public static AmeDrawCmd CircleOutline(float cx, float cy, float radius, float thickness, uint colorRgba) =>
        new() { Kind = AmeDrawKind.CircleOutline, ColorRgba = colorRgba, P0 = cx, P1 = cy, P2 = radius, P3 = thickness };

    public static AmeDrawCmd Ellipse(float cx, float cy, float rx, float ry, uint colorRgba) =>
        new() { Kind = AmeDrawKind.Ellipse, ColorRgba = colorRgba, P0 = cx, P1 = cy, P2 = rx, P3 = ry };

    public static AmeDrawCmd EllipseOutline(float cx, float cy, float rx, float ry, float thickness, uint colorRgba) =>
        new() { Kind = AmeDrawKind.EllipseOutline, ColorRgba = colorRgba, P0 = cx, P1 = cy, P2 = rx, P3 = ry, P4 = thickness };

    public static AmeDrawCmd Triangle(float x0, float y0, float x1, float y1, float x2, float y2, uint colorRgba) =>
        new() { Kind = AmeDrawKind.Triangle, ColorRgba = colorRgba, P0 = x0, P1 = y0, P2 = x1, P3 = y1, P4 = x2, P5 = y2 };

    public static AmeDrawCmd TriangleOutline(float x0, float y0, float x1, float y1, float x2, float y2, uint colorRgba) =>
        new() { Kind = AmeDrawKind.TriangleOutline, ColorRgba = colorRgba, P0 = x0, P1 = y0, P2 = x1, P3 = y1, P4 = x2, P5 = y2 };

    public static AmeDrawCmd Arc(float cx, float cy, float radius, float startAngleRad, float endAngleRad, float thickness, uint colorRgba) =>
        new() { Kind = AmeDrawKind.Arc, ColorRgba = colorRgba, P0 = cx, P1 = cy, P2 = radius, P3 = startAngleRad, P4 = endAngleRad, P5 = thickness };

    public static AmeDrawCmd Pie(float cx, float cy, float radius, float startAngleRad, float endAngleRad, uint colorRgba) =>
        new() { Kind = AmeDrawKind.Pie, ColorRgba = colorRgba, P0 = cx, P1 = cy, P2 = radius, P3 = startAngleRad, P4 = endAngleRad };

    public static AmeDrawCmd QuadBezier(float x0, float y0, float cx, float cy, float x1, float y1, uint colorRgba) =>
        new() { Kind = AmeDrawKind.QuadBezier, ColorRgba = colorRgba, P0 = x0, P1 = y0, P2 = cx, P3 = cy, P4 = x1, P5 = y1 };

    public static AmeDrawCmd PieOutline(float cx, float cy, float radius, float startAngleRad, float endAngleRad, float thickness, uint colorRgba) =>
        new() { Kind = AmeDrawKind.PieOutline, ColorRgba = colorRgba, P0 = cx, P1 = cy, P2 = radius, P3 = startAngleRad, P4 = endAngleRad, P5 = thickness };

    public static AmeDrawCmd Ring(float cx, float cy, float innerRadius, float outerRadius, float startAngleRad, float endAngleRad, uint colorRgba) =>
        new() { Kind = AmeDrawKind.Ring, ColorRgba = colorRgba, P0 = cx, P1 = cy, P2 = innerRadius, P3 = outerRadius, P4 = startAngleRad, P5 = endAngleRad };

    public static AmeDrawCmd RingOutline(float cx, float cy, float innerRadius, float outerRadius, float thickness, uint colorRgba) =>
        new() { Kind = AmeDrawKind.RingOutline, ColorRgba = colorRgba, P0 = cx, P1 = cy, P2 = innerRadius, P3 = outerRadius, P4 = thickness };

    public static AmeDrawCmd Capsule(float x0, float y0, float x1, float y1, float radius, uint colorRgba) =>
        new() { Kind = AmeDrawKind.Capsule, ColorRgba = colorRgba, P0 = x0, P1 = y0, P2 = x1, P3 = y1, P4 = radius };

    public static AmeDrawCmd CapsuleOutline(float x0, float y0, float x1, float y1, float radius, float thickness, uint colorRgba) =>
        new() { Kind = AmeDrawKind.CapsuleOutline, ColorRgba = colorRgba, P0 = x0, P1 = y0, P2 = x1, P3 = y1, P4 = radius, P5 = thickness };

    public static AmeDrawCmd Cross(float cx, float cy, float halfSize, float thickness, uint colorRgba) =>
        new() { Kind = AmeDrawKind.Cross, ColorRgba = colorRgba, P0 = cx, P1 = cy, P2 = halfSize, P3 = thickness };

    public static AmeDrawCmd Diamond(float cx, float cy, float halfW, float halfH, uint colorRgba) =>
        new() { Kind = AmeDrawKind.Diamond, ColorRgba = colorRgba, P0 = cx, P1 = cy, P2 = halfW, P3 = halfH };

    public static AmeDrawCmd DiamondOutline(float cx, float cy, float halfW, float halfH, float thickness, uint colorRgba) =>
        new() { Kind = AmeDrawKind.DiamondOutline, ColorRgba = colorRgba, P0 = cx, P1 = cy, P2 = halfW, P3 = halfH, P4 = thickness };

    public static AmeDrawCmd XCross(float cx, float cy, float halfSize, float thickness, uint colorRgba) =>
        new() { Kind = AmeDrawKind.XCross, ColorRgba = colorRgba, P0 = cx, P1 = cy, P2 = halfSize, P3 = thickness };

    public static AmeDrawCmd Checkmark(float cx, float cy, float size, float thickness, uint colorRgba) =>
        new() { Kind = AmeDrawKind.Checkmark, ColorRgba = colorRgba, P0 = cx, P1 = cy, P2 = size, P3 = thickness };

    public static AmeDrawCmd Hexagon(float cx, float cy, float radius, float rotationRad, uint colorRgba) =>
        new() { Kind = AmeDrawKind.Hexagon, ColorRgba = colorRgba, P0 = cx, P1 = cy, P2 = radius, P3 = rotationRad };

    public static AmeDrawCmd HexagonOutline(float cx, float cy, float radius, float rotationRad, float thickness, uint colorRgba) =>
        new() { Kind = AmeDrawKind.HexagonOutline, ColorRgba = colorRgba, P0 = cx, P1 = cy, P2 = radius, P3 = rotationRad, P4 = thickness };

    public static AmeDrawCmd Star(float cx, float cy, float outerRadius, float innerRadius, float rotationRad, uint colorRgba) =>
        new() { Kind = AmeDrawKind.Star, ColorRgba = colorRgba, P0 = cx, P1 = cy, P2 = outerRadius, P3 = innerRadius, P4 = rotationRad };

    public static AmeDrawCmd StarOutline(float cx, float cy, float outerRadius, float innerRadius, float rotationRad, float thickness, uint colorRgba) =>
        new() { Kind = AmeDrawKind.StarOutline, ColorRgba = colorRgba, P0 = cx, P1 = cy, P2 = outerRadius, P3 = innerRadius, P4 = rotationRad, P5 = thickness };

    public static AmeDrawCmd Pentagon(float cx, float cy, float radius, float rotationRad, uint colorRgba) =>
        new() { Kind = AmeDrawKind.Pentagon, ColorRgba = colorRgba, P0 = cx, P1 = cy, P2 = radius, P3 = rotationRad };

    public static AmeDrawCmd PentagonOutline(float cx, float cy, float radius, float rotationRad, float thickness, uint colorRgba) =>
        new() { Kind = AmeDrawKind.PentagonOutline, ColorRgba = colorRgba, P0 = cx, P1 = cy, P2 = radius, P3 = rotationRad, P4 = thickness };

    public static AmeDrawCmd Octagon(float cx, float cy, float radius, float rotationRad, uint colorRgba) =>
        new() { Kind = AmeDrawKind.Octagon, ColorRgba = colorRgba, P0 = cx, P1 = cy, P2 = radius, P3 = rotationRad };

    public static AmeDrawCmd OctagonOutline(float cx, float cy, float radius, float rotationRad, float thickness, uint colorRgba) =>
        new() { Kind = AmeDrawKind.OctagonOutline, ColorRgba = colorRgba, P0 = cx, P1 = cy, P2 = radius, P3 = rotationRad, P4 = thickness };

    public static AmeDrawCmd Arrow(float x0, float y0, float x1, float y1, float headSize, float thickness, uint colorRgba) =>
        new() { Kind = AmeDrawKind.Arrow, ColorRgba = colorRgba, P0 = x0, P1 = y0, P2 = x1, P3 = y1, P4 = headSize, P5 = thickness };

    public static AmeDrawCmd DashedLine(float x0, float y0, float x1, float y1, float thickness, float dashLen, uint colorRgba) =>
        new() { Kind = AmeDrawKind.DashedLine, ColorRgba = colorRgba, P0 = x0, P1 = y0, P2 = x1, P3 = y1, P4 = thickness, P5 = dashLen };

    public static AmeDrawCmd Parallelogram(float x, float y, float w, float h, float skewX, uint colorRgba) =>
        new() { Kind = AmeDrawKind.Parallelogram, ColorRgba = colorRgba, P0 = x, P1 = y, P2 = w, P3 = h, P4 = skewX };

    public static AmeDrawCmd ParallelogramOutline(float x, float y, float w, float h, float skewX, float thickness, uint colorRgba) =>
        new() { Kind = AmeDrawKind.ParallelogramOutline, ColorRgba = colorRgba, P0 = x, P1 = y, P2 = w, P3 = h, P4 = skewX, P5 = thickness };

    public static AmeDrawCmd Trapezoid(float cx, float topY, float topW, float bottomY, float bottomW, uint colorRgba) =>
        new() { Kind = AmeDrawKind.Trapezoid, ColorRgba = colorRgba, P0 = cx, P1 = topY, P2 = topW, P3 = bottomY, P4 = bottomW };

    public static AmeDrawCmd TrapezoidOutline(float cx, float topY, float topW, float bottomY, float bottomW, float thickness, uint colorRgba) =>
        new() { Kind = AmeDrawKind.TrapezoidOutline, ColorRgba = colorRgba, P0 = cx, P1 = topY, P2 = topW, P3 = bottomY, P4 = bottomW, P5 = thickness };

    public static AmeDrawCmd DoubleArrow(float x0, float y0, float x1, float y1, float headSize, float thickness, uint colorRgba) =>
        new() { Kind = AmeDrawKind.DoubleArrow, ColorRgba = colorRgba, P0 = x0, P1 = y0, P2 = x1, P3 = y1, P4 = headSize, P5 = thickness };

    public static AmeDrawCmd DottedLine(float x0, float y0, float x1, float y1, float radius, float spacing, uint colorRgba) =>
        new() { Kind = AmeDrawKind.DottedLine, ColorRgba = colorRgba, P0 = x0, P1 = y0, P2 = x1, P3 = y1, P4 = radius, P5 = spacing };

    public static AmeDrawCmd Chevron(float cx, float cy, float size, float angleRad, float thickness, uint colorRgba) =>
        new() { Kind = AmeDrawKind.Chevron, ColorRgba = colorRgba, P0 = cx, P1 = cy, P2 = size, P3 = angleRad, P4 = thickness };

    public static AmeDrawCmd RightTriangle(float x, float y, float w, float h, uint colorRgba) =>
        new() { Kind = AmeDrawKind.RightTriangle, ColorRgba = colorRgba, P0 = x, P1 = y, P2 = w, P3 = h };

    public static AmeDrawCmd RightTriangleOutline(float x, float y, float w, float h, float thickness, uint colorRgba) =>
        new() { Kind = AmeDrawKind.RightTriangleOutline, ColorRgba = colorRgba, P0 = x, P1 = y, P2 = w, P3 = h, P4 = thickness };

    public static AmeDrawCmd CircleSegment(float cx, float cy, float radius, float startAngleRad, float endAngleRad, uint colorRgba) =>
        new() { Kind = AmeDrawKind.CircleSegment, ColorRgba = colorRgba, P0 = cx, P1 = cy, P2 = radius, P3 = startAngleRad, P4 = endAngleRad };

    public static AmeDrawCmd RegularPolygon(float cx, float cy, float radius, float sides, float rotationRad, uint colorRgba) =>
        new() { Kind = AmeDrawKind.RegularPolygon, ColorRgba = colorRgba, P0 = cx, P1 = cy, P2 = radius, P3 = sides, P4 = rotationRad };

    public static AmeDrawCmd RegularPolygonOutline(float cx, float cy, float radius, float sides, float rotationRad, float thickness, uint colorRgba) =>
        new() { Kind = AmeDrawKind.RegularPolygonOutline, ColorRgba = colorRgba, P0 = cx, P1 = cy, P2 = radius, P3 = sides, P4 = rotationRad, P5 = thickness };
}

public static class AmeNative
{
    public const string LibraryName = "ame_ui";

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern uint ame_ui_abi_version();

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern int ame_runtime_theme(IntPtr runtime);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern int ame_runtime_set_theme(IntPtr runtime, int theme, ref IntPtr errorOut);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr ame_runtime_new([MarshalAs(UnmanagedType.LPUTF8Str)] string source, ref IntPtr errorOut);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr ame_runtime_new_with_edition([MarshalAs(UnmanagedType.LPUTF8Str)] string source, uint edition, ref IntPtr errorOut);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern int ame_runtime_invoke(IntPtr runtime, [MarshalAs(UnmanagedType.LPUTF8Str)] string action, ref IntPtr errorOut);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern int ame_runtime_emit_text_change(IntPtr runtime, [MarshalAs(UnmanagedType.LPUTF8Str)] string action, [MarshalAs(UnmanagedType.LPUTF8Str)] string value, ref IntPtr errorOut);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern int ame_runtime_emit_string_action(IntPtr runtime, [MarshalAs(UnmanagedType.LPUTF8Str)] string action, [MarshalAs(UnmanagedType.LPUTF8Str)] string value, ref IntPtr errorOut);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern int ame_runtime_emit_checkbox_change(IntPtr runtime, [MarshalAs(UnmanagedType.LPUTF8Str)] string action, int checkedValue, ref IntPtr errorOut);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern int ame_runtime_emit_number_change(IntPtr runtime, [MarshalAs(UnmanagedType.LPUTF8Str)] string action, double value, ref IntPtr errorOut);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr ame_runtime_next_action(IntPtr runtime);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr ame_runtime_next_event_json(IntPtr runtime);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr ame_runtime_app_name(IntPtr runtime);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr ame_runtime_window_json(IntPtr runtime);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern int ame_runtime_get_int(IntPtr runtime, [MarshalAs(UnmanagedType.LPUTF8Str)] string name, out long output);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern int ame_runtime_get_float(IntPtr runtime, [MarshalAs(UnmanagedType.LPUTF8Str)] string name, out double output);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern int ame_runtime_get_bool(IntPtr runtime, [MarshalAs(UnmanagedType.LPUTF8Str)] string name, out int output);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr ame_runtime_get_string(IntPtr runtime, [MarshalAs(UnmanagedType.LPUTF8Str)] string name);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern int ame_runtime_set_int(IntPtr runtime, [MarshalAs(UnmanagedType.LPUTF8Str)] string name, long value, ref IntPtr errorOut);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern int ame_runtime_set_float(IntPtr runtime, [MarshalAs(UnmanagedType.LPUTF8Str)] string name, double value, ref IntPtr errorOut);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern int ame_runtime_set_bool(IntPtr runtime, [MarshalAs(UnmanagedType.LPUTF8Str)] string name, int value, ref IntPtr errorOut);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern int ame_runtime_set_string(IntPtr runtime, [MarshalAs(UnmanagedType.LPUTF8Str)] string name, [MarshalAs(UnmanagedType.LPUTF8Str)] string value, ref IntPtr errorOut);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern int ame_runtime_set_binding_json(IntPtr runtime, [MarshalAs(UnmanagedType.LPUTF8Str)] string name, [MarshalAs(UnmanagedType.LPUTF8Str)] string json, ref IntPtr errorOut);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr ame_runtime_view_json(IntPtr runtime);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern void ame_runtime_free(IntPtr runtime);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern void ame_string_free(IntPtr value);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr ame_canvas_new(uint width, uint height);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern void ame_canvas_free(IntPtr canvas);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern int ame_canvas_resize(IntPtr canvas, uint width, uint height);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern int ame_canvas_clear(IntPtr canvas, uint colorRgba);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern int ame_canvas_set_rgba(IntPtr canvas, uint width, uint height, byte[] pixels, nuint byteLen);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern int ame_canvas_blit_rgba(IntPtr canvas, int dstX, int dstY, uint srcW, uint srcH, byte[] srcPixels, nuint srcByteLen);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern int ame_canvas_blit_rgba_region(IntPtr canvas, uint srcW, uint srcH, byte[] srcPixels, nuint srcByteLen, uint srcX, uint srcY, uint regionW, uint regionH, int dstX, int dstY, uint dstW, uint dstH);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern int ame_canvas_copy_rgba(IntPtr canvas, byte[] outPixels, nuint outByteLen);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern int ame_canvas_submit_commands(IntPtr canvas, AmeDrawCmd[] cmds, nuint count);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern IntPtr ame_canvas_rgba_ptr(IntPtr canvas, out uint outWidth, out uint outHeight, out nuint outByteLen);

    [DllImport(LibraryName, CallingConvention = CallingConvention.Cdecl)]
    public static extern nuint ame_canvas_command_count(IntPtr canvas);

    public static string? TakeOwnedString(IntPtr ptr)
    {
        if (ptr == IntPtr.Zero) return null;
        try
        {
            return Marshal.PtrToStringUTF8(ptr);
        }
        finally
        {
            ame_string_free(ptr);
        }
    }
}
