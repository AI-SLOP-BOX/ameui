// Minimal dependency-free C# P/Invoke binding for the AmeUI C ABI v2 (include/ame_ui.h).
using System;
using System.Runtime.InteropServices;
using Microsoft.Win32.SafeHandles;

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
    public const uint ExpectedAbiVersion = 2;

    private static readonly object AbiGate = new();
    private static bool _abiVerified;

    public static void EnsureAbiCompatible()
    {
        if (_abiVerified) return;
        lock (AbiGate)
        {
            if (_abiVerified) return;
            uint actual = ame_ui_abi_version();
            if (actual != ExpectedAbiVersion)
            {
                throw new NotSupportedException(
                    $"AmeUI native library ABI version {actual} is incompatible with binding version {ExpectedAbiVersion}");
            }
            _abiVerified = true;
        }
    }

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

public sealed class SafeRuntimeHandle : SafeHandleZeroOrMinusOneIsInvalid
{
    public SafeRuntimeHandle(IntPtr handle) : base(true)
    {
        SetHandle(handle);
    }

    protected override bool ReleaseHandle()
    {
        AmeNative.ame_runtime_free(handle);
        return true;
    }
}

public sealed class SafeCanvasHandle : SafeHandleZeroOrMinusOneIsInvalid
{
    public SafeCanvasHandle(IntPtr handle) : base(true)
    {
        SetHandle(handle);
    }

    protected override bool ReleaseHandle()
    {
        AmeNative.ame_canvas_free(handle);
        return true;
    }
}

public sealed class Runtime : IDisposable
{
    private delegate int NativeErrorCall(IntPtr handle, ref IntPtr error);

    private readonly SafeRuntimeHandle _handle;
    private bool _disposed;

    public Runtime(string source, uint? edition = null)
    {
        if (source == null) throw new ArgumentNullException(nameof(source));
        RejectEmbeddedNul(source, nameof(source));
        AmeNative.EnsureAbiCompatible();

        IntPtr error = IntPtr.Zero;
        IntPtr raw = edition.HasValue
            ? AmeNative.ame_runtime_new_with_edition(source, edition.Value, ref error)
            : AmeNative.ame_runtime_new(source, ref error);
        string? message = AmeNative.TakeOwnedString(error);
        if (raw == IntPtr.Zero)
        {
            if (message != null) throw new InvalidOperationException(message);
            throw new InvalidOperationException("failed to compile Ame source");
        }
        if (message != null)
        {
            AmeNative.ame_runtime_free(raw);
            throw new InvalidOperationException(message);
        }

        _handle = new SafeRuntimeHandle(raw);
    }

    private static string RequireString(string? value, string name)
    {
        if (value == null) throw new ArgumentNullException(name);
        RejectEmbeddedNul(value, name);
        return value;
    }

    private static void RejectEmbeddedNul(string value, string name)
    {
        if (value.IndexOf('\0') >= 0)
        {
            throw new ArgumentException("value must not contain a NUL character", name);
        }
    }

    private void ThrowIfDisposed()
    {
        if (_disposed || _handle.IsClosed || _handle.IsInvalid)
        {
            throw new ObjectDisposedException(nameof(Runtime));
        }
    }

    private T WithHandle<T>(Func<IntPtr, T> call)
    {
        ThrowIfDisposed();
        bool added = false;
        try
        {
            _handle.DangerousAddRef(ref added);
            return call(_handle.DangerousGetHandle());
        }
        finally
        {
            if (added) _handle.DangerousRelease();
        }
    }

    private void CallChecked(NativeErrorCall call, string fallback)
    {
        ThrowIfDisposed();
        bool added = false;
        try
        {
            _handle.DangerousAddRef(ref added);
            IntPtr error = IntPtr.Zero;
            int ok = call(_handle.DangerousGetHandle(), ref error);
            string? message = AmeNative.TakeOwnedString(error);
            if (ok != 1) throw new InvalidOperationException(message ?? fallback);
        }
        finally
        {
            if (added) _handle.DangerousRelease();
        }
    }

