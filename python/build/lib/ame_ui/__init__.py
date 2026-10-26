"""Small Python frontend for Ame UI's language-neutral view tree.

The package intentionally uses only the Python standard library. Its builders
assign ephemeral routing IDs and structural slot identities when ``build_tree``
serializes the immutable description.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any, Iterable

import json


TREE_VERSION = 19
HOST_PROTOCOL_VERSION = 2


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
    value: str | bool | None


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


def center(*children: View) -> View:
    return view("center", children=children)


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
    if role not in ("body", "title", "caption"):
        raise ValueError("role must be 'body', 'title', or 'caption'")
    return view("text_sized", {"text": value, "size": size, "role": role})


def button(
    label: str,
    action_id: str | None = None,
    *,
    tone: str = "secondary",
    size: str = "regular",
    disabled: bool = False,
) -> View:
    _string(label, "label")
    _action_id(action_id)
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
    return view("button", value)


def checkbox(
    label: str,
    checked: bool,
    action_id: str | None = None,
    *,
    disabled: bool = False,
) -> View:
    _string(label, "label")
    _action_id(action_id)
    if not isinstance(checked, bool) or not isinstance(disabled, bool):
        raise TypeError("checked and disabled must be booleans")
    value: dict[str, Any] = {
        "label": label,
        "checked": checked,
        "disabled": disabled,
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
        if parent_kind == "for_each":
            if node.key is None:
                raise ValueError("every direct ForEach child needs a stable key")
            key_type = "string" if isinstance(node.key, str) else "integer"
            node_segments = segments + (("key", (key_type, node.key)),)
        else:
            if node.key is not None:
                raise ValueError("stable keys can only be used by direct ForEach children")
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
                    if node.kind == "for_each"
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
    containers = {"v_stack", "h_stack", "center", "card", "scroll_view", "for_each"}
    single_child = {"frame", "aligned", "max_width", "layout_limits", "padding"}
    leaves = {
        "spacer", "text", "title", "caption", "text_sized", "progress_bar",
        "svg", "image", "button", "checkbox", "text_field", "text_area",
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
        no_value = {"v_stack", "h_stack", "center", "card", "spacer", "for_each"}
        if kind in no_value:
            if has_value:
                raise ValueError(f"{kind} does not take a value")
        elif kind in {"text", "title", "caption"}:
            if not isinstance(value, str):
                raise ValueError(f"{kind} value must be a string")
        elif kind == "stack":
            value = require_mapping(value, {"axis", "spacing"}, "stack value")
            if value["axis"] not in ("vertical", "horizontal"):
                raise ValueError("stack axis is invalid")
            safe_dimension(value["spacing"], "stack spacing")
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
            if not isinstance(value["text"], str) or value["role"] not in ("body", "title", "caption"):
                raise ValueError("sized text value is invalid")
            safe_dimension(value["size"], "text size", 1, 512)
        elif kind == "progress_bar":
            value = require_mapping(value, {"value"}, "progress value")
            safe_dimension(value["value"], "progress value", 0, 100)
        elif kind in {"svg", "image"}:
            value = require_mapping(value, {"source", "width", "height", "fit"}, f"{kind} value")
            if not isinstance(value["source"], str):
                raise ValueError(f"{kind} source must be a string")
            safe_dimension(value["width"], f"{kind} width", 1, 4096)
            safe_dimension(value["height"], f"{kind} height", 1, 4096)
            if value["fit"] not in ("contain", "cover", "fill"):
                raise ValueError(f"{kind} fit must be contain, cover, or fill")
        elif kind == "button":
            value = optional_fields(value, {"label", "tone", "size", "disabled"}, {"action_id"}, "button value")
            if not isinstance(value["label"], str) or value["tone"] not in ("primary", "secondary", "destructive") or value["size"] not in ("small", "regular", "large") or type(value["disabled"]) is not bool:
                raise ValueError("button value is outside the supported range")
            action_fields(value, {"action_id"})
        elif kind == "checkbox":
            value = optional_fields(value, {"label", "checked", "disabled"}, {"action_id"}, "checkbox value")
            if not isinstance(value["label"], str) or type(value["checked"]) is not bool or type(value["disabled"]) is not bool:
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
        if kind in leaves and children:
            raise ValueError(f"leaf node {node_id} cannot have children")
        if kind in single_child and len(children) != 1:
            raise ValueError(f"single-child container {node_id} must have exactly one child")
        if kind == "conditional":
            if len(children) > 1:
                raise ValueError("invalid conditional branch")
        if kind in containers and value is not None and kind != "scroll_view":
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

        for index, child in enumerate(children):
            if kind == "for_each":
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
        if not isinstance(value, str) and not isinstance(value, bool):
            raise HostProtocolError("action value must be a string or boolean")
    return Action(target=target, action_id=action_id, value=value)


__all__ = [
    "TREE_VERSION",
    "HOST_PROTOCOL_VERSION",
    "Action",
    "HostProtocolError",
    "View",
    "aligned",
    "build_tree",
    "button",
    "caption",
    "card",
    "center",
    "checkbox",
    "dumps",
    "dump_tree",
    "frame",
    "for_each",
    "hstack",
    "image",
    "keyed",
    "layout_limits",
    "max_width",
    "padding",
    "parse_action",
    "progress_bar",
    "scroll_view",
    "spacer",
    "stack",
    "svg",
    "text",
    "text_area",
    "text_field",
    "text_sized",
    "theme_update",
    "title",
    "view",
    "validate_ready",
    "validate_tree",
    "vstack",
]

# Imported last to keep the pure tree builders independent from subprocess
# management while still exposing the host client from the package root.
from .host import JsonHost

__all__.append("JsonHost")
