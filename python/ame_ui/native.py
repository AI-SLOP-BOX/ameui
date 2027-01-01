"""Dependency-free ctypes binding for the AmeUI C ABI v2 (``include/ame_ui.h``).

Provides direct access to ``AmeRuntime`` and the zero-JSON binary
``AmeCanvas`` / 32-byte ``AmeDrawCmd`` API without third-party packages.
"""

from __future__ import annotations

import ctypes
import json
import os
import sys
from typing import Any, Sequence


AME_UI_ABI_VERSION = 2
MAX_CANVAS_BYTES = 256 * 1024 * 1024

AME_DRAW_RECT = 1
AME_DRAW_ROUNDED_RECT = 2
AME_DRAW_LINE = 3
AME_DRAW_CIRCLE = 4
AME_DRAW_CLIP_PUSH = 5
AME_DRAW_CLIP_POP = 6
AME_DRAW_RECT_OUTLINE = 7
AME_DRAW_CIRCLE_OUTLINE = 8
AME_DRAW_ROUNDED_RECT_OUTLINE = 9
AME_DRAW_ELLIPSE = 10
AME_DRAW_ELLIPSE_OUTLINE = 11
AME_DRAW_TRIANGLE = 12
AME_DRAW_TRIANGLE_OUTLINE = 13
AME_DRAW_ARC = 14
AME_DRAW_PIE = 15
AME_DRAW_QUAD_BEZIER = 16
AME_DRAW_PIE_OUTLINE = 17
AME_DRAW_RING = 18
AME_DRAW_RING_OUTLINE = 19
AME_DRAW_CAPSULE = 20
AME_DRAW_CAPSULE_OUTLINE = 21
AME_DRAW_CROSS = 22
AME_DRAW_DIAMOND = 23
AME_DRAW_DIAMOND_OUTLINE = 24
AME_DRAW_X_CROSS = 25
AME_DRAW_CHECKMARK = 26
AME_DRAW_HEXAGON = 27
AME_DRAW_HEXAGON_OUTLINE = 28
AME_DRAW_STAR = 29
AME_DRAW_STAR_OUTLINE = 30
AME_DRAW_PENTAGON = 31
AME_DRAW_PENTAGON_OUTLINE = 32
AME_DRAW_OCTAGON = 33
AME_DRAW_OCTAGON_OUTLINE = 34
AME_DRAW_ARROW = 35
AME_DRAW_DASHED_LINE = 36
AME_DRAW_PARALLELOGRAM = 37
AME_DRAW_PARALLELOGRAM_OUTLINE = 38
AME_DRAW_TRAPEZOID = 39
AME_DRAW_TRAPEZOID_OUTLINE = 40
AME_DRAW_DOUBLE_ARROW = 41
AME_DRAW_DOTTED_LINE = 42
AME_DRAW_CHEVRON = 43
AME_DRAW_RIGHT_TRIANGLE = 44
AME_DRAW_RIGHT_TRIANGLE_OUTLINE = 45
AME_DRAW_CIRCLE_SEGMENT = 46
AME_DRAW_REGULAR_POLYGON = 47
AME_DRAW_REGULAR_POLYGON_OUTLINE = 48


