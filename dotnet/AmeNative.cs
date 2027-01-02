// Minimal dependency-free C# P/Invoke binding for the AmeUI C ABI v2 (include/ame_ui.h).
using System;
using System.Runtime.InteropServices;

namespace AmeUI;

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
