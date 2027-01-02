// Minimal dependency-free C# P/Invoke binding for the AmeUI C ABI v2 (include/ame_ui.h).
using System;
using Microsoft.Win32.SafeHandles;

namespace AmeUI;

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
