"""Small Python frontend for Ame UI's language-neutral view tree.

The package intentionally uses only the Python standard library. Its builders
assign ephemeral routing IDs and structural slot identities when ``build_tree``
serializes the immutable description.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any, Iterable

import json
import base64
import binascii
import math
import re


TREE_VERSION = 79
HOST_PROTOCOL_VERSION = 9


def _integer(value: Any, name: str, minimum: int, maximum: int) -> None:
    if type(value) is not int:
        raise TypeError(f"{name} must be an integer")
    if not minimum <= value <= maximum:
        raise ValueError(f"{name} must be between {minimum} and {maximum}")


def _string(value: Any, name: str) -> None:
    if not isinstance(value, str):
        raise TypeError(f"{name} must be a string")


def _action_id(value: str | None, name: str = "action_id") -> None:
    if value is not None and (not isinstance(value, str) or not value):
        raise ValueError(f"{name} must be a non-empty string when provided")


@dataclass(frozen=True)
class View:
    kind: str
    value: Any = None
    children: tuple[View, ...] = ()
    key: str | int | None = None


@dataclass(frozen=True)
class Action:
    target: int
    action_id: str
    value: str | bool | int | float | dict[str, Any] | None


class HostProtocolError(ValueError):
    """Raised when a host record does not match the supported protocol."""


def view(kind: str, value: Any = None, children: Iterable[View] = ()) -> View:
    """Create a generic node for a schema-defined Ame UI kind."""
    if not kind or not isinstance(kind, str):
        raise ValueError("view kind must be a non-empty string")
    return View(kind, value, tuple(children))


def vstack(*children: View) -> View:
    return view("v_stack", children=children)


def hstack(*children: View) -> View:
    return view("h_stack", children=children)


def z_stack(*children: View) -> View:
    """Layer views in paint order; later children are placed above the first."""
    if not children:
        raise ValueError("z_stack requires at least one child")
    return view("z_stack", children=children)


def positioned(
    child: View,
    *,
    top: int | None = None,
    right: int | None = None,
    bottom: int | None = None,
    left: int | None = None,
) -> View:
    """Place a child against its nearest ZStack using logical-pixel offsets."""
    if not isinstance(child, View):
        raise TypeError("positioned child must be a View")
    edges = {"top": top, "right": right, "bottom": bottom, "left": left}
    if all(value is None for value in edges.values()):
        raise ValueError("positioned requires at least one edge offset")
    for edge, value in edges.items():
        if value is not None:
            _integer(value, f"positioned {edge}", 0, 32768)
    return view("positioned", edges, (child,))


def center(*children: View) -> View:
    return view("center", children=children)


def overlay(base: View, foreground: View, dismiss_action_id: str | None = None) -> View:
    """Place a centered modal; optionally name its backdrop/Escape action."""
    if not isinstance(base, View) or not isinstance(foreground, View):
        raise TypeError("overlay expects a base View and a foreground View")
    _action_id(dismiss_action_id, "dismiss_action_id")
    return view("overlay", {"dismiss_action_id": dismiss_action_id}, (base, center(foreground)))


def context_menu(child: View, items: Iterable[tuple[str, str] | tuple[str, str, bool]]) -> View:
    """Attach pointer-positioned named actions to a view for secondary-click."""
    if not isinstance(child, View):
        raise TypeError("context_menu child must be a View")
    normalized = []
    seen: set[str] = set()
    for item in items:
        if len(item) not in (2, 3):
            raise ValueError("context menu items are (action_id, label[, disabled])")
        action_id, label = item[0], item[1]
        disabled = item[2] if len(item) == 3 else False
        _action_id(action_id)
        _string(label, "context menu label")
        if not label.strip() or len(label) > 256 or action_id in seen:
            raise ValueError("context menu labels must be non-empty and action IDs unique")
        if type(disabled) is not bool:
            raise TypeError("context menu disabled state must be bool")
        seen.add(action_id)
        normalized.append({"action_id": action_id, "label": label, "disabled": disabled})
    if not normalized or len(normalized) > 64:
        raise ValueError("context menus require 1–64 items")
    return view("context_menu", {"items": normalized}, (child,))


def card(*children: View) -> View:
    return view("card", children=children)


def scroll_view(height: int, *children: View) -> View:
    _integer(height, "height", 1, 4_294_967_295)
    return view("scroll_view", {"height": height}, children)


def spacer() -> View:
    return view("spacer")


def max_width(width: int, *children: View) -> View:
    _integer(width, "width", 1, 4_294_967_295)
    return view("max_width", {"width": width}, children)


def stack(axis: str, spacing: int, *children: View) -> View:
    if axis not in ("vertical", "horizontal"):
        raise ValueError("axis must be 'vertical' or 'horizontal'")
    _integer(spacing, "spacing", 0, 4_294_967_295)
    return view("stack", {"axis": axis, "spacing": spacing}, children)


def grid(columns: int, spacing: int, *children: View) -> View:
    """Lay out children in equal fractional columns and automatic rows."""
    _integer(columns, "columns", 1, 16)
    _integer(spacing, "spacing", 0, 256)
    return view("grid", {"columns": columns, "spacing": spacing}, children)


def grid_span(
    columns: int, rows: int, child: View, *, column: int | None = None, row: int | None = None
) -> View:
    """Make a grid item span tracks, optionally at a 1-based cell position."""
    _integer(columns, "grid column span", 1, 16)
    _integer(rows, "grid row span", 1, 256)
    if column is not None:
        _integer(column, "grid column", 1, 16)
    if row is not None:
        _integer(row, "grid row", 1, 256)
    if not isinstance(child, View):
        raise TypeError("grid_span expects a View child")
    return view(
        "grid_span",
        {"column": column, "row": row, "columns": columns, "rows": rows},
        (child,),
    )


def virtual_list(
    height: int, row_height: int, overscan: int, *children: View
) -> View:
    """Virtualize stable-keyed fixed-height rows in a dedicated scroll viewport."""
    _integer(height, "height", 1, 16_384)
    _integer(row_height, "row_height", 1, 4096)
    _integer(overscan, "overscan", 0, 64)
    return view(
        "virtual_list",
        {
            "height": height,
            "row_height": row_height,
            "overscan": overscan,
            "total_count": len(children),
            "start_index": 0,
        },
        children,
    )


def for_each(*children: View) -> View:
    """Build a keyed collection; every direct child must be wrapped in ``keyed``."""
    return view("for_each", children=children)


def keyed(child: View, key: str | int) -> View:
    """Give a ForEach child stable identity across insertions and reordering."""
    if isinstance(key, bool) or not isinstance(key, (str, int)):
        raise TypeError("stable keys must be strings or integers, not booleans")
    if isinstance(key, int) and abs(key) > 9_007_199_254_740_991:
        raise ValueError("integer stable keys must fit the interoperable JSON range")
    return View(child.kind, child.value, child.children, key)


def progress_bar(value: int) -> View:
    _integer(value, "value", 0, 100)
    return view("progress_bar", {"value": value})


def slider(value: float, minimum: float, maximum: float, *, action_id: str | None = None) -> View:
    """Create a controlled floating-point slider with a portable action ID."""
    for name, number in (("value", value), ("minimum", minimum), ("maximum", maximum)):
        if isinstance(number, bool) or not isinstance(number, (int, float)) or not math.isfinite(number):
            raise ValueError(f"slider {name} must be a finite number")
    if minimum >= maximum or not math.isfinite(maximum - minimum) or not minimum <= value <= maximum:
        raise ValueError("slider value must be within an increasing finite range")
    result = {"value": float(value), "min": float(minimum), "max": float(maximum), "disabled": False}
    if action_id is not None:
        _string(action_id, "action_id")
        result["action_id"] = action_id
    return view("slider", result)


def text(value: str) -> View:
    _string(value, "text")
    return view("text", value)


def title(value: str) -> View:
    _string(value, "title")
    return view("title", value)


def caption(value: str) -> View:
    _string(value, "caption")
    return view("caption", value)


def text_sized(value: str, size: int, role: str = "body") -> View:
    _string(value, "text")
    _integer(size, "size", 1, 512)
    if role not in ("body", "title", "caption", "accent"):
        raise ValueError("role must be 'body', 'title', 'caption', or 'accent'")
    return view("text_sized", {"text": value, "size": size, "role": role})


def button(
    label: str,
    action_id: str | None = None,
    *,
    tone: str = "secondary",
    size: str = "regular",
    disabled: bool = False,
    action_value: str | None = None,
) -> View:
    _string(label, "label")
    _action_id(action_id)
    if action_value is not None:
        _string(action_value, "action_value")
        if action_id is None:
            raise ValueError("action_value requires action_id")
    if tone not in ("primary", "secondary", "destructive"):
        raise ValueError("tone must be primary, secondary, or destructive")
    if size not in ("small", "regular", "large"):
        raise ValueError("size must be small, regular, or large")
    if not isinstance(disabled, bool):
        raise TypeError("disabled must be a boolean")
    value: dict[str, Any] = {
        "label": label,
        "tone": tone,
        "size": size,
        "disabled": disabled,
    }
    if action_id is not None:
        value["action_id"] = action_id
    if action_value is not None:
        value["action_value"] = action_value
    return view("button", value)


def checkbox(
    label: str,
    checked: bool,
    action_id: str | None = None,
    *,
    disabled: bool = False,
    indeterminate: bool = False,
) -> View:
    _string(label, "label")
    _action_id(action_id)
    if not isinstance(checked, bool) or not isinstance(disabled, bool) or not isinstance(indeterminate, bool):
        raise TypeError("checked, disabled, and indeterminate must be booleans")
    value: dict[str, Any] = {
        "label": label,
        "checked": checked,
        "disabled": disabled,
        "indeterminate": indeterminate,
    }
    if action_id is not None:
        value["action_id"] = action_id
    return view("checkbox", value)


def text_field(
    value: str,
    placeholder: str = "",
    *,
    change_action_id: str | None = None,
    submit_action_id: str | None = None,
) -> View:
    _string(value, "value")
    _string(placeholder, "placeholder")
    _action_id(change_action_id, "change_action_id")
    _action_id(submit_action_id, "submit_action_id")
    data: dict[str, Any] = {"value": value, "placeholder": placeholder}
    if change_action_id is not None:
        data["change_action_id"] = change_action_id
    if submit_action_id is not None:
        data["submit_action_id"] = submit_action_id
    return view("text_field", data)


def text_area(
    value: str,
    placeholder: str = "",
    *,
    height: int = 120,
    change_action_id: str | None = None,
    submit_action_id: str | None = None,
) -> View:
    _string(value, "value")
    _string(placeholder, "placeholder")
    _integer(height, "height", 48, 4096)
    _action_id(change_action_id, "change_action_id")
    _action_id(submit_action_id, "submit_action_id")
    data: dict[str, Any] = {
        "value": value,
        "placeholder": placeholder,
        "height": height,
    }
    if change_action_id is not None:
        data["change_action_id"] = change_action_id
    if submit_action_id is not None:
        data["submit_action_id"] = submit_action_id
    return view("text_area", data)


def aligned(alignment: str, *children: View) -> View:
    if alignment not in ("start", "center", "end", "stretch"):
        raise ValueError("alignment must be start, center, end, or stretch")
    return view("aligned", {"alignment": alignment}, children)


def frame(width: int | None, height: int | None, *children: View) -> View:
    for name, dimension in (("width", width), ("height", height)):
        if dimension is not None:
            _integer(dimension, name, 0, 4_294_967_295)
    return view("frame", {"width": width, "height": height}, children)


def padding(
    *children: View,
    top: int = 0,
    right: int = 0,
    bottom: int = 0,
    left: int = 0,
) -> View:
    for name, inset in (("top", top), ("right", right), ("bottom", bottom), ("left", left)):
        _integer(inset, name, 0, 4_294_967_295)
    return view(
        "padding",
        {"insets": {"top": top, "right": right, "bottom": bottom, "left": left}},
        children,
    )


def layout_limits(
    *,
    min_width: int | None = None,
    max_width: int | None = None,
    min_height: int | None = None,
    max_height: int | None = None,
    children: Iterable[View],
) -> View:
    for name, dimension in (
        ("min_width", min_width),
        ("max_width", max_width),
        ("min_height", min_height),
        ("max_height", max_height),
    ):
        if dimension is not None:
            _integer(dimension, name, 0, 4_294_967_295)
    return view(
        "layout_limits",
        {
            "min_width": min_width,
            "max_width": max_width,
            "min_height": min_height,
            "max_height": max_height,
        },
        children,
    )


def image(source: str, width: int, height: int, *, fit: str = "contain") -> View:
    _string(source, "source")
    _integer(width, "width", 1, 4096)
    _integer(height, "height", 1, 4096)
    if fit not in ("contain", "cover", "fill"):
        raise ValueError("fit must be 'contain', 'cover', or 'fill'")
    return view(
        "image", {"source": source, "width": width, "height": height, "fit": fit}
    )


def asset_image(
    asset_id: str,
    revision: int,
    width: int,
    height: int,
    *,
    fit: str = "contain",
) -> View:
    """Refer to host-provided image data without embedding bytes or file paths."""
    _string(asset_id, "asset_id")
    if not asset_id or len(asset_id) > 1024:
        raise ValueError("asset_id must contain 1–1024 characters")
    _integer(revision, "revision", 0, 9_007_199_254_740_991)
    _integer(width, "width", 1, 4096)
    _integer(height, "height", 1, 4096)
    if fit not in ("contain", "cover", "fill"):
        raise ValueError("fit must be 'contain', 'cover', or 'fill'")
    return view(
        "asset_image",
        {"asset_id": asset_id, "revision": revision, "width": width, "height": height, "fit": fit},
    )


def svg(source: str, width: int, height: int, *, fit: str = "contain") -> View:
    _string(source, "source")
    _integer(width, "width", 1, 4096)
    _integer(height, "height", 1, 4096)
    if fit not in ("contain", "cover", "fill"):
        raise ValueError("fit must be 'contain', 'cover', or 'fill'")
    return view(
        "svg", {"source": source, "width": width, "height": height, "fit": fit}
    )


def build_tree(root: View) -> dict[str, Any]:
    """Assign routing IDs and structural slot paths, then return a JSON tree."""
    next_id = 0
    seen_paths: set[tuple[Any, ...]] = set()

    def lower(
        node: View,
        segments: tuple[tuple[str, Any], ...],
        parent_kind: str | None = None,
    ) -> dict[str, Any]:
        nonlocal next_id
        if parent_kind in {"for_each", "virtual_list"}:
            if node.key is None:
                raise ValueError("every direct keyed-list child needs a stable key")
            key_type = "string" if isinstance(node.key, str) else "integer"
            node_segments = segments + (("key", (key_type, node.key)),)
        else:
            if node.key is not None:
                raise ValueError("stable keys can only be used by direct keyed-list children")
            node_segments = segments
        serialized_segments = [
            {
                "kind": kind,
                "value": (
                    {"type": value[0], "value": value[1]}
                    if kind == "key"
                    else value
                ),
            }
            for kind, value in node_segments
        ]
        if node_segments in seen_paths:
            raise ValueError(f"duplicate structural identity: {serialized_segments!r}")
        seen_paths.add(node_segments)
        node_id = next_id
        if node_id > 9_007_199_254_740_991:
            raise ValueError("view tree exceeds the interoperable JSON ID range")
        next_id += 1
        kind: dict[str, Any] = {"type": node.kind}
        if node.value is not None:
            kind["value"] = node.value
        return {
            "id": node_id,
            "identity": {"segments": serialized_segments},
            "kind": kind,
            "children": [
                lower(
                    child,
                    node_segments
                    if node.kind in {"for_each", "virtual_list"}
                    else node_segments
                    + (
                        (("branch", node.value.get("branch")),)
                        if node.kind == "conditional"
                        else (("slot", index),)
                    ),
                    node.kind,
                )
                for index, child in enumerate(node.children)
            ],
        }

    if not isinstance(root, View):
        raise TypeError("build_tree expects a View root")
    return {"version": TREE_VERSION, "root": lower(root, ())}


def dumps(root: View) -> str:
    """Serialize a view with readable Unicode and compact JSON Lines output."""
    return dump_tree(build_tree(root))


def dump_tree(tree: dict[str, Any]) -> str:
    """Serialize an already-built tree as one compact JSON Lines record."""
    validate_tree(tree)
    return json.dumps(tree, ensure_ascii=False, separators=(",", ":"))


def validate_tree(tree: Any) -> None:
    """Validate a decoded shared tree before a frontend forwards it to a host."""
    if not isinstance(tree, dict) or set(tree) != {"version", "root"}:
        raise ValueError("tree must contain exactly version and root")
    if type(tree["version"]) is not int or tree["version"] != TREE_VERSION:
        raise ValueError(f"tree version must be {TREE_VERSION}")

    ids: set[int] = set()
    paths: set[tuple[Any, ...]] = set()
    containers = {"v_stack", "h_stack", "center", "overlay", "card", "scroll_view", "for_each", "keep_alive", "animated_visibility", "grid", "virtual_list", "z_stack", "gesture_surface", "backdrop_blur"}
    single_child = {"frame", "aligned", "max_width", "layout_limits", "padding", "grid_span", "context_menu", "positioned", "accordion", "animated_visibility", "gesture_surface", "backdrop_blur"}
    leaves = {
        "spacer", "text", "title", "caption", "text_sized", "progress_bar", "slider",
        "svg", "image", "asset_image", "button", "checkbox", "text_field", "text_area",
        "stepper", "pagination", "badge", "timeline", "command_palette", "diff", "font_picker", "gradient_picker", "curve_editor",
    }

    def require_mapping(value: Any, expected: set[str], label: str) -> dict[str, Any]:
        if not isinstance(value, dict) or set(value) != expected:
            raise ValueError(f"{label} must contain exactly {sorted(expected)}")
        return value

    def optional_fields(value: Any, required: set[str], optional: set[str], label: str) -> dict[str, Any]:
        if not isinstance(value, dict) or not required.issubset(value) or not set(value).issubset(required | optional):
            raise ValueError(f"{label} has missing or unknown fields")
        return value

    def safe_dimension(value: Any, name: str, minimum: int = 0, maximum: int = 4_294_967_295) -> None:
        if type(value) is not int or not minimum <= value <= maximum:
            raise ValueError(f"{name} is outside the supported integer range")

    def action_fields(value: dict[str, Any], names: set[str]) -> None:
        for name in names:
            if name in value and value[name] is not None and (not isinstance(value[name], str) or not value[name]):
                raise ValueError(f"{name} must be a non-empty string")

    def validate_kind_value(kind: str, value: Any, has_value: bool) -> None:
        no_value = {"v_stack", "h_stack", "center", "card", "spacer", "for_each", "z_stack", "animated_visibility", "gesture_surface"}
        if kind == "backdrop_blur":
            value = optional_fields(value, {"radius"}, set(), "backdrop_blur value")
            radius = value["radius"]
            if type(radius) is not int or radius < 1 or radius > 128:
                raise ValueError("backdrop_blur radius must be an integer in 1..=128")
        elif kind == "gesture_surface":
            value = optional_fields(value, set(), {"pinch", "pan_x", "pan_y"}, "gesture_surface value")
            if not any(value.get(edge) is not None for edge in ("pinch", "pan_x", "pan_y")):
                raise ValueError("gesture_surface requires at least one of pinch, pan_x, pan_y")
            for edge in ("pinch", "pan_x", "pan_y"):
                if value.get(edge) is not None:
                    _string(value[edge], f"gesture_surface {edge}")
                    if not value[edge].strip() or len(value[edge]) > 1024:
                        raise ValueError(f"gesture_surface {edge} is invalid")
        elif kind == "keep_alive":
            value = require_mapping(value, {"selected"}, "keep_alive value")
            safe_dimension(value["selected"], "keep_alive selected")
        elif kind in no_value:
            if has_value:
                raise ValueError(f"{kind} does not take a value")
        elif kind == "overlay":
            value = require_mapping(value, {"dismiss_action_id"}, "overlay value")
            action_fields(value, {"dismiss_action_id"})
        elif kind == "positioned":
            value = require_mapping(value, {"top", "right", "bottom", "left"}, "positioned value")
            if not any(value[edge] is not None for edge in ("top", "right", "bottom", "left")):
                raise ValueError("positioned requires at least one edge offset")
            for edge in ("top", "right", "bottom", "left"):
                if value[edge] is not None:
                    safe_dimension(value[edge], f"positioned {edge}", 0, 32768)
        elif kind == "context_menu":
            value = require_mapping(value, {"items"}, "context menu value")
            items = value["items"]
            if not isinstance(items, list) or not 1 <= len(items) <= 64:
                raise ValueError("context menu requires 1–64 items")
            seen_actions: set[str] = set()
            for item in items:
                item = require_mapping(item, {"action_id", "label", "disabled"}, "context menu item")
                action_fields(item, {"action_id"})
                _string(item["label"], "context menu label")
                if not item["label"].strip() or len(item["label"]) > 256 or type(item["disabled"]) is not bool:
                    raise ValueError("context menu item is invalid")
                if item["action_id"] in seen_actions:
                    raise ValueError("context menu action IDs must be unique")
                seen_actions.add(item["action_id"])
        elif kind in {"text", "title", "caption"}:
            if not isinstance(value, str):
                raise ValueError(f"{kind} value must be a string")
        elif kind == "stack":
            value = require_mapping(value, {"axis", "spacing"}, "stack value")
            if value["axis"] not in ("vertical", "horizontal"):
                raise ValueError("stack axis is invalid")
            safe_dimension(value["spacing"], "stack spacing")
        elif kind == "grid":
            value = require_mapping(value, {"columns", "spacing"}, "grid value")
            safe_dimension(value["columns"], "grid columns", 1, 16)
            safe_dimension(value["spacing"], "grid spacing", 0, 256)
        elif kind == "grid_span":
            value = require_mapping(value, {"column", "row", "columns", "rows"}, "grid span value")
            if value["column"] is not None:
                safe_dimension(value["column"], "grid column", 1, 16)
            if value["row"] is not None:
                safe_dimension(value["row"], "grid row", 1, 256)
            safe_dimension(value["columns"], "grid column span", 1, 16)
            safe_dimension(value["rows"], "grid row span", 1, 256)
        elif kind == "virtual_list":
            value = optional_fields(
                value,
                {"height", "row_height", "overscan", "total_count", "start_index"},
                {"source_id", "grid", "variable_height"},
                "virtual list value",
            )
            safe_dimension(value["height"], "virtual list height", 1, 16_384)
            safe_dimension(value["row_height"], "virtual row height", 1, 4096)
            safe_dimension(value["overscan"], "virtual list overscan", 0, 64)
            safe_dimension(value["total_count"], "virtual list total count", 0, 9_007_199_254_740_991)
            safe_dimension(value["start_index"], "virtual list start index", 0, 9_007_199_254_740_991)
            if "source_id" in value and value["source_id"] is not None and (not isinstance(value["source_id"], str) or not value["source_id"]):
                raise ValueError("virtual list source id must be a non-empty string or null")
            if "variable_height" in value and type(value["variable_height"]) is not bool:
                raise ValueError("virtual list variable_height must be a boolean")
        elif kind == "scroll_view":
            value = require_mapping(value, {"height"}, "scroll view value")
            safe_dimension(value["height"], "scroll view height", 1)
        elif kind == "frame":
            value = require_mapping(value, {"width", "height"}, "frame value")
            for dimension in value.values():
                if dimension is not None:
                    safe_dimension(dimension, "frame dimension")
        elif kind == "aligned":
            value = require_mapping(value, {"alignment"}, "alignment value")
            if value["alignment"] not in ("start", "center", "end", "stretch"):
                raise ValueError("alignment value is invalid")
        elif kind == "max_width":
            value = require_mapping(value, {"width"}, "maximum width value")
            safe_dimension(value["width"], "maximum width", 1)
        elif kind == "layout_limits":
            value = require_mapping(value, {"min_width", "max_width", "min_height", "max_height"}, "layout limits value")
            for dimension in value.values():
                if dimension is not None:
                    safe_dimension(dimension, "layout limit")
            if value["min_width"] is not None and value["max_width"] is not None and value["min_width"] > value["max_width"]:
                raise ValueError("layout minimum width cannot exceed its maximum")
            if value["min_height"] is not None and value["max_height"] is not None and value["min_height"] > value["max_height"]:
                raise ValueError("layout minimum height cannot exceed its maximum")
        elif kind == "padding":
            value = require_mapping(value, {"insets"}, "padding value")
            insets = require_mapping(value["insets"], {"top", "right", "bottom", "left"}, "padding insets")
            for inset in insets.values():
                safe_dimension(inset, "padding inset")
        elif kind == "conditional":
            value = require_mapping(value, {"branch"}, "conditional value")
            if value["branch"] not in ("then", "else"):
                raise ValueError("conditional branch is invalid")
        elif kind == "text_sized":
            value = require_mapping(value, {"text", "size", "role"}, "sized text value")
            if not isinstance(value["text"], str) or value["role"] not in ("body", "title", "caption", "accent"):
                raise ValueError("sized text value is invalid")
            safe_dimension(value["size"], "text size", 1, 512)
        elif kind == "progress_bar":
            value = require_mapping(value, {"value"}, "progress value")
            safe_dimension(value["value"], "progress value", 0, 100)
        elif kind == "slider":
            value = optional_fields(value, {"value", "min", "max", "disabled"}, {"action_id"}, "slider value")
            numbers = (value["value"], value["min"], value["max"])
            if any(isinstance(number, bool) or not isinstance(number, (int, float)) or not math.isfinite(number) for number in numbers):
                raise ValueError("slider values and bounds must be finite numbers")
            if value["min"] >= value["max"] or not math.isfinite(value["max"] - value["min"]) or not value["min"] <= value["value"] <= value["max"]:
                raise ValueError("slider value must be within an increasing range")
            if type(value["disabled"]) is not bool:
                raise ValueError("slider disabled must be a boolean")
            action_fields(value, {"action_id"})
        elif kind in {"svg", "image"}:
            value = require_mapping(value, {"source", "width", "height", "fit"}, f"{kind} value")
            if not isinstance(value["source"], str):
                raise ValueError(f"{kind} source must be a string")
            safe_dimension(value["width"], f"{kind} width", 1, 4096)
            safe_dimension(value["height"], f"{kind} height", 1, 4096)
            if value["fit"] not in ("contain", "cover", "fill"):
                raise ValueError(f"{kind} fit must be contain, cover, or fill")
        elif kind == "asset_image":
            value = require_mapping(
                value, {"asset_id", "revision", "width", "height", "fit"}, "asset image value"
            )
            if not isinstance(value["asset_id"], str) or not value["asset_id"] or len(value["asset_id"]) > 1024:
                raise ValueError("asset image ID must contain 1–1024 characters")
            safe_dimension(value["revision"], "asset revision", 0, 9_007_199_254_740_991)
            safe_dimension(value["width"], "asset image width", 1, 4096)
            safe_dimension(value["height"], "asset image height", 1, 4096)
            if value["fit"] not in ("contain", "cover", "fill"):
                raise ValueError("asset image fit must be contain, cover, or fill")
        elif kind == "button":
            value = optional_fields(value, {"label", "tone", "size", "disabled"}, {"action_id", "action_value"}, "button value")
            if not isinstance(value["label"], str) or value["tone"] not in ("primary", "secondary", "destructive") or value["size"] not in ("small", "regular", "large") or type(value["disabled"]) is not bool:
                raise ValueError("button value is outside the supported range")
            if "action_value" in value and not isinstance(value["action_value"], str):
                raise ValueError("button action_value must be a string")
            if "action_value" in value and not isinstance(value.get("action_id"), str):
                raise ValueError("button action_value requires action_id")
            action_fields(value, {"action_id"})
        elif kind == "checkbox":
            # `disabled` and `indeterminate` carry serde defaults in the Rust
            # contract, so the adapter accepts trees that omit them.
            value = optional_fields(value, {"label", "checked"}, {"disabled", "indeterminate", "action_id"}, "checkbox value")
            if not isinstance(value["label"], str) or type(value["checked"]) is not bool:
                raise ValueError("checkbox value is invalid")
            for flag in ("disabled", "indeterminate"):
                if flag in value and type(value[flag]) is not bool:
                    raise ValueError("checkbox value is invalid")
            action_fields(value, {"action_id"})
        elif kind in {"text_field", "text_area"}:
            required = {"value", "placeholder"} | ({"height"} if kind == "text_area" else set())
            value = optional_fields(value, required, {"change_action_id", "submit_action_id"}, f"{kind} value")
            if not isinstance(value["value"], str) or not isinstance(value["placeholder"], str):
                raise ValueError(f"{kind} text fields must be strings")
            if kind == "text_area":
                safe_dimension(value["height"], "text area height", 48, 4096)
            action_fields(value, {"change_action_id", "submit_action_id"})
        elif kind == "stepper":
            value = optional_fields(value, {"value", "step", "min", "max", "disabled"}, {"action_id"}, "stepper value")
            numbers = (value["value"], value["step"], value["min"], value["max"])
            if any(isinstance(number, bool) or not isinstance(number, (int, float)) or not math.isfinite(number) for number in numbers):
                raise ValueError("stepper values must be finite numbers")
            if value["step"] <= 0 or value["min"] > value["max"] or not value["min"] <= value["value"] <= value["max"]:
                raise ValueError("stepper value must respect its bounds and positive step")
            if type(value["disabled"]) is not bool:
                raise ValueError("stepper disabled must be a boolean")
            action_fields(value, {"action_id"})
        elif kind == "accordion":
            value = require_mapping(value, {"header", "expanded"}, "accordion value")
            if not isinstance(value["header"], str) or not 1 <= len(value["header"]) <= 256 or type(value["expanded"]) is not bool:
                raise ValueError("accordion value is invalid")
        elif kind == "pagination":
            value = optional_fields(value, {"page", "total_pages"}, {"action_id"}, "pagination value")
            for field in ("page", "total_pages"):
                if type(value[field]) is not int:
                    raise ValueError("pagination page and total_pages must be integers")
            if value["total_pages"] < 1 or not 1 <= value["page"] <= value["total_pages"]:
                raise ValueError("pagination page must be within 1..=total_pages")
            action_fields(value, {"action_id"})
        elif kind == "badge":
            value = optional_fields(value, {"text"}, {"tone"}, "badge value")
            if not isinstance(value["text"], str) or not 1 <= len(value["text"]) <= 128:
                raise ValueError("badge text must contain 1–128 characters")
            if "tone" in value and value["tone"] not in ("neutral", "primary", "destructive"):
                raise ValueError("badge tone is invalid")
        elif kind == "timeline":
            value = optional_fields(
                value,
                {"playhead", "duration", "height"},
                {
                    "ruler_height",
                    "header_indent",
                    "axis",
                    "zoom",
                    "offset",
                    "markers",
                    "loop_region",
                    "selection",
                    "disabled",
                    "action_id",
                },
                "timeline value",
            )
            for number in (value["playhead"], value["duration"]):
                if isinstance(number, bool) or not isinstance(number, (int, float)) or not math.isfinite(number) or number < 0:
                    raise ValueError("timeline playhead and duration must be non-negative finite numbers")
            if value["duration"] < value["playhead"]:
                raise ValueError("timeline playhead must stay within 0..=duration")
            safe_dimension(value["height"], "timeline height", 32, 4096)
            if "ruler_height" in value:
                safe_dimension(value["ruler_height"], "timeline ruler height", 16, 96)
            if "header_indent" in value:
                safe_dimension(value["header_indent"], "timeline header indent", 0, 2048)
            if "axis" in value:
                axis = value["axis"]
                if not isinstance(axis, dict) or "type" not in axis:
                    raise ValueError("timeline axis must be a tagged object")
                axis_type = axis["type"]
                if axis_type == "Seconds":
                    if set(axis) != {"type"}:
                        raise ValueError("timeline Seconds axis carries no fields")
                elif axis_type == "Beats":
                    if set(axis) != {"type", "bpm", "numerator", "denominator"}:
                        raise ValueError("timeline Beats axis must contain exactly type, bpm, numerator, and denominator")
                    bpm = axis["bpm"]
                    if isinstance(bpm, bool) or not isinstance(bpm, (int, float)) or not math.isfinite(bpm) or bpm < 1:
                        raise ValueError("timeline axis bpm must be a finite number >= 1")
                    safe_dimension(axis["numerator"], "timeline axis numerator", 1, 64)
                    safe_dimension(axis["denominator"], "timeline axis denominator", 1, 64)
                elif axis_type == "BeatsDomain":
                    if set(axis) != {"type", "numerator", "denominator"}:
                        raise ValueError("timeline BeatsDomain axis must contain exactly type, numerator, and denominator")
                    safe_dimension(axis["numerator"], "timeline axis numerator", 1, 64)
                    safe_dimension(axis["denominator"], "timeline axis denominator", 1, 64)
                else:
                    raise ValueError("timeline axis type must be Seconds, Beats, or BeatsDomain")
            if "zoom" in value:
                zoom = value["zoom"]
                if isinstance(zoom, bool) or not isinstance(zoom, (int, float)) or not math.isfinite(zoom) or not 0.1 <= zoom <= 20000:
                    raise ValueError("timeline zoom must be within 0.1..=20000 px per axis unit")
            if "offset" in value:
                offset = value["offset"]
                if isinstance(offset, bool) or not isinstance(offset, (int, float)) or not math.isfinite(offset) or offset < 0:
                    raise ValueError("timeline offset must be a non-negative finite number")
            if "markers" in value:
                markers = value["markers"]
                if not isinstance(markers, list) or len(markers) > 1024:
                    raise ValueError("timeline markers must be a list of at most 1024 entries")
                for marker in markers:
                    if not isinstance(marker, dict) or set(marker) != {"time", "label"}:
                        raise ValueError("each timeline marker must contain exactly time and label")
                    if isinstance(marker["time"], bool) or not isinstance(marker["time"], (int, float)) or not math.isfinite(marker["time"]) or marker["time"] < 0:
                        raise ValueError("timeline marker time must be a non-negative finite number")
                    if not isinstance(marker["label"], str) or not 1 <= len(marker["label"]) <= 256:
                        raise ValueError("timeline marker label must contain 1–256 characters")
            for region in ("loop_region", "selection"):
                if region in value:
                    bounds = value[region]
                    if not isinstance(bounds, list) or len(bounds) != 2:
                        raise ValueError(f"timeline {region} must be a two-element array")
                    for bound in bounds:
                        if isinstance(bound, bool) or not isinstance(bound, (int, float)) or not math.isfinite(bound) or bound < 0:
                            raise ValueError(f"timeline {region} bounds must be non-negative finite numbers")
                    if bounds[1] > value["duration"]:
                        raise ValueError(f"timeline {region} must stay within 0..=duration")
            if "disabled" in value and type(value["disabled"]) is not bool:
                raise ValueError("timeline disabled must be a boolean")
            action_fields(value, {"action_id"})
        elif kind == "command_palette":
            value = optional_fields(value, {"commands"}, {"action_id", "placeholder"}, "command palette value")
            commands = value["commands"]
            if not isinstance(commands, list) or not 1 <= len(commands) <= 1024:
                raise ValueError("command palette commands must be a list of 1–1024 entries")
            ids = set()
            for command in commands:
                if not isinstance(command, dict) or not {"id", "label"}.issubset(command) or not set(command) <= {"id", "label", "hint"}:
                    raise ValueError("each command palette entry must contain id, label, and an optional hint")
                if not isinstance(command["id"], str) or not 1 <= len(command["id"]) <= 256:
                    raise ValueError("command palette IDs must contain 1–256 characters")
                if not isinstance(command["label"], str) or not 1 <= len(command["label"]) <= 1024:
                    raise ValueError("command palette labels must contain 1–1024 characters")
                if "hint" in command and (not isinstance(command["hint"], str) or not 1 <= len(command["hint"]) <= 256):
                    raise ValueError("command palette hints must contain 1–256 characters")
                if command["id"] in ids:
                    raise ValueError(f"command palette has a duplicate command ID {command['id']!r}")
                ids.add(command["id"])
            if "placeholder" in value and (not isinstance(value["placeholder"], str) or not 1 <= len(value["placeholder"]) <= 256):
                raise ValueError("command palette placeholder must contain 1–256 characters")
            action_fields(value, {"action_id"})
        elif kind == "gradient_picker":
            value = optional_fields(value, {"angle", "stops"}, {"action_id"}, "gradient picker value")
            safe_dimension(value["angle"], "gradient angle", 0, 359)
            stops = value["stops"]
            if not isinstance(stops, list) or not 2 <= len(stops) <= 32:
                raise ValueError("gradient picker stops must be a list of 2–32 entries")
            previous = -1.0
            for stop in stops:
                if not isinstance(stop, dict) or set(stop) != {"position", "color"}:
                    raise ValueError("each gradient stop must contain exactly position and color")
                if isinstance(stop["position"], bool) or not isinstance(stop["position"], (int, float)) or not math.isfinite(stop["position"]) or not 0 <= stop["position"] <= 100:
                    raise ValueError("gradient stop position must be within 0..=100 percent")
                if stop["position"] < previous:
                    raise ValueError("gradient stops must be sorted by position")
                previous = stop["position"]
                color = stop["color"]
                if not isinstance(color, str) or not re.fullmatch(r"#[0-9a-fA-F]{6}([0-9a-fA-F]{2})?", color):
                    raise ValueError("gradient stop colors must be #RRGGBB or #RRGGBBAA")
            action_fields(value, {"action_id"})
        elif kind == "curve_editor":
            value = optional_fields(value, {"points"}, {"action_id"}, "curve editor value")
            points = value["points"]
            if not isinstance(points, list) or not 2 <= len(points) <= 128:
                raise ValueError("curve editor points must be a list of 2–128 entries")
            for point in points:
                if not isinstance(point, dict) or set(point) != {"x", "y"}:
                    raise ValueError("each curve point must contain exactly x and y")
                for axis in ("x", "y"):
                    v = point[axis]
                    if isinstance(v, bool) or not isinstance(v, (int, float)) or not math.isfinite(v) or not 0 <= v <= 1:
                        raise ValueError("curve point coordinates must be within 0..=1")
            if points[0]["x"] != 0 or points[-1]["x"] != 1:
                raise ValueError("curve editor endpoints must pin x = 0 and x = 1")
            action_fields(value, {"action_id"})
        elif kind == "diff":
            value = optional_fields(value, {"rows"}, {"mode"}, "diff value")
            if "mode" in value and value["mode"] not in ("split", "unified"):
                raise ValueError("diff mode must be split or unified")
            rows = value["rows"]
            if not isinstance(rows, list) or len(rows) > 20000:
                raise ValueError("diff rows must be a list of at most 20000 entries")
            for row in rows:
                if not isinstance(row, dict) or "type" not in row:
                    raise ValueError("each diff row must be a tagged object")
                row_type = row["type"]
                if row_type == "equal":
                    if set(row) != {"type", "old_number", "new_number", "text"}:
                        raise ValueError("diff equal rows must contain exactly type, old_number, new_number, and text")
                    safe_dimension(row["old_number"], "diff old_number", 1, 4_294_967_295)
                    safe_dimension(row["new_number"], "diff new_number", 1, 4_294_967_295)
                    if not isinstance(row["text"], str):
                        raise ValueError("diff equal row text must be a string")
                elif row_type in ("insert", "delete"):
                    number_key = "new_number" if row_type == "insert" else "old_number"
                    if set(row) != {"type", number_key, "line"}:
                        raise ValueError(f"diff {row_type} rows must contain exactly type, {number_key}, and line")
                    safe_dimension(row[number_key], f"diff {number_key}", 1, 4_294_967_295)
                    line = row["line"]
                    if not isinstance(line, dict) or not {"text"}.issubset(line) or not set(line) <= {"text", "highlights"}:
                        raise ValueError(f"diff {row_type} line must contain text and optional highlights")
                    if not isinstance(line["text"], str):
                        raise ValueError(f"diff {row_type} line text must be a string")
                    if "highlights" in line:
                        highlights = line["highlights"]
                        if not isinstance(highlights, list):
                            raise ValueError(f"diff {row_type} highlights must be a list of [start, len] pairs")
                        for span in highlights:
                            if not isinstance(span, list) or len(span) != 2 or any(type(v) is not int for v in span):
                                raise ValueError(f"diff {row_type} highlight spans must be [start, len] integer pairs")
                            safe_dimension(span[0], f"diff {row_type} highlight start", 0, 4_294_967_295)
                            safe_dimension(span[1], f"diff {row_type} highlight len", 1, 4_294_967_295)
                else:
                    raise ValueError("diff row type must be equal, insert, or delete")
        elif kind == "font_picker":
            value = optional_fields(value, {"selected"}, {"action_id"}, "font picker value")
            if not isinstance(value["selected"], str) or not 0 <= len(value["selected"]) <= 256:
                raise ValueError("font picker selected family must contain 0–256 characters")
            action_fields(value, {"action_id"})

    def lower(node: Any, expected_path: tuple[tuple[str, Any], ...]) -> None:
        if not isinstance(node, dict) or set(node) != {"id", "identity", "kind", "children"}:
            raise ValueError("each node must contain exactly id, identity, kind, and children")
        node_id = node["id"]
        if type(node_id) is not int or not 0 <= node_id <= 9_007_199_254_740_991:
            raise ValueError("node ID must be a safe non-negative integer")
        if node_id in ids:
            raise ValueError(f"duplicate node ID {node_id}")
        ids.add(node_id)

        identity = require_mapping(node["identity"], {"segments"}, "identity")
        segments = identity["segments"]
        if not isinstance(segments, list):
            raise ValueError("identity segments must be an array")
        path: list[tuple[str, Any]] = []
        for segment in segments:
            segment = require_mapping(segment, {"kind", "value"}, "path segment")
            kind, value = segment["kind"], segment["value"]
            if kind == "slot" and type(value) is int and 0 <= value <= 4_294_967_295:
                path.append((kind, value))
            elif kind == "key":
                key = require_mapping(value, {"type", "value"}, "stable key")
                if key["type"] == "string" and isinstance(key["value"], str):
                    path.append((kind, ("string", key["value"])))
                elif key["type"] == "integer" and type(key["value"]) is int and abs(key["value"]) <= 9_007_199_254_740_991:
                    path.append((kind, ("integer", key["value"])))
                elif key["type"] == "unsigned" and type(key["value"]) is int and 0 <= key["value"] <= 9_007_199_254_740_991:
                    path.append((kind, ("unsigned", key["value"])))
                else:
                    raise ValueError("stable key must be a safe string or integer")
            elif kind == "branch" and value in ("then", "else"):
                path.append((kind, value))
            else:
                raise ValueError("invalid structural path segment")
        path_tuple = tuple(path)
        if path_tuple != expected_path:
            raise ValueError(f"node {node_id} has an identity path inconsistent with its parent")
        if path_tuple in paths:
            raise ValueError("duplicate structural identity")
        paths.add(path_tuple)

        kind_obj = node["kind"]
        if not isinstance(kind_obj, dict) or set(kind_obj) not in ({"type"}, {"type", "value"}):
            raise ValueError("kind must contain a type and optional value")
        kind, value = kind_obj["type"], kind_obj.get("value")
        if not isinstance(kind, str):
            raise ValueError("kind type must be a string")
        if kind not in containers | single_child | leaves | {"stack", "conditional"}:
            raise ValueError(f"unsupported view kind: {kind}")
        validate_kind_value(kind, value, "value" in kind_obj)
        children = node["children"]
        if not isinstance(children, list):
            raise ValueError("children must be an array")
        if kind == "virtual_list" and value["start_index"] + len(children) > value["total_count"]:
            raise ValueError("virtual list child range exceeds its total count")
        if kind in leaves and children:
            raise ValueError(f"leaf node {node_id} cannot have children")
        if kind in single_child and len(children) != 1:
            raise ValueError(f"single-child container {node_id} must have exactly one child")
        if kind == "conditional":
            if len(children) > 1:
                raise ValueError("invalid conditional branch")
        if kind == "animated_visibility" and len(children) != 1:
            raise ValueError("animated_visibility requires exactly one child")
        if kind == "gesture_surface" and len(children) != 1:
            raise ValueError("gesture_surface requires exactly one child")
        if kind == "backdrop_blur" and len(children) != 1:
            raise ValueError("backdrop_blur requires exactly one child")
        if kind == "overlay" and len(children) != 2:
            raise ValueError("overlay requires exactly a base and foreground child")
        if kind == "z_stack" and not children:
            raise ValueError("ZStack requires at least one child")
        if kind == "keep_alive":
            if len(children) < 1:
                raise ValueError("keep_alive requires at least one child")
            if type(value["selected"]) is not int or not 0 <= value["selected"] < len(children):
                raise ValueError("keep_alive selected must be an in-range index")
        if kind in containers and value is not None and kind not in {"scroll_view", "grid", "virtual_list", "overlay", "keep_alive", "animated_visibility"}:
            raise ValueError(f"{kind} does not take a value")
        if kind == "text_area":
            require_mapping(value, {"value", "placeholder", "height", "change_action_id", "submit_action_id"} - {"change_action_id", "submit_action_id"} | (set(value) & {"change_action_id", "submit_action_id"}), "text area value")
            if type(value["height"]) is not int or not 48 <= value["height"] <= 4096:
                raise ValueError("text area height must be between 48 and 4096")
        if kind == "text" or kind == "title" or kind == "caption":
            if not isinstance(value, str):
                raise ValueError(f"{kind} value must be a string")
        if kind == "button":
            if not isinstance(value, dict) or not {"label", "tone", "size", "disabled"}.issubset(value):
                raise ValueError("button value is malformed")
            if value["tone"] not in ("primary", "secondary", "destructive") or value["size"] not in ("small", "regular", "large") or type(value["disabled"]) is not bool:
                raise ValueError("button value is outside the supported range")
            if "action_value" in value and (not isinstance(value["action_value"], str) or not isinstance(value.get("action_id"), str)):
                raise ValueError("button action_value requires a string value and action_id")

        for index, child in enumerate(children):
            if kind in {"for_each", "virtual_list"}:
                child_identity = child.get("identity", {}) if isinstance(child, dict) else {}
                child_segments = child_identity.get("segments", []) if isinstance(child_identity, dict) else []
                last = child_segments[-1] if child_segments else {}
                if not isinstance(last, dict) or last.get("kind") != "key":
                    raise ValueError("ForEach children must use stable key path segments")
                key = last.get("value")
                if not isinstance(key, dict):
                    raise ValueError("ForEach key must be a typed stable key")
                key_type, key_value = key.get("type"), key.get("value")
                if key_type == "string" and isinstance(key_value, str):
                    key_segment = ("key", ("string", key_value))
                elif key_type == "integer" and type(key_value) is int and abs(key_value) <= 9_007_199_254_740_991:
                    key_segment = ("key", ("integer", key_value))
                elif key_type == "unsigned" and type(key_value) is int and 0 <= key_value <= 9_007_199_254_740_991:
                    key_segment = ("key", ("unsigned", key_value))
                else:
                    raise ValueError("ForEach key must be a safe string or integer")
                child_path = path_tuple + (key_segment,)
            elif kind == "conditional":
                child_path = path_tuple + (("branch", value["branch"]),)
            else:
                child_path = path_tuple + (("slot", index),)
            lower(child, child_path)

    lower(tree["root"], ())


def theme_update(theme: str) -> str:
    """Serialize a host-level semantic appearance update as one JSONL record."""
    if theme not in ("light", "dark"):
        raise ValueError("theme must be 'light' or 'dark'")
    return json.dumps(
        {"type": "set_theme", "theme": theme}, separators=(",", ":")
    )


def asset_response(asset_id: str, revision: int, mime: str, data: bytes) -> dict[str, Any]:
    """Build a bounded v3 JSON host response for immutable image bytes."""
    _validate_asset_identity(asset_id, revision)
    if mime not in ("image/png", "image/jpeg", "image/webp", "image/gif", "image/svg+xml"):
        raise ValueError("unsupported asset MIME type")
    if not isinstance(data, bytes) or not 1 <= len(data) <= 4 * 1024 * 1024:
        raise ValueError("asset data must contain 1–4 MiB of bytes")
    if mime == "image/svg+xml":
        data.decode("utf-8")
    return {
        "type": "asset_response", "asset_id": asset_id, "revision": revision,
        "mime": mime, "data": base64.b64encode(data).decode("ascii"),
    }


def asset_error_response(asset_id: str, revision: int, message: str) -> dict[str, Any]:
    """Build a recoverable v3 response for a missing or unreadable asset."""
    _validate_asset_identity(asset_id, revision)
    if not isinstance(message, str) or not message:
        raise ValueError("message must not be empty")
    return {"type": "asset_response", "asset_id": asset_id,
            "revision": revision, "error": message[:1024]}


def _validate_asset_identity(asset_id: str, revision: int) -> None:
    if not isinstance(asset_id, str) or not asset_id or len(asset_id) > 1024:
        raise ValueError("asset_id must contain 1–1024 characters")
    if type(revision) is not int or not 0 <= revision <= 9_007_199_254_740_991:
        raise ValueError("revision must be a safe non-negative integer")


def validate_asset_response(record: dict[str, Any]) -> None:
    """Validate one host-to-runtime asset response against protocol v3."""
    if not isinstance(record, dict) or record.get("type") != "asset_response":
        raise HostProtocolError("expected an asset_response record")
    asset_id, revision = record.get("asset_id"), record.get("revision")
    try:
        _validate_asset_identity(asset_id, revision)
    except (TypeError, ValueError) as error:
        raise HostProtocolError(str(error)) from error
    if "error" in record:
        if set(record) != {"type", "asset_id", "revision", "error"}:
            raise HostProtocolError("asset error response has unexpected fields")
        if not isinstance(record["error"], str) or not 1 <= len(record["error"]) <= 1024:
            raise HostProtocolError("asset error must contain 1–1024 characters")
        return
    if set(record) != {"type", "asset_id", "revision", "mime", "data"}:
        raise HostProtocolError("asset data response has unexpected fields")
    mime, encoded = record["mime"], record["data"]
    if mime not in ("image/png", "image/jpeg", "image/webp", "image/gif", "image/svg+xml"):
        raise HostProtocolError("unsupported asset MIME type")
    if not isinstance(encoded, str) or len(encoded) > 5_592_408:
        raise HostProtocolError("asset base64 payload exceeds the protocol limit")
    try:
        decoded = base64.b64decode(encoded, validate=True)
    except (ValueError, binascii.Error) as error:
        raise HostProtocolError("asset payload is not valid base64") from error
    if not 1 <= len(decoded) <= 4 * 1024 * 1024:
        raise HostProtocolError("decoded asset must contain 1–4 MiB of bytes")
    if mime == "image/svg+xml":
        try:
            decoded.decode("utf-8")
        except UnicodeDecodeError as error:
            raise HostProtocolError("SVG asset data must be UTF-8") from error


def validate_ready(record: dict[str, Any]) -> None:
    """Check that a ready record matches this frontend's protocol and schema."""
    if not isinstance(record, dict):
        raise HostProtocolError("ready record must be an object")
    if record.get("type") != "ready":
        raise HostProtocolError("expected an Ame UI ready record")
    if record.get("protocol_version") != HOST_PROTOCOL_VERSION:
        raise HostProtocolError("unsupported Ame UI host protocol version")
    if record.get("tree_version") != TREE_VERSION:
        raise HostProtocolError("unsupported Ame UI tree version")


