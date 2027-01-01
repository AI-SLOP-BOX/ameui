import ctypes
import os
import unittest
from unittest import mock

from ame_ui import native as native_module
from ame_ui.native import (
    AME_DRAW_CIRCLE_OUTLINE,
    AME_DRAW_CLIP_POP,
    AME_DRAW_CLIP_PUSH,
    AME_DRAW_RECT,
    AME_DRAW_RECT_OUTLINE,
    AME_DRAW_ROUNDED_RECT_OUTLINE,
    AME_UI_ABI_VERSION,
    AmeDrawCmd,
    NativeCanvas,
    NativeRuntime,
    load_library,
)


class _FakeFunction:
    def __init__(self, impl=None):
        self.argtypes = None
        self.restype = None
        self._impl = impl

    def __call__(self, *args):
        return self._impl(*args) if self._impl is not None else None


class _FakeLibrary:
    def __init__(self, abi: int = AME_UI_ABI_VERSION):
        self.abi = abi
        self.ame_ui_abi_version = _FakeFunction(lambda: self.abi)

    def __getattr__(self, name):
        function = _FakeFunction()
        setattr(self, name, function)
        return function


class NativeAbiLayoutTests(unittest.TestCase):
    def test_draw_cmd_is_32_bytes_with_expected_offsets(self) -> None:
        self.assertEqual(ctypes.sizeof(AmeDrawCmd), 32)
        self.assertEqual(AmeDrawCmd.kind.offset, 0)
        self.assertEqual(AmeDrawCmd.color_rgba.offset, 4)
        self.assertEqual(AmeDrawCmd.p.offset, 8)

    def test_draw_cmd_builders_populate_expected_fields(self) -> None:
        rect = AmeDrawCmd.rect(1.0, 2.0, 3.0, 4.0, 0xFF00_00FF)
        self.assertEqual(rect.kind, AME_DRAW_RECT)
        self.assertEqual(rect.color_rgba, 0xFF00_00FF)
        self.assertEqual(list(rect.p)[:4], [1.0, 2.0, 3.0, 4.0])

        outline = AmeDrawCmd.rect_outline(5.0, 6.0, 7.0, 8.0, 2.0, 0x00FF_00FF)
        self.assertEqual(outline.kind, AME_DRAW_RECT_OUTLINE)
        self.assertEqual(list(outline.p)[:5], [5.0, 6.0, 7.0, 8.0, 2.0])

        ring = AmeDrawCmd.circle_outline(10.5, 11.5, 4.0, 1.5, 0x0000_FFFF)
        self.assertEqual(ring.kind, AME_DRAW_CIRCLE_OUTLINE)
        self.assertEqual(list(ring.p)[:4], [10.5, 11.5, 4.0, 1.5])

        rr = AmeDrawCmd.rounded_rect_outline(2.0, 2.0, 20.0, 20.0, 6.0, 2.0, 0xFF88_00FF)
        self.assertEqual(rr.kind, AME_DRAW_ROUNDED_RECT_OUTLINE)
        self.assertEqual(list(rr.p), [2.0, 2.0, 20.0, 20.0, 6.0, 2.0])

        clip_in = AmeDrawCmd.clip_push(1.0, 2.0, 10.0, 12.0)
        self.assertEqual(clip_in.kind, AME_DRAW_CLIP_PUSH)
        self.assertEqual(list(clip_in.p)[:4], [1.0, 2.0, 10.0, 12.0])

        clip_out = AmeDrawCmd.clip_pop()
        self.assertEqual(clip_out.kind, AME_DRAW_CLIP_POP)


