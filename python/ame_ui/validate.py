"""View-tree validation for the Python frontend.

Extracted from ``__init__.py`` to keep every source file at or below 800 lines.
"""

from __future__ import annotations

import math
import re
from typing import Any

from . import TREE_VERSION


def _string(value: Any, name: str) -> None:
    if not isinstance(value, str):
        raise TypeError(f"{name} must be a string")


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
        no_value = {"v_stack", "h_stack", "center", "card", "spacer", "for_each", "z_stack", "animated_visibility"}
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
            value = optional_fields(
                value,
                {"value", "min", "max", "disabled"},
                {"action_id", "track_color", "active_color", "thumb_color", "track_thickness", "height"},
                "slider value",
            )
            numbers = (value["value"], value["min"], value["max"])
            if any(isinstance(number, bool) or not isinstance(number, (int, float)) or not math.isfinite(number) for number in numbers):
                raise ValueError("slider values and bounds must be finite numbers")
            if value["min"] >= value["max"] or not math.isfinite(value["max"] - value["min"]) or not value["min"] <= value["value"] <= value["max"]:
                raise ValueError("slider value must be within an increasing range")
            if type(value["disabled"]) is not bool:
                raise ValueError("slider disabled must be a boolean")
            for color_key in ("track_color", "active_color", "thumb_color"):
                if color_key in value:
                    color = value[color_key]
                    if not isinstance(color, str) or not re.fullmatch(r"#[0-9a-fA-F]{6}", color):
                        raise ValueError(f"slider {color_key} must be #RRGGBB")
            for dim_key, low, high in (("track_thickness", 2, 24), ("height", 16, 96)):
                if dim_key in value:
                    dim = value[dim_key]
                    if isinstance(dim, bool) or not isinstance(dim, (int, float)) or not math.isfinite(dim) or not low <= dim <= high:
                        raise ValueError(f"slider {dim_key} must be within {low}..={high}")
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
            optional = {"change_action_id", "submit_action_id"}
            if kind == "text_field":
                optional |= {"debounce_ms", "invalid"}
            value = optional_fields(value, required, optional, f"{kind} value")
            if not isinstance(value["value"], str) or not isinstance(value["placeholder"], str):
                raise ValueError(f"{kind} text fields must be strings")
            if kind == "text_field":
                if "debounce_ms" in value and value["debounce_ms"] is not None:
                    safe_dimension(value["debounce_ms"], "text_field debounce_ms", 0, 5000)
                if "invalid" in value and type(value["invalid"]) is not bool:
                    raise ValueError("text_field invalid must be a boolean")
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
                    "interaction_actions",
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
                    if bounds[0] > bounds[1]:
                        raise ValueError(f"timeline {region} start must not exceed end")
                    if bounds[1] > value["duration"]:
                        raise ValueError(f"timeline {region} must stay within 0..=duration")
            if "disabled" in value and type(value["disabled"]) is not bool:
                raise ValueError("timeline disabled must be a boolean")
            if "interaction_actions" in value:
                actions = optional_fields(
                    value["interaction_actions"],
                    set(),
                    {"scrub", "navigate", "marker_add", "marker_move", "marker_delete", "loop_change", "selection_change"},
                    "timeline interaction actions",
                )
                if any(not isinstance(action, str) or not action for action in actions.values()):
                    raise ValueError("timeline interaction action IDs must be non-empty strings")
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
            previous_x = None
            for point in points:
                if not isinstance(point, dict) or set(point) != {"x", "y"}:
                    raise ValueError("each curve point must contain exactly x and y")
                for axis in ("x", "y"):
                    v = point[axis]
                    if isinstance(v, bool) or not isinstance(v, (int, float)) or not math.isfinite(v) or not 0 <= v <= 1:
                        raise ValueError("curve point coordinates must be within 0..=1")
                if previous_x is not None and point["x"] < previous_x:
                    raise ValueError("curve editor points must be ordered by x")
                previous_x = point["x"]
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

    def validate_accessibility(accessibility: Any) -> None:
        allowed_roles = {
            "group", "heading", "button", "checkbox", "radio_group", "radio_button",
            "text_field", "text_area", "slider", "select", "image", "status", "table",
            "row", "cell", "column_header", "tree", "tree_item",
        }
        allowed_live = {"off", "polite", "assertive"}
        optional = {
            "role", "name", "description", "live", "reading_order", "fallback_name",
            "custom_actions", "expanded", "selected", "level", "row_index",
            "column_index", "row_count", "column_count",
        }
        meta = optional_fields(accessibility, set(), optional, "node accessibility")
        if not any(key in meta for key in optional):
            raise ValueError("node accessibility requires at least one property")
        if "role" in meta and meta["role"] not in allowed_roles:
            raise ValueError("node accessibility role is invalid")
        for text_key in ("name", "description", "fallback_name"):
            if text_key in meta and (
                not isinstance(meta[text_key], str)
                or not meta[text_key].strip()
                or len(meta[text_key]) > 4096
            ):
                raise ValueError(f"node accessibility {text_key} must contain 1–4096 characters")
        if "live" in meta and meta["live"] not in allowed_live:
            raise ValueError("node accessibility live is invalid")
        for int_key in (
            "reading_order", "level", "row_index", "column_index", "row_count", "column_count",
        ):
            if int_key in meta:
                safe_dimension(meta[int_key], f"node accessibility {int_key}", 0, 4_294_967_295)
        for bool_key in ("expanded", "selected"):
            if bool_key in meta and type(meta[bool_key]) is not bool:
                raise ValueError(f"node accessibility {bool_key} must be a boolean")
        if "custom_actions" in meta:
            actions = meta["custom_actions"]
            if not isinstance(actions, list):
                raise ValueError("node accessibility custom_actions must be an array")
            for action in actions:
                action = require_mapping(action, {"name", "action_id"}, "node accessibility custom action")
                for field in ("name", "action_id"):
                    if not isinstance(action[field], str) or not action[field]:
                        raise ValueError(f"node accessibility custom action {field} must be a non-empty string")

    def lower(node: Any, expected_path: tuple[tuple[str, Any], ...]) -> None:
        node_required = {"id", "identity", "kind", "children"}
        if not isinstance(node, dict) or not node_required.issubset(node) or not set(node).issubset(node_required | {"accessibility"}):
            raise ValueError("each node must contain id, identity, kind, children, and optional accessibility")
        if "accessibility" in node:
            validate_accessibility(node["accessibility"])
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
        if kind in containers and value is not None and kind not in {"scroll_view", "grid", "virtual_list", "overlay", "keep_alive", "animated_visibility", "gesture_surface", "backdrop_blur"}:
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
