// Minimal dependency-free C# P/Invoke binding for the AmeUI C ABI v2 (include/ame_ui.h).
using System;

namespace AmeUI;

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