def parse_action(record: dict[str, Any]) -> Action | None:
    """Parse a named action and preserve its JSON value type."""
    if not isinstance(record, dict):
        raise HostProtocolError("host event must be an object")
    if record.get("type") != "action_invoked":
        return None
    data = record.get("data")
    if not isinstance(data, dict):
        raise HostProtocolError("action event data must be an object")
    target = data.get("target")
    if type(target) is not int or not 0 <= target <= 9_007_199_254_740_991:
        raise HostProtocolError("action target must be a safe non-negative integer")
    action_id = data.get("action_id")
    if not isinstance(action_id, str) or not action_id:
        raise HostProtocolError("action_id must be a non-empty string")
    if "value" not in data:
        value = None
    else:
        value = data["value"]
        if not isinstance(value, (str, bool)):
            if type(value) is int and abs(value) <= 9_007_199_254_740_991:
                pass
            elif type(value) is float and math.isfinite(value):
                pass
            elif (
                isinstance(value, dict)
                and set(value) == {"payload", "position"}
                and isinstance(value["payload"], str)
                and value["position"] in ("before", "inside", "after")
            ):
                pass
            else:
                raise HostProtocolError(
                    "action value must be a string, boolean, safe finite number, or drop payload"
                )
    return Action(target=target, action_id=action_id, value=value)


__all__ = [
    "TREE_VERSION",
    "HOST_PROTOCOL_VERSION",
    "Action",
    "asset_response",
    "asset_error_response",
    "validate_asset_response",
    "asset_image",
    "HostProtocolError",
    "View",
    "aligned",
    "build_tree",
    "button",
    "caption",
    "card",
    "center",
    "checkbox",
    "context_menu",
    "dumps",
    "dump_tree",
    "frame",
    "for_each",
    "grid",
    "grid_span",
    "hstack",
    "image",
    "keyed",
    "layout_limits",
    "max_width",
    "overlay",
    "padding",
    "parse_action",
    "progress_bar",
    "positioned",
    "scroll_view",
    "slider",
    "spacer",
    "stack",
    "svg",
    "text",
    "text_area",
    "text_field",
    "text_sized",
    "theme_update",
    "title",
    "virtual_list",
    "view",
    "validate_ready",
    "validate_tree",
    "vstack",
    "z_stack",
]

# Imported last to keep the pure tree builders independent from subprocess
# management while still exposing the host client from the package root.
from .host import JsonHost

__all__.append("JsonHost")