    public void Dispose()
    {
        if (_disposed) return;
        _disposed = true;
        _handle.Dispose();
        GC.SuppressFinalize(this);
    }

    public string? AppName() =>
        WithHandle(h => AmeNative.TakeOwnedString(AmeNative.ame_runtime_app_name(h)));

    public int Theme() => WithHandle(h => AmeNative.ame_runtime_theme(h));

    public void SetTheme(int theme) =>
        CallChecked((IntPtr h, ref IntPtr error) => AmeNative.ame_runtime_set_theme(h, theme, ref error), "set_theme failed");

    public void Invoke(string action)
    {
        action = RequireString(action, nameof(action));
        CallChecked((IntPtr h, ref IntPtr error) => AmeNative.ame_runtime_invoke(h, action, ref error), $"invoke({action}) failed");
    }

    public void EmitTextChange(string action, string value)
    {
        action = RequireString(action, nameof(action));
        value = RequireString(value, nameof(value));
        CallChecked((IntPtr h, ref IntPtr error) => AmeNative.ame_runtime_emit_text_change(h, action, value, ref error), $"emit_text_change({action}) failed");
    }

    public void EmitStringAction(string action, string value)
    {
        action = RequireString(action, nameof(action));
        value = RequireString(value, nameof(value));
        CallChecked((IntPtr h, ref IntPtr error) => AmeNative.ame_runtime_emit_string_action(h, action, value, ref error), $"emit_string_action({action}) failed");
    }

    public void EmitCheckboxChange(string action, bool checkedValue)
    {
        action = RequireString(action, nameof(action));
        CallChecked((IntPtr h, ref IntPtr error) => AmeNative.ame_runtime_emit_checkbox_change(h, action, checkedValue ? 1 : 0, ref error), $"emit_checkbox_change({action}) failed");
    }

    public void EmitNumberChange(string action, double value) =>
        CallChecked((IntPtr h, ref IntPtr error) => AmeNative.ame_runtime_emit_number_change(h, RequireString(action, nameof(action)), value, ref error), $"emit_number_change({action}) failed");

    public string? NextAction() =>
        WithHandle(h => AmeNative.TakeOwnedString(AmeNative.ame_runtime_next_action(h)));

    public string? NextEventJson() =>
        WithHandle(h => AmeNative.TakeOwnedString(AmeNative.ame_runtime_next_event_json(h)));

    public string? ViewJson() =>
        WithHandle(h => AmeNative.TakeOwnedString(AmeNative.ame_runtime_view_json(h)));

    public string? WindowJson() =>
        WithHandle(h => AmeNative.TakeOwnedString(AmeNative.ame_runtime_window_json(h)));

    public long? GetInt(string name)
    {
        name = RequireString(name, nameof(name));
        return WithHandle(h =>
        {
            long output = 0;
            return AmeNative.ame_runtime_get_int(h, name, out output) == 1 ? output : (long?)null;
        });
    }

    public double? GetFloat(string name)
    {
        name = RequireString(name, nameof(name));
        return WithHandle(h =>
        {
            double output = 0;
            return AmeNative.ame_runtime_get_float(h, name, out output) == 1 ? output : (double?)null;
        });
    }

    public bool? GetBool(string name)
    {
        name = RequireString(name, nameof(name));
        return WithHandle(h =>
        {
            int output = 0;
            return AmeNative.ame_runtime_get_bool(h, name, out output) == 1 ? output != 0 : (bool?)null;
        });
    }

    public string? GetString(string name)
    {
        name = RequireString(name, nameof(name));
        return WithHandle(h => AmeNative.TakeOwnedString(AmeNative.ame_runtime_get_string(h, name)));
    }

    public void SetInt(string name, long value)
    {
        name = RequireString(name, nameof(name));
        CallChecked((IntPtr h, ref IntPtr error) => AmeNative.ame_runtime_set_int(h, name, value, ref error), $"set_int({name}) failed");
    }

    public void SetFloat(string name, double value)
    {
        name = RequireString(name, nameof(name));
        CallChecked((IntPtr h, ref IntPtr error) => AmeNative.ame_runtime_set_float(h, name, value, ref error), $"set_float({name}) failed");
    }

