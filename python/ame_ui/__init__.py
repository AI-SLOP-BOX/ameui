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


TREE_VERSION = 80
HOST_PROTOCOL_VERSION = 10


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


def slider(
    value: float,
    minimum: float,
    maximum: float,
    *,
    disabled: bool = False,
    action_id: str | None = None,
    track_color: str | None = None,
    active_color: str | None = None,
    thumb_color: str | None = None,
    track_thickness: float | None = None,
    height: float | None = None,
) -> View:
    """Create a controlled floating-point slider with optional v80 style overrides."""
    for name, number in (("value", value), ("minimum", minimum), ("maximum", maximum)):
        if isinstance(number, bool) or not isinstance(number, (int, float)) or not math.isfinite(number):
            raise ValueError(f"slider {name} must be a finite number")
    if minimum >= maximum or not math.isfinite(maximum - minimum) or not minimum <= value <= maximum:
        raise ValueError("slider value must be within an increasing finite range")
    if type(disabled) is not bool:
        raise TypeError("disabled must be a boolean")
    result: dict[str, Any] = {"value": float(value), "min": float(minimum), "max": float(maximum), "disabled": disabled}
    if action_id is not None:
        _string(action_id, "action_id")
        result["action_id"] = action_id
    for color_name, color_val in (
        ("track_color", track_color),
        ("active_color", active_color),
        ("thumb_color", thumb_color),
    ):
        if color_val is not None:
            _string(color_val, color_name)
            result[color_name] = color_val
    for dim_name, dim_val in (("track_thickness", track_thickness), ("height", height)):
        if dim_val is not None:
            if isinstance(dim_val, bool) or not isinstance(dim_val, (int, float)) or not math.isfinite(dim_val):
                raise ValueError(f"slider {dim_name} must be a finite number")
            result[dim_name] = float(dim_val)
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
    debounce_ms: int | None = None,
    invalid: bool | None = None,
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
    if debounce_ms is not None:
        _integer(debounce_ms, "debounce_ms", 0, 5000)
        data["debounce_ms"] = debounce_ms
    if invalid is not None:
        if type(invalid) is not bool:
            raise TypeError("invalid must be a boolean")
        data["invalid"] = invalid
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


from .validate import validate_tree

def theme_update(theme: str, accent: str | None = None) -> str:
    """Serialize a host-level semantic appearance update as one JSONL record.

    Protocol v10 accepts an optional ``#RRGGBB`` accent: a host with its own
    brand palette can pin it without shipping a whole theme. The runtime
    derives the hover / pressed / selection ramp from it.
    """
    if theme not in ("light", "dark"):
        raise ValueError("theme must be 'light' or 'dark'")
    record: dict[str, Any] = {"type": "set_theme", "theme": theme}
    if accent is not None:
        if not isinstance(accent, str) or not re.fullmatch(r"#[0-9a-fA-F]{6}", accent):
            raise ValueError("accent must be '#RRGGBB'")
        record["accent"] = accent
    return json.dumps(record, separators=(",", ":"))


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