class AmeDrawCmd(ctypes.Structure):
    """Fixed-size 32-byte POD draw command matching ``AmeDrawCmd`` in ``include/ame_ui.h``."""

    _fields_ = [
        ("kind", ctypes.c_uint32),
        ("color_rgba", ctypes.c_uint32),
        ("p", ctypes.c_float * 6),
    ]

    @classmethod
    def rect(cls, x: float, y: float, w: float, h: float, color_rgba: int) -> AmeDrawCmd:
        return cls(AME_DRAW_RECT, color_rgba, (ctypes.c_float * 6)(x, y, w, h, 0.0, 0.0))

    @classmethod
    def rounded_rect(
        cls, x: float, y: float, w: float, h: float, radius: float, color_rgba: int
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_ROUNDED_RECT, color_rgba, (ctypes.c_float * 6)(x, y, w, h, radius, 0.0)
        )

    @classmethod
    def line(
        cls, x0: float, y0: float, x1: float, y1: float, thickness: float, color_rgba: int
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_LINE, color_rgba, (ctypes.c_float * 6)(x0, y0, x1, y1, thickness, 0.0)
        )

    @classmethod
    def circle(cls, cx: float, cy: float, radius: float, color_rgba: int) -> AmeDrawCmd:
        return cls(AME_DRAW_CIRCLE, color_rgba, (ctypes.c_float * 6)(cx, cy, radius, 0.0, 0.0, 0.0))

    @classmethod
    def rect_outline(
        cls, x: float, y: float, w: float, h: float, thickness: float, color_rgba: int
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_RECT_OUTLINE, color_rgba, (ctypes.c_float * 6)(x, y, w, h, thickness, 0.0)
        )

    @classmethod
    def rounded_rect_outline(
        cls,
        x: float,
        y: float,
        w: float,
        h: float,
        radius: float,
        thickness: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_ROUNDED_RECT_OUTLINE,
            color_rgba,
            (ctypes.c_float * 6)(x, y, w, h, radius, thickness),
        )

    @classmethod
    def circle_outline(
        cls, cx: float, cy: float, radius: float, thickness: float, color_rgba: int
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_CIRCLE_OUTLINE,
            color_rgba,
            (ctypes.c_float * 6)(cx, cy, radius, thickness, 0.0, 0.0),
        )

    @classmethod
    def ellipse(cls, cx: float, cy: float, rx: float, ry: float, color_rgba: int) -> AmeDrawCmd:
        return cls(
            AME_DRAW_ELLIPSE,
            color_rgba,
            (ctypes.c_float * 6)(cx, cy, rx, ry, 0.0, 0.0),
        )

    @classmethod
    def ellipse_outline(
        cls, cx: float, cy: float, rx: float, ry: float, thickness: float, color_rgba: int
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_ELLIPSE_OUTLINE,
            color_rgba,
            (ctypes.c_float * 6)(cx, cy, rx, ry, thickness, 0.0),
        )

    @classmethod
    def triangle(
        cls, x0: float, y0: float, x1: float, y1: float, x2: float, y2: float, color_rgba: int
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_TRIANGLE,
            color_rgba,
            (ctypes.c_float * 6)(x0, y0, x1, y1, x2, y2),
        )

    @classmethod
    def triangle_outline(
        cls, x0: float, y0: float, x1: float, y1: float, x2: float, y2: float, color_rgba: int
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_TRIANGLE_OUTLINE,
            color_rgba,
            (ctypes.c_float * 6)(x0, y0, x1, y1, x2, y2),
        )

    @classmethod
    def arc(
        cls,
        cx: float,
        cy: float,
        radius: float,
        start_angle_rad: float,
        end_angle_rad: float,
        thickness: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_ARC,
            color_rgba,
            (ctypes.c_float * 6)(cx, cy, radius, start_angle_rad, end_angle_rad, thickness),
        )

    @classmethod
    def pie(
        cls,
        cx: float,
        cy: float,
        radius: float,
        start_angle_rad: float,
        end_angle_rad: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_PIE,
            color_rgba,
            (ctypes.c_float * 6)(cx, cy, radius, start_angle_rad, end_angle_rad, 0.0),
        )

    @classmethod
    def quad_bezier(
        cls,
        x0: float,
        y0: float,
        cx: float,
        cy: float,
        x1: float,
        y1: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_QUAD_BEZIER,
            color_rgba,
            (ctypes.c_float * 6)(x0, y0, cx, cy, x1, y1),
        )

    @classmethod
    def pie_outline(
        cls,
        cx: float,
        cy: float,
        radius: float,
        start_angle_rad: float,
        end_angle_rad: float,
        thickness: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_PIE_OUTLINE,
            color_rgba,
            (ctypes.c_float * 6)(cx, cy, radius, start_angle_rad, end_angle_rad, thickness),
        )

    @classmethod
    def ring(
        cls,
        cx: float,
        cy: float,
        inner_radius: float,
        outer_radius: float,
        start_angle_rad: float,
        end_angle_rad: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_RING,
            color_rgba,
            (ctypes.c_float * 6)(cx, cy, inner_radius, outer_radius, start_angle_rad, end_angle_rad),
        )

    @classmethod
    def ring_outline(
        cls,
        cx: float,
        cy: float,
        inner_radius: float,
        outer_radius: float,
        thickness: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_RING_OUTLINE,
            color_rgba,
            (ctypes.c_float * 6)(cx, cy, inner_radius, outer_radius, thickness, 0.0),
        )

    @classmethod
    def capsule(
        cls, x0: float, y0: float, x1: float, y1: float, radius: float, color_rgba: int
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_CAPSULE,
            color_rgba,
            (ctypes.c_float * 6)(x0, y0, x1, y1, radius, 0.0),
        )

    @classmethod
    def capsule_outline(
        cls,
        x0: float,
        y0: float,
        x1: float,
        y1: float,
        radius: float,
        thickness: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_CAPSULE_OUTLINE,
            color_rgba,
            (ctypes.c_float * 6)(x0, y0, x1, y1, radius, thickness),
        )

    @classmethod
    def cross(
        cls, cx: float, cy: float, half_size: float, thickness: float, color_rgba: int
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_CROSS,
            color_rgba,
            (ctypes.c_float * 6)(cx, cy, half_size, thickness, 0.0, 0.0),
        )

    @classmethod
    def diamond(
        cls, cx: float, cy: float, half_w: float, half_h: float, color_rgba: int
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_DIAMOND,
            color_rgba,
            (ctypes.c_float * 6)(cx, cy, half_w, half_h, 0.0, 0.0),
        )

    @classmethod
    def diamond_outline(
        cls, cx: float, cy: float, half_w: float, half_h: float, thickness: float, color_rgba: int
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_DIAMOND_OUTLINE,
            color_rgba,
            (ctypes.c_float * 6)(cx, cy, half_w, half_h, thickness, 0.0),
        )

    @classmethod
    def x_cross(
        cls, cx: float, cy: float, half_size: float, thickness: float, color_rgba: int
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_X_CROSS,
            color_rgba,
            (ctypes.c_float * 6)(cx, cy, half_size, thickness, 0.0, 0.0),
        )

    @classmethod
    def checkmark(
        cls, cx: float, cy: float, size: float, thickness: float, color_rgba: int
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_CHECKMARK,
            color_rgba,
            (ctypes.c_float * 6)(cx, cy, size, thickness, 0.0, 0.0),
        )

    @classmethod
    def hexagon(
        cls, cx: float, cy: float, radius: float, rotation_rad: float, color_rgba: int
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_HEXAGON,
            color_rgba,
            (ctypes.c_float * 6)(cx, cy, radius, rotation_rad, 0.0, 0.0),
        )

    @classmethod
    def hexagon_outline(
        cls,
        cx: float,
        cy: float,
        radius: float,
        rotation_rad: float,
        thickness: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_HEXAGON_OUTLINE,
            color_rgba,
            (ctypes.c_float * 6)(cx, cy, radius, rotation_rad, thickness, 0.0),
        )

    @classmethod
    def star(
        cls,
        cx: float,
        cy: float,
        outer_radius: float,
        inner_radius: float,
        rotation_rad: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_STAR,
            color_rgba,
            (ctypes.c_float * 6)(cx, cy, outer_radius, inner_radius, rotation_rad, 0.0),
        )

    @classmethod
    def star_outline(
        cls,
        cx: float,
        cy: float,
        outer_radius: float,
        inner_radius: float,
        rotation_rad: float,
        thickness: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_STAR_OUTLINE,
            color_rgba,
            (ctypes.c_float * 6)(cx, cy, outer_radius, inner_radius, rotation_rad, thickness),
        )

    @classmethod
    def pentagon(
        cls,
        cx: float,
        cy: float,
        radius: float,
        rotation_rad: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_PENTAGON,
            color_rgba,
            (ctypes.c_float * 6)(cx, cy, radius, rotation_rad, 0.0, 0.0),
        )

    @classmethod
    def pentagon_outline(
        cls,
        cx: float,
        cy: float,
        radius: float,
        rotation_rad: float,
        thickness: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_PENTAGON_OUTLINE,
            color_rgba,
            (ctypes.c_float * 6)(cx, cy, radius, rotation_rad, thickness, 0.0),
        )

    @classmethod
    def octagon(
        cls,
        cx: float,
        cy: float,
        radius: float,
        rotation_rad: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_OCTAGON,
            color_rgba,
            (ctypes.c_float * 6)(cx, cy, radius, rotation_rad, 0.0, 0.0),
        )

    @classmethod
    def octagon_outline(
        cls,
        cx: float,
        cy: float,
        radius: float,
        rotation_rad: float,
        thickness: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_OCTAGON_OUTLINE,
            color_rgba,
            (ctypes.c_float * 6)(cx, cy, radius, rotation_rad, thickness, 0.0),
        )

    @classmethod
    def arrow(
        cls,
        x0: float,
        y0: float,
        x1: float,
        y1: float,
        head_size: float,
        thickness: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_ARROW,
            color_rgba,
            (ctypes.c_float * 6)(x0, y0, x1, y1, head_size, thickness),
        )

    @classmethod
    def dashed_line(
        cls,
        x0: float,
        y0: float,
        x1: float,
        y1: float,
        thickness: float,
        dash_len: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_DASHED_LINE,
            color_rgba,
            (ctypes.c_float * 6)(x0, y0, x1, y1, thickness, dash_len),
        )

    @classmethod
    def parallelogram(
        cls,
        x: float,
        y: float,
        w: float,
        h: float,
        skew_x: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_PARALLELOGRAM,
            color_rgba,
            (ctypes.c_float * 6)(x, y, w, h, skew_x, 0.0),
        )

    @classmethod
    def parallelogram_outline(
        cls,
        x: float,
        y: float,
        w: float,
        h: float,
        skew_x: float,
        thickness: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_PARALLELOGRAM_OUTLINE,
            color_rgba,
            (ctypes.c_float * 6)(x, y, w, h, skew_x, thickness),
        )

    @classmethod
    def trapezoid(
        cls,
        cx: float,
        top_y: float,
        top_w: float,
        bottom_y: float,
        bottom_w: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_TRAPEZOID,
            color_rgba,
            (ctypes.c_float * 6)(cx, top_y, top_w, bottom_y, bottom_w, 0.0),
        )

    @classmethod
    def trapezoid_outline(
        cls,
        cx: float,
        top_y: float,
        top_w: float,
        bottom_y: float,
        bottom_w: float,
        thickness: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_TRAPEZOID_OUTLINE,
            color_rgba,
            (ctypes.c_float * 6)(cx, top_y, top_w, bottom_y, bottom_w, thickness),
        )

    @classmethod
    def double_arrow(
        cls,
        x0: float,
        y0: float,
        x1: float,
        y1: float,
        head_size: float,
        thickness: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_DOUBLE_ARROW,
            color_rgba,
            (ctypes.c_float * 6)(x0, y0, x1, y1, head_size, thickness),
        )

    @classmethod
    def dotted_line(
        cls,
        x0: float,
        y0: float,
        x1: float,
        y1: float,
        radius: float,
        spacing: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_DOTTED_LINE,
            color_rgba,
            (ctypes.c_float * 6)(x0, y0, x1, y1, radius, spacing),
        )

    @classmethod
    def chevron(
        cls,
        cx: float,
        cy: float,
        size: float,
        angle_rad: float,
        thickness: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_CHEVRON,
            color_rgba,
            (ctypes.c_float * 6)(cx, cy, size, angle_rad, thickness, 0.0),
        )

    @classmethod
    def right_triangle(
        cls,
        x: float,
        y: float,
        w: float,
        h: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_RIGHT_TRIANGLE,
            color_rgba,
            (ctypes.c_float * 6)(x, y, w, h, 0.0, 0.0),
        )

    @classmethod
    def right_triangle_outline(
        cls,
        x: float,
        y: float,
        w: float,
        h: float,
        thickness: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_RIGHT_TRIANGLE_OUTLINE,
            color_rgba,
            (ctypes.c_float * 6)(x, y, w, h, thickness, 0.0),
        )

    @classmethod
    def circle_segment(
        cls,
        cx: float,
        cy: float,
        radius: float,
        start_angle_rad: float,
        end_angle_rad: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_CIRCLE_SEGMENT,
            color_rgba,
            (ctypes.c_float * 6)(cx, cy, radius, start_angle_rad, end_angle_rad, 0.0),
        )

    @classmethod
    def regular_polygon(
        cls,
        cx: float,
        cy: float,
        radius: float,
        sides: float,
        rotation_rad: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_REGULAR_POLYGON,
            color_rgba,
            (ctypes.c_float * 6)(cx, cy, radius, sides, rotation_rad, 0.0),
        )

    @classmethod
    def regular_polygon_outline(
        cls,
        cx: float,
        cy: float,
        radius: float,
        sides: float,
        rotation_rad: float,
        thickness: float,
        color_rgba: int,
    ) -> AmeDrawCmd:
        return cls(
            AME_DRAW_REGULAR_POLYGON_OUTLINE,
            color_rgba,
            (ctypes.c_float * 6)(cx, cy, radius, sides, rotation_rad, thickness),
        )

    @classmethod
    def clip_push(cls, x: float, y: float, w: float, h: float) -> AmeDrawCmd:
        return cls(AME_DRAW_CLIP_PUSH, 0, (ctypes.c_float * 6)(x, y, w, h, 0.0, 0.0))

    @classmethod
    def clip_pop(cls) -> AmeDrawCmd:
        return cls(AME_DRAW_CLIP_POP, 0, (ctypes.c_float * 6)(0.0, 0.0, 0.0, 0.0, 0.0, 0.0))


