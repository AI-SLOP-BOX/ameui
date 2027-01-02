// Minimal dependency-free C# P/Invoke binding for the AmeUI C ABI v2 (include/ame_ui.h).
using System;

namespace AmeUI;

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