class NativeSafetyTests(unittest.TestCase):
    def test_load_library_checks_abi_version(self):
        with mock.patch.object(
            native_module.ctypes, "CDLL", return_value=_FakeLibrary(AME_UI_ABI_VERSION)
        ):
            lib = load_library("libame_ui.so")
            self.assertEqual(lib.ame_ui_abi_version(), AME_UI_ABI_VERSION)
        with mock.patch.object(
            native_module.ctypes, "CDLL", return_value=_FakeLibrary(AME_UI_ABI_VERSION + 1)
        ):
            with self.assertRaisesRegex(RuntimeError, "ABI version"):
                load_library("libame_ui.so")

    def test_closed_handles_are_guarded(self):
        runtime = NativeRuntime.__new__(NativeRuntime)
        runtime._lib = _FakeLibrary()
        runtime._handle = None
        with self.assertRaisesRegex(RuntimeError, "runtime is closed"):
            runtime.theme()
        with self.assertRaisesRegex(RuntimeError, "runtime is closed"):
            runtime.set_binding("name", 1)

        canvas = NativeCanvas.__new__(NativeCanvas)
        canvas._lib = _FakeLibrary()
        canvas._handle = None
        canvas.width = 1
        canvas.height = 1
        with self.assertRaisesRegex(RuntimeError, "canvas is closed"):
            canvas.clear(0)
        with self.assertRaisesRegex(RuntimeError, "canvas is closed"):
            canvas.copy_rgba()

    def test_set_binding_rejects_non_finite_values(self):
        runtime = NativeRuntime.__new__(NativeRuntime)
        runtime._lib = _FakeLibrary()
        runtime._handle = 1
        for value in (float("nan"), float("inf"), {"nested": float("-inf")}):
            with self.subTest(value=value):
                with self.assertRaises(ValueError):
                    runtime.set_binding("name", value)

    def test_runtime_init_reports_error_out_with_non_null_handle(self):
        lib = _FakeLibrary()
        message = ctypes.create_string_buffer(b"runtime error")
        freed = []
        lib.ame_runtime_free = _FakeFunction(freed.append)
        lib.ame_string_free = _FakeFunction(lambda _ptr: None)

        def new_runtime(_source, err_out):
            err_out._obj.value = ctypes.addressof(message)
            return 0x1234

        lib.ame_runtime_new = _FakeFunction(new_runtime)
        with self.assertRaisesRegex(RuntimeError, "runtime error"):
            NativeRuntime("bad", lib=lib)
        self.assertEqual(freed, [0x1234])

    def test_copy_rgba_rejects_oversized_buffer(self):
        canvas = NativeCanvas.__new__(NativeCanvas)
        canvas._lib = _FakeLibrary()
        canvas._handle = 1
        canvas.width = 65536
        canvas.height = 1025
        with self.assertRaisesRegex(ValueError, "exceeds"):
            canvas.copy_rgba()