    public void SetBool(string name, bool value)
    {
        name = RequireString(name, nameof(name));
        CallChecked((IntPtr h, ref IntPtr error) => AmeNative.ame_runtime_set_bool(h, name, value ? 1 : 0, ref error), $"set_bool({name}) failed");
    }

    public void SetString(string name, string value)
    {
        name = RequireString(name, nameof(name));
        value = RequireString(value, nameof(value));
        CallChecked((IntPtr h, ref IntPtr error) => AmeNative.ame_runtime_set_string(h, name, value, ref error), $"set_string({name}) failed");
    }

    public void SetBindingJson(string name, string json)
    {
        name = RequireString(name, nameof(name));
        json = RequireString(json, nameof(json));
        CallChecked((IntPtr h, ref IntPtr error) => AmeNative.ame_runtime_set_binding_json(h, name, json, ref error), $"set_binding({name}) failed");
    }
}

public sealed class Canvas : IDisposable
{
    public const ulong MaxCanvasBytes = 256UL * 1024UL * 1024UL;

    private readonly SafeCanvasHandle _handle;
    private bool _disposed;

    public uint Width { get; private set; }
    public uint Height { get; private set; }

    public Canvas(uint width, uint height)
    {
        AmeNative.EnsureAbiCompatible();
        CheckedRgbaByteLength(width, height);
        IntPtr raw = AmeNative.ame_canvas_new(width, height);
        if (raw == IntPtr.Zero)
        {
            throw new InvalidOperationException($"invalid canvas dimensions {width}x{height}");
        }
        _handle = new SafeCanvasHandle(raw);
        Width = width;
        Height = height;
    }

    public static nuint CheckedRgbaByteLength(uint width, uint height)
    {
        if (width == 0) throw new ArgumentOutOfRangeException(nameof(width), "width must be positive");
        if (height == 0) throw new ArgumentOutOfRangeException(nameof(height), "height must be positive");
        ulong pixels = (ulong)width * (ulong)height;
        if (pixels > MaxCanvasBytes / 4)
        {
            throw new ArgumentOutOfRangeException(nameof(width), "canvas pixel buffer is too large");
        }
        ulong bytes = pixels * 4UL;
        if (bytes > (ulong)nuint.MaxValue || bytes > MaxCanvasBytes)
        {
            throw new ArgumentOutOfRangeException(nameof(width), "canvas pixel buffer is too large");
        }
        return (nuint)bytes;
    }

    private void ThrowIfDisposed()
    {
        if (_disposed || _handle.IsClosed || _handle.IsInvalid)
        {
            throw new ObjectDisposedException(nameof(Canvas));
        }
    }

    private T WithHandle<T>(Func<IntPtr, T> call)
    {
        ThrowIfDisposed();
        bool added = false;
        try
        {
            _handle.DangerousAddRef(ref added);
            return call(_handle.DangerousGetHandle());
        }
        finally
        {
            if (added) _handle.DangerousRelease();
        }
    }

    private void CallCanvas(Func<IntPtr, int> call, string fallback)
    {
        int ok = WithHandle(call);
        if (ok != 1) throw new InvalidOperationException(fallback);
    }

    public void Dispose()
    {
        if (_disposed) return;
        _disposed = true;
        _handle.Dispose();
        GC.SuppressFinalize(this);
    }

    public void Resize(uint width, uint height)
    {
        CheckedRgbaByteLength(width, height);
        CallCanvas(h => AmeNative.ame_canvas_resize(h, width, height), "canvas resize failed");
        Width = width;
        Height = height;
    }

    public void Clear(uint colorRgba) =>
        CallCanvas(h => AmeNative.ame_canvas_clear(h, colorRgba), "canvas clear failed");