def _default_lib_name() -> str:
    if sys.platform == "darwin":
        return "libame_ui.dylib"
    if sys.platform == "win32":
        return "ame_ui.dll"
    return "libame_ui.so"


def load_library(path: str | os.PathLike[str] | None = None) -> ctypes.CDLL:
    """Load the AmeUI shared library and bind C ABI v2 function signatures."""
    target = os.fspath(path) if path is not None else os.environ.get("AME_UI_LIB", _default_lib_name())
    lib = ctypes.CDLL(target)
    _bind_signatures(lib)
    version = lib.ame_ui_abi_version()
    if version != AME_UI_ABI_VERSION:
        raise RuntimeError(
            f"AmeUI native library ABI version {version} is incompatible with binding version {AME_UI_ABI_VERSION}"
        )
    return lib


def _bind_signatures(lib: ctypes.CDLL) -> None:
    c_void_p = ctypes.c_void_p
    c_char_p = ctypes.c_char_p
    c_int32 = ctypes.c_int32
    c_int64 = ctypes.c_int64
    c_uint32 = ctypes.c_uint32
    c_double = ctypes.c_double
    c_size_t = ctypes.c_size_t
    err_p = ctypes.POINTER(c_void_p)

    lib.ame_ui_abi_version.argtypes = []
    lib.ame_ui_abi_version.restype = c_uint32

    lib.ame_runtime_new.argtypes = [c_char_p, err_p]
    lib.ame_runtime_new.restype = c_void_p
    lib.ame_runtime_new_with_edition.argtypes = [c_char_p, c_uint32, err_p]
    lib.ame_runtime_new_with_edition.restype = c_void_p
    lib.ame_runtime_theme.argtypes = [c_void_p]
    lib.ame_runtime_theme.restype = c_int32
    lib.ame_runtime_set_theme.argtypes = [c_void_p, c_int32, err_p]
    lib.ame_runtime_set_theme.restype = c_int32
    lib.ame_runtime_invoke.argtypes = [c_void_p, c_char_p, err_p]
    lib.ame_runtime_invoke.restype = c_int32
    lib.ame_runtime_emit_text_change.argtypes = [c_void_p, c_char_p, c_char_p, err_p]
    lib.ame_runtime_emit_text_change.restype = c_int32
    lib.ame_runtime_emit_string_action.argtypes = [c_void_p, c_char_p, c_char_p, err_p]
    lib.ame_runtime_emit_string_action.restype = c_int32
    lib.ame_runtime_emit_checkbox_change.argtypes = [c_void_p, c_char_p, c_int32, err_p]
    lib.ame_runtime_emit_checkbox_change.restype = c_int32
    lib.ame_runtime_emit_number_change.argtypes = [c_void_p, c_char_p, c_double, err_p]
    lib.ame_runtime_emit_number_change.restype = c_int32
    lib.ame_runtime_next_action.argtypes = [c_void_p]
    lib.ame_runtime_next_action.restype = c_void_p
    lib.ame_runtime_next_event_json.argtypes = [c_void_p]
    lib.ame_runtime_next_event_json.restype = c_void_p
    lib.ame_runtime_app_name.argtypes = [c_void_p]
    lib.ame_runtime_app_name.restype = c_void_p
    lib.ame_runtime_window_json.argtypes = [c_void_p]
    lib.ame_runtime_window_json.restype = c_void_p
    lib.ame_runtime_get_int.argtypes = [c_void_p, c_char_p, ctypes.POINTER(c_int64)]
    lib.ame_runtime_get_int.restype = c_int32
    lib.ame_runtime_get_float.argtypes = [c_void_p, c_char_p, ctypes.POINTER(c_double)]
    lib.ame_runtime_get_float.restype = c_int32
    lib.ame_runtime_get_bool.argtypes = [c_void_p, c_char_p, ctypes.POINTER(c_int32)]
    lib.ame_runtime_get_bool.restype = c_int32
    lib.ame_runtime_get_string.argtypes = [c_void_p, c_char_p]
    lib.ame_runtime_get_string.restype = c_void_p
    lib.ame_runtime_set_int.argtypes = [c_void_p, c_char_p, c_int64, err_p]
    lib.ame_runtime_set_int.restype = c_int32
    lib.ame_runtime_set_float.argtypes = [c_void_p, c_char_p, c_double, err_p]
    lib.ame_runtime_set_float.restype = c_int32
    lib.ame_runtime_set_bool.argtypes = [c_void_p, c_char_p, c_int32, err_p]
    lib.ame_runtime_set_bool.restype = c_int32
    lib.ame_runtime_set_string.argtypes = [c_void_p, c_char_p, c_char_p, err_p]
    lib.ame_runtime_set_string.restype = c_int32
    lib.ame_runtime_set_binding_json.argtypes = [c_void_p, c_char_p, c_char_p, err_p]
    lib.ame_runtime_set_binding_json.restype = c_int32
    lib.ame_runtime_view_json.argtypes = [c_void_p]
    lib.ame_runtime_view_json.restype = c_void_p
    lib.ame_runtime_free.argtypes = [c_void_p]
    lib.ame_runtime_free.restype = None
    lib.ame_string_free.argtypes = [c_void_p]
    lib.ame_string_free.restype = None

    lib.ame_canvas_new.argtypes = [c_uint32, c_uint32]
    lib.ame_canvas_new.restype = c_void_p
    lib.ame_canvas_free.argtypes = [c_void_p]
    lib.ame_canvas_free.restype = None
    lib.ame_canvas_resize.argtypes = [c_void_p, c_uint32, c_uint32]
    lib.ame_canvas_resize.restype = c_int32
    lib.ame_canvas_clear.argtypes = [c_void_p, c_uint32]
    lib.ame_canvas_clear.restype = c_int32
    lib.ame_canvas_set_rgba.argtypes = [c_void_p, c_uint32, c_uint32, c_void_p, c_size_t]
    lib.ame_canvas_set_rgba.restype = c_int32
    lib.ame_canvas_blit_rgba.argtypes = [c_void_p, c_int32, c_int32, c_uint32, c_uint32, c_void_p, c_size_t]
    lib.ame_canvas_blit_rgba.restype = c_int32
    lib.ame_canvas_blit_rgba_region.argtypes = [c_void_p, c_uint32, c_uint32, c_void_p, c_size_t, c_uint32, c_uint32, c_uint32, c_uint32, c_int32, c_int32, c_uint32, c_uint32]
    lib.ame_canvas_blit_rgba_region.restype = c_int32
    lib.ame_canvas_copy_rgba.argtypes = [c_void_p, c_void_p, c_size_t]
    lib.ame_canvas_copy_rgba.restype = c_int32
    lib.ame_canvas_submit_commands.argtypes = [
        c_void_p,
        ctypes.POINTER(AmeDrawCmd),
        c_size_t,
    ]
    lib.ame_canvas_submit_commands.restype = c_int32
    lib.ame_canvas_rgba_ptr.argtypes = [
        c_void_p,
        ctypes.POINTER(c_uint32),
        ctypes.POINTER(c_uint32),
        ctypes.POINTER(c_size_t),
    ]
    lib.ame_canvas_rgba_ptr.restype = c_void_p
    lib.ame_canvas_command_count.argtypes = [c_void_p]
    lib.ame_canvas_command_count.restype = c_size_t