class NativeRuntimeIntegrationTests(unittest.TestCase):
    @unittest.skipUnless(
        os.environ.get("AME_UI_LIB") and os.path.exists(os.environ["AME_UI_LIB"]),
        "set AME_UI_LIB to a built libame_ui shared library to run integration tests",
    )
    def test_runtime_and_canvas_end_to_end(self) -> None:
        source = """app PyInt {
          theme light;
          window { title: "PyTest" size: 320, 240 min_size: 200, 150 }
          bind count: Int = 1;
          bind label: String = "init";
          action ping;
          action query_changed;
          view { Text("{label}") }
        }"""
        with NativeRuntime(source) as rt:
            self.assertEqual(rt.app_name(), "PyInt")
            self.assertEqual(rt.window()["title"], "PyTest")
            self.assertEqual(rt.theme(), 0)
            rt.set_theme(1)
            self.assertEqual(rt.theme(), 1)
            rt.set_int("count", 9)
            self.assertEqual(rt.get_int("count"), 9)
            rt.invoke("ping")
            self.assertEqual(rt.next_action(), "ping")
            rt.emit_text_change("query_changed", "東京")
            ev = rt.next_event()
            self.assertEqual(ev["name"], "query_changed")
            self.assertEqual(ev["value"], "東京")

        with NativeCanvas(8, 8) as cv:
            cv.clear(0x0000_00FF)
            sprite = bytes([255, 0, 0, 255, 0, 255, 0, 255])
            cv.blit_rgba(-1, 2, 2, 1, sprite)
            buf = cv.copy_rgba()
            g_idx = (2 * 8) * 4
            self.assertEqual(list(buf[g_idx : g_idx + 4]), [0, 255, 0, 255])

            atlas = bytes([255, 0, 0, 255, 0, 255, 0, 255, 0, 0, 255, 255, 255, 255, 255, 0])
            cv.blit_rgba_region(2, 2, atlas, 0, 1, 1, 1, 4, 4, 2, 2)
            buf2 = cv.copy_rgba()
            b_idx = (5 * 8 + 5) * 4
            self.assertEqual(list(buf2[b_idx : b_idx + 4]), [0, 0, 255, 255])

            cv.clear(0x0000_00FF)
            cv.submit_commands([
                AmeDrawCmd.ellipse(4.0, 4.0, 3.0, 2.0, 0xFF00_00FF),
                AmeDrawCmd.ellipse_outline(4.0, 4.0, 3.0, 3.0, 1.0, 0x00FF_00FF),
                AmeDrawCmd.triangle(0.0, 0.0, 4.0, 0.0, 2.0, 4.0, 0x0000_FFFF),
            ])
            buf3 = cv.copy_rgba()
            e_idx = (4 * 8 + 4) * 4
            self.assertEqual(list(buf3[e_idx : e_idx + 4]), [255, 0, 0, 255])
            t_idx = (1 * 8 + 2) * 4
            self.assertEqual(list(buf3[t_idx : t_idx + 4]), [0, 0, 255, 255])

            cv.clear(0x0000_00FF)
            cv.submit_commands([
                AmeDrawCmd.triangle_outline(0.0, 0.0, 6.0, 0.0, 3.0, 6.0, 0xFF00_00FF),
                AmeDrawCmd.arc(4.0, 4.0, 3.0, 0.0, 1.5707964, 1.5, 0x00FF_00FF),
            ])
            buf4 = cv.copy_rgba()
            self.assertEqual(list(buf4[(0 * 8 + 3) * 4 : (0 * 8 + 3) * 4 + 4]), [255, 0, 0, 255])
            self.assertEqual(list(buf4[(4 * 8 + 7) * 4 : (4 * 8 + 7) * 4 + 4]), [0, 255, 0, 255])

            cv.clear(0x0000_00FF)
            cv.submit_commands([
                AmeDrawCmd.pie(2.0, 2.0, 5.0, 0.0, 1.5707964, 0xFF00_00FF),
                AmeDrawCmd.quad_bezier(0.5, 7.5, 4.5, 0.5, 7.5, 7.5, 0x0000_FFFF),
            ])
            buf5 = cv.copy_rgba()
            self.assertEqual(list(buf5[(3 * 8 + 3) * 4 : (3 * 8 + 3) * 4 + 4]), [255, 0, 0, 255])
            self.assertEqual(list(buf5[(7 * 8 + 0) * 4 : (7 * 8 + 0) * 4 + 4]), [0, 0, 255, 255])

            cv.clear(0x0000_00FF)
            cv.submit_commands([
                AmeDrawCmd.pie_outline(0.5, 0.5, 3.0, 0.0, 1.5707964, 1.5, 0xFF00_00FF),
                AmeDrawCmd.ring(4.5, 4.5, 1.5, 3.5, 3.1415927, 6.2831855, 0x00FF_00FF),
            ])
            buf6 = cv.copy_rgba()
            self.assertEqual(list(buf6[(0 * 8 + 3) * 4 : (0 * 8 + 3) * 4 + 4]), [255, 0, 0, 255])
            self.assertEqual(list(buf6[(2 * 8 + 4) * 4 : (2 * 8 + 4) * 4 + 4]), [0, 255, 0, 255])
            self.assertEqual(list(buf6[(4 * 8 + 4) * 4 : (4 * 8 + 4) * 4 + 4]), [0, 0, 0, 255])

        with NativeCanvas(32, 32) as cv2:
            cv2.clear(0x0000_00FF)
            cv2.submit_commands([
                AmeDrawCmd.ring_outline(8.5, 8.5, 3.0, 6.0, 1.5, 0xFF00_00FF),
                AmeDrawCmd.capsule(18.5, 5.5, 26.5, 5.5, 2.5, 0x00FF_00FF),
                AmeDrawCmd.capsule_outline(18.5, 13.5, 26.5, 13.5, 3.0, 1.2, 0x0000_FFFF),
                AmeDrawCmd.cross(8.5, 23.5, 4.0, 1.0, 0xFFFF_00FF),
                AmeDrawCmd.diamond(20.5, 24.5, 4.0, 4.0, 0x00FF_FFFF),
                AmeDrawCmd.diamond_outline(28.5, 24.5, 3.0, 4.0, 1.0, 0xFF00_FFFF),
            ])
            b = cv2.copy_rgba()
            px = lambda x, y: list(b[(y * 32 + x) * 4 : (y * 32 + x) * 4 + 4])
            self.assertEqual(px(14, 8), [255, 0, 0, 255])
            self.assertEqual(px(8, 8), [0, 0, 0, 255])
            self.assertEqual(px(22, 5), [0, 255, 0, 255])
            self.assertEqual(px(22, 10), [0, 0, 255, 255])
            self.assertEqual(px(22, 13), [0, 0, 0, 255])
            self.assertEqual(px(8, 23), [255, 255, 0, 255])
            self.assertEqual(px(20, 24), [0, 255, 255, 255])
            self.assertEqual(px(28, 20), [255, 0, 255, 255])

        with NativeCanvas(48, 48) as cv3:
            cv3.clear(0x0000_00FF)
            cv3.submit_commands([
                AmeDrawCmd.x_cross(8.5, 8.5, 4.0, 1.5, 0xFF00_00FF),
                AmeDrawCmd.checkmark(24.5, 8.5, 10.0, 1.5, 0x00FF_00FF),
                AmeDrawCmd.hexagon(10.5, 24.5, 6.0, 0.0, 0x0000_FFFF),
                AmeDrawCmd.hexagon_outline(26.5, 24.5, 6.0, 0.0, 1.5, 0xFFFF_00FF),
                AmeDrawCmd.star(12.5, 39.5, 6.0, 2.5, -1.5707964, 0x00FF_FFFF),
                AmeDrawCmd.star_outline(32.5, 39.5, 6.0, 2.5, -1.5707964, 1.5, 0xFF00_FFFF),
            ])
            b3 = cv3.copy_rgba()
            px3 = lambda x, y: list(b3[(y * 48 + x) * 4 : (y * 48 + x) * 4 + 4])
            self.assertEqual(px3(8, 8), [255, 0, 0, 255])
            self.assertEqual(px3(5, 8), [0, 0, 0, 255])
            self.assertEqual(px3(23, 12), [0, 255, 0, 255])
            self.assertEqual(px3(10, 24), [0, 0, 255, 255])
            self.assertEqual(px3(32, 24), [255, 255, 0, 255])
            self.assertEqual(px3(26, 24), [0, 0, 0, 255])
            self.assertEqual(px3(12, 39), [0, 255, 255, 255])
            self.assertEqual(px3(32, 34), [255, 0, 255, 255])
            self.assertEqual(px3(32, 39), [0, 0, 0, 255])

        with NativeCanvas(64, 48) as cv4:
            cv4.clear(0x0000_00FF)
            cv4.submit_commands([
                AmeDrawCmd.pentagon(10.5, 10.5, 6.0, -1.5707964, 0xFF00_00FF),
                AmeDrawCmd.pentagon_outline(28.5, 10.5, 6.0, -1.5707964, 1.5, 0x00FF_00FF),
                AmeDrawCmd.octagon(10.5, 28.5, 6.0, 0.0, 0x0000_FFFF),
                AmeDrawCmd.octagon_outline(28.5, 28.5, 6.0, 0.0, 1.5, 0xFFFF_00FF),
                AmeDrawCmd.arrow(40.5, 12.5, 58.5, 12.5, 6.0, 2.0, 0x00FF_FFFF),
                AmeDrawCmd.dashed_line(40.5, 30.5, 60.5, 30.5, 1.5, 4.0, 0xFF00_FFFF),
            ])
            b4 = cv4.copy_rgba()
            px4 = lambda x, y: list(b4[(y * 64 + x) * 4 : (y * 64 + x) * 4 + 4])
            self.assertEqual(px4(10, 10), [255, 0, 0, 255])
            self.assertEqual(px4(28, 4), [0, 255, 0, 255])
            self.assertEqual(px4(28, 10), [0, 0, 0, 255])
            self.assertEqual(px4(10, 28), [0, 0, 255, 255])
            self.assertEqual(px4(34, 28), [255, 255, 0, 255])
            self.assertEqual(px4(28, 28), [0, 0, 0, 255])
            self.assertEqual(px4(45, 12), [0, 255, 255, 255])
            self.assertEqual(px4(55, 12), [0, 255, 255, 255])
            self.assertEqual(px4(42, 30), [255, 0, 255, 255])
            self.assertEqual(px4(46, 30), [0, 0, 0, 255])
            self.assertEqual(px4(50, 30), [255, 0, 255, 255])

        with NativeCanvas(64, 48) as cv5:
            cv5.clear(0x0000_00FF)
            cv5.submit_commands([
                AmeDrawCmd.parallelogram(4.0, 4.0, 12.0, 10.0, 4.0, 0xFF00_00FF),
                AmeDrawCmd.parallelogram_outline(24.0, 4.0, 12.0, 10.0, 4.0, 1.5, 0x00FF_00FF),
                AmeDrawCmd.trapezoid(12.0, 22.0, 8.0, 34.0, 16.0, 0x0000_FFFF),
                AmeDrawCmd.trapezoid_outline(32.0, 22.0, 8.0, 34.0, 16.0, 1.5, 0xFFFF_00FF),
                AmeDrawCmd.double_arrow(42.5, 12.5, 60.5, 12.5, 5.0, 2.0, 0x00FF_FFFF),
                AmeDrawCmd.dotted_line(44.5, 30.5, 60.5, 30.5, 1.5, 6.0, 0xFF00_FFFF),
            ])
            b5 = cv5.copy_rgba()
            px5 = lambda x, y: list(b5[(y * 64 + x) * 4 : (y * 64 + x) * 4 + 4])
            self.assertEqual(px5(12, 9), [255, 0, 0, 255])
            self.assertEqual(px5(32, 4), [0, 255, 0, 255])
            self.assertEqual(px5(32, 9), [0, 0, 0, 255])
            self.assertEqual(px5(12, 28), [0, 0, 255, 255])
            self.assertEqual(px5(32, 22), [255, 255, 0, 255])
            self.assertEqual(px5(32, 28), [0, 0, 0, 255])
            self.assertEqual(px5(45, 12), [0, 255, 255, 255])
            self.assertEqual(px5(51, 12), [0, 255, 255, 255])
            self.assertEqual(px5(57, 12), [0, 255, 255, 255])
            self.assertEqual(px5(44, 30), [255, 0, 255, 255])
            self.assertEqual(px5(47, 30), [0, 0, 0, 255])
            self.assertEqual(px5(50, 30), [255, 0, 255, 255])

        with NativeCanvas(64, 48) as cv6:
            cv6.clear(0x0000_00FF)
            cv6.submit_commands([
                AmeDrawCmd.chevron(10.5, 10.5, 8.0, 0.0, 2.0, 0xFF00_00FF),
                AmeDrawCmd.right_triangle(22.0, 4.0, 12.0, 12.0, 0x00FF_00FF),
                AmeDrawCmd.right_triangle_outline(40.0, 4.0, 12.0, 12.0, 1.5, 0x0000_FFFF),
                AmeDrawCmd.circle_segment(12.0, 32.0, 8.0, 0.0, 3.14159265, 0xFFFF_00FF),
                AmeDrawCmd.regular_polygon(32.0, 32.0, 7.0, 7.0, -1.57079633, 0x00FF_FFFF),
                AmeDrawCmd.regular_polygon_outline(52.0, 32.0, 7.0, 7.0, -1.57079633, 1.5, 0xFF00_FFFF),
            ])
            b6 = cv6.copy_rgba()
            px6 = lambda x, y: list(b6[(y * 64 + x) * 4 : (y * 64 + x) * 4 + 4])
            self.assertEqual(px6(14, 10), [255, 0, 0, 255])
            self.assertEqual(px6(25, 13), [0, 255, 0, 255])
            self.assertEqual(px6(32, 5), [0, 0, 0, 255])
            self.assertEqual(px6(40, 10), [0, 0, 255, 255])
            self.assertEqual(px6(43, 13), [0, 0, 0, 255])
            self.assertEqual(px6(12, 36), [255, 255, 0, 255])
            self.assertEqual(px6(12, 28), [0, 0, 0, 255])
            self.assertEqual(px6(32, 32), [0, 255, 255, 255])
            self.assertEqual(px6(52, 25), [255, 0, 255, 255])
            self.assertEqual(px6(52, 32), [0, 0, 0, 255])


if __name__ == "__main__":
    unittest.main()