    public void SetRgba(uint width, uint height, byte[] pixels)
    {
        if (pixels == null) throw new ArgumentNullException(nameof(pixels));
        nuint expected = CheckedRgbaByteLength(width, height);
        if ((nuint)pixels.Length != expected)
        {
            throw new ArgumentException($"rgba pixels must be exactly {expected} bytes (got {pixels.Length})", nameof(pixels));
        }
        CallCanvas(h => AmeNative.ame_canvas_set_rgba(h, width, height, pixels, (nuint)pixels.Length), "canvas set_rgba failed");
        Width = width;
        Height = height;
    }

    public void BlitRgba(int dstX, int dstY, uint srcW, uint srcH, byte[] srcPixels)
    {
        if (srcPixels == null) throw new ArgumentNullException(nameof(srcPixels));
        nuint expected = CheckedRgbaByteLength(srcW, srcH);
        if ((nuint)srcPixels.Length != expected)
        {
            throw new ArgumentException($"rgba pixels must be exactly {expected} bytes (got {srcPixels.Length})", nameof(srcPixels));
        }
        CallCanvas(h => AmeNative.ame_canvas_blit_rgba(h, dstX, dstY, srcW, srcH, srcPixels, (nuint)srcPixels.Length), "canvas blit_rgba failed");
    }

    public void BlitRgbaRegion(uint srcW, uint srcH, byte[] srcPixels, uint srcX, uint srcY, uint regionW, uint regionH, int dstX, int dstY, uint dstW, uint dstH)
    {
        if (srcPixels == null) throw new ArgumentNullException(nameof(srcPixels));
        nuint expected = CheckedRgbaByteLength(srcW, srcH);
        if ((nuint)srcPixels.Length != expected)
        {
            throw new ArgumentException($"rgba pixels must be exactly {expected} bytes (got {srcPixels.Length})", nameof(srcPixels));
        }
        if (regionW == 0 || regionH == 0) throw new ArgumentOutOfRangeException(nameof(regionW), "source region must be non-empty");
        if (dstW == 0 || dstH == 0) throw new ArgumentOutOfRangeException(nameof(dstW), "destination size must be non-empty");
        if ((ulong)srcX + regionW > srcW || (ulong)srcY + regionH > srcH)
        {
            throw new ArgumentOutOfRangeException(nameof(regionW), "source region is outside the source image");
        }
        CallCanvas(h => AmeNative.ame_canvas_blit_rgba_region(h, srcW, srcH, srcPixels, (nuint)srcPixels.Length, srcX, srcY, regionW, regionH, dstX, dstY, dstW, dstH), "canvas blit_rgba_region failed");
    }

    public byte[] CopyRgba()
    {
        nuint expected = CheckedRgbaByteLength(Width, Height);
        if (expected > (nuint)int.MaxValue) throw new InvalidOperationException("canvas pixel buffer is too large");
        byte[] buffer = new byte[(int)expected];
        CallCanvas(h => AmeNative.ame_canvas_copy_rgba(h, buffer, (nuint)buffer.Length), "canvas copy_rgba failed");
        return buffer;
    }

    public void SubmitCommands(AmeDrawCmd[] commands)
    {
        if (commands == null) throw new ArgumentNullException(nameof(commands));
        ulong count = (ulong)commands.Length;
        if (count > (ulong)nuint.MaxValue / 32UL)
        {
            throw new ArgumentOutOfRangeException(nameof(commands), "too many draw commands");
        }
        CallCanvas(h => AmeNative.ame_canvas_submit_commands(h, commands, (nuint)commands.Length), "canvas submit_commands failed");
    }

    public nuint CommandCount() =>
        WithHandle(h => AmeNative.ame_canvas_command_count(h));

    public IntPtr RgbaPointer(out uint width, out uint height, out nuint byteLength)
    {
        uint localWidth = 0;
        uint localHeight = 0;
        nuint localLength = 0;
        IntPtr ptr = WithHandle(h => AmeNative.ame_canvas_rgba_ptr(h, out localWidth, out localHeight, out localLength));
        if (ptr == IntPtr.Zero) throw new InvalidOperationException("canvas rgba pointer is null");
        width = localWidth;
        height = localHeight;
        byteLength = localLength;
        return ptr;
    }
}