def _take_owned_string(lib: ctypes.CDLL, ptr: int | None) -> str | None:
    if not ptr:
        return None
    try:
        raw = ctypes.cast(ptr, ctypes.c_char_p).value
        return raw.decode("utf-8") if raw is not None else None
    finally:
        lib.ame_string_free(ptr)


class NativeRuntime:
    """Managed wrapper around an ``AmeRuntime*`` handle."""

    def __init__(self, source: str, *, lib: ctypes.CDLL | None = None) -> None:
        self._lib = lib if lib is not None else load_library()
        err = ctypes.c_void_p(None)
        handle = self._lib.ame_runtime_new(source.encode("utf-8"), ctypes.byref(err))
        if err.value:
            message = _take_owned_string(self._lib, err.value) or "failed to compile Ame source"
            if handle:
                self._lib.ame_runtime_free(handle)
            raise RuntimeError(message)
        if not handle:
            raise RuntimeError("failed to compile Ame source")
        self._handle: int | None = handle

    def close(self) -> None:
        if self._handle:
            self._lib.ame_runtime_free(self._handle)
            self._handle = None

    def _require_handle(self) -> int:
        if self._handle is None:
            raise RuntimeError("runtime is closed")
        return self._handle

    def get_int(self, name: str) -> int | None:
        out = ctypes.c_int64()
        return int(out.value) if self._lib.ame_runtime_get_int(self._require_handle(), name.encode("utf-8"), ctypes.byref(out)) == 1 else None

    def get_float(self, name: str) -> float | None:
        out = ctypes.c_double()
        return float(out.value) if self._lib.ame_runtime_get_float(self._require_handle(), name.encode("utf-8"), ctypes.byref(out)) == 1 else None

    def get_bool(self, name: str) -> bool | None:
        out = ctypes.c_int32()
        return bool(out.value) if self._lib.ame_runtime_get_bool(self._require_handle(), name.encode("utf-8"), ctypes.byref(out)) == 1 else None

    def get_string(self, name: str) -> str | None:
        return _take_owned_string(self._lib, self._lib.ame_runtime_get_string(self._require_handle(), name.encode("utf-8")))

    def theme(self) -> int:
        return int(self._lib.ame_runtime_theme(self._require_handle()))

    def set_theme(self, mode: int) -> None:
        err = ctypes.c_void_p(None)
        if self._lib.ame_runtime_set_theme(self._require_handle(), mode, ctypes.byref(err)) != 1:
            raise RuntimeError(_take_owned_string(self._lib, err.value) or "set_theme failed")

    def invoke(self, action: str) -> None:
        err = ctypes.c_void_p(None)
        if self._lib.ame_runtime_invoke(self._require_handle(), action.encode("utf-8"), ctypes.byref(err)) != 1:
            raise RuntimeError(_take_owned_string(self._lib, err.value) or f"invoke({action}) failed")

    def emit_text_change(self, action: str, value: str) -> None:
        err = ctypes.c_void_p(None)
        if self._lib.ame_runtime_emit_text_change(
            self._require_handle(), action.encode("utf-8"), value.encode("utf-8"), ctypes.byref(err)
        ) != 1:
            raise RuntimeError(_take_owned_string(self._lib, err.value) or f"emit_text_change({action}) failed")

    def emit_string_action(self, action: str, value: str) -> None:
        err = ctypes.c_void_p(None)
        if self._lib.ame_runtime_emit_string_action(
            self._require_handle(), action.encode("utf-8"), value.encode("utf-8"), ctypes.byref(err)
        ) != 1:
            raise RuntimeError(_take_owned_string(self._lib, err.value) or f"emit_string_action({action}) failed")

    def emit_checkbox_change(self, action: str, checked: bool) -> None:
        err = ctypes.c_void_p(None)
        if self._lib.ame_runtime_emit_checkbox_change(
            self._require_handle(), action.encode("utf-8"), 1 if checked else 0, ctypes.byref(err)
        ) != 1:
            raise RuntimeError(_take_owned_string(self._lib, err.value) or f"emit_checkbox_change({action}) failed")

    def emit_number_change(self, action: str, value: float) -> None:
        err = ctypes.c_void_p(None)
        if self._lib.ame_runtime_emit_number_change(
            self._require_handle(), action.encode("utf-8"), value, ctypes.byref(err)
        ) != 1:
            raise RuntimeError(_take_owned_string(self._lib, err.value) or f"emit_number_change({action}) failed")

    def next_action(self) -> str | None:
        return _take_owned_string(self._lib, self._lib.ame_runtime_next_action(self._require_handle()))

    def next_event(self) -> dict[str, Any] | None:
        raw = _take_owned_string(self._lib, self._lib.ame_runtime_next_event_json(self._require_handle()))
        return json.loads(raw) if raw is not None else None

    def app_name(self) -> str | None:
        return _take_owned_string(self._lib, self._lib.ame_runtime_app_name(self._require_handle()))

    def window(self) -> dict[str, Any] | None:
        raw = _take_owned_string(self._lib, self._lib.ame_runtime_window_json(self._require_handle()))
        return json.loads(raw) if raw is not None else None

    def set_int(self, name: str, value: int) -> None:
        err = ctypes.c_void_p(None)
        if self._lib.ame_runtime_set_int(self._require_handle(), name.encode("utf-8"), value, ctypes.byref(err)) != 1:
            raise RuntimeError(_take_owned_string(self._lib, err.value) or f"set_int({name}) failed")

    def set_float(self, name: str, value: float) -> None:
        err = ctypes.c_void_p(None)
        if self._lib.ame_runtime_set_float(self._require_handle(), name.encode("utf-8"), value, ctypes.byref(err)) != 1:
            raise RuntimeError(_take_owned_string(self._lib, err.value) or f"set_float({name}) failed")

    def set_bool(self, name: str, value: bool) -> None:
        err = ctypes.c_void_p(None)
        if self._lib.ame_runtime_set_bool(self._require_handle(), name.encode("utf-8"), 1 if value else 0, ctypes.byref(err)) != 1:
            raise RuntimeError(_take_owned_string(self._lib, err.value) or f"set_bool({name}) failed")

    def set_string(self, name: str, value: str) -> None:
        err = ctypes.c_void_p(None)
        if self._lib.ame_runtime_set_string(
            self._require_handle(), name.encode("utf-8"), value.encode("utf-8"), ctypes.byref(err)
        ) != 1:
            raise RuntimeError(_take_owned_string(self._lib, err.value) or f"set_string({name}) failed")

    def view_tree(self) -> dict[str, Any] | None:
        raw = _take_owned_string(self._lib, self._lib.ame_runtime_view_json(self._require_handle()))
        return json.loads(raw) if raw is not None else None

    def set_binding(self, name: str, value: Any) -> None:
        err = ctypes.c_void_p(None)
        ok = self._lib.ame_runtime_set_binding_json(
            self._require_handle(), name.encode("utf-8"), json.dumps(value, allow_nan=False).encode("utf-8"), ctypes.byref(err)
        )
        if ok != 1:
            message = _take_owned_string(self._lib, err.value) or f"set_binding({name}) failed"
            raise RuntimeError(message)

    def __enter__(self) -> NativeRuntime:
        return self

    def __exit__(self, *_: object) -> None:
        self.close()


class NativeCanvas:
    """Managed wrapper around an ``AmeCanvas*`` zero-JSON RGBA8 surface."""

    def __init__(self, width: int, height: int, *, lib: ctypes.CDLL | None = None) -> None:
        self._lib = lib if lib is not None else load_library()
        handle = self._lib.ame_canvas_new(width, height)
        if not handle:
            raise ValueError(f"invalid canvas dimensions: {width}x{height}")
        self._handle: int | None = handle
        self.width = width
        self.height = height

    def close(self) -> None:
        if self._handle:
            self._lib.ame_canvas_free(self._handle)
            self._handle = None

    def _require_handle(self) -> int:
        if self._handle is None:
            raise RuntimeError("canvas is closed")
        return self._handle

    def resize(self, width: int, height: int) -> None:
        if self._lib.ame_canvas_resize(self._require_handle(), width, height) != 1:
            raise ValueError(f"canvas resize failed: {width}x{height}")
        self.width = width
        self.height = height

    def clear(self, color_rgba: int) -> None:
        if self._lib.ame_canvas_clear(self._require_handle(), color_rgba) != 1:
            raise RuntimeError("canvas clear failed")

    def submit_commands(self, commands: Sequence[AmeDrawCmd]) -> None:
        count = len(commands)
        if count == 0:
            ok = self._lib.ame_canvas_submit_commands(self._require_handle(), None, 0)
        else:
            array = (AmeDrawCmd * count)(*commands)
            ok = self._lib.ame_canvas_submit_commands(self._require_handle(), array, count)
        if ok != 1:
            raise RuntimeError("canvas submit_commands failed")

    def command_count(self) -> int:
        return int(self._lib.ame_canvas_command_count(self._require_handle()))

    def set_rgba(self, width: int, height: int, pixels: bytes | bytearray | memoryview) -> None:
        buf = bytes(pixels)
        if self._lib.ame_canvas_set_rgba(self._require_handle(), width, height, buf, len(buf)) != 1:
            raise ValueError(f"canvas set_rgba failed: {width}x{height} ({len(buf)} bytes)")
        self.width = width
        self.height = height

    def blit_rgba(
        self, dst_x: int, dst_y: int, src_w: int, src_h: int, pixels: bytes | bytearray | memoryview
    ) -> None:
        buf = bytes(pixels)
        if self._lib.ame_canvas_blit_rgba(
            self._require_handle(), dst_x, dst_y, src_w, src_h, buf, len(buf)
        ) != 1:
            raise ValueError(f"canvas blit_rgba failed: {src_w}x{src_h} ({len(buf)} bytes)")

    def blit_rgba_region(
        self,
        src_w: int,
        src_h: int,
        pixels: bytes | bytearray | memoryview,
        src_x: int,
        src_y: int,
        region_w: int,
        region_h: int,
        dst_x: int,
        dst_y: int,
        dst_w: int,
        dst_h: int,
    ) -> None:
        buf = bytes(pixels)
        if self._lib.ame_canvas_blit_rgba_region(
            self._require_handle(),
            src_w,
            src_h,
            buf,
            len(buf),
            src_x,
            src_y,
            region_w,
            region_h,
            dst_x,
            dst_y,
            dst_w,
            dst_h,
        ) != 1:
            raise ValueError(
                f"canvas blit_rgba_region failed: src={src_w}x{src_h} region={src_x},{src_y},{region_w}x{region_h} dst={dst_x},{dst_y},{dst_w}x{dst_h}"
            )

    def copy_rgba(self) -> bytes:
        size = self.width * self.height * 4
        if size > MAX_CANVAS_BYTES:
            raise ValueError(f"canvas copy_rgba size exceeds {MAX_CANVAS_BYTES} bytes")
        buf = ctypes.create_string_buffer(size)
        if self._lib.ame_canvas_copy_rgba(self._require_handle(), buf, size) != 1:
            raise RuntimeError("canvas copy_rgba failed")
        return buf.raw

    def __enter__(self) -> NativeCanvas:
        return self

    def __exit__(self, *_: object) -> None:
        self.close()
