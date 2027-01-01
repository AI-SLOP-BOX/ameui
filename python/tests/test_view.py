import json
import sys
import unittest
from pathlib import Path


sys.path.insert(0, str(Path(__file__).resolve().parents[1]))

from ame_ui import (  # noqa: E402
    HOST_PROTOCOL_VERSION,
    TREE_VERSION,
    HostProtocolError,
    asset_image,
    parse_action,
    aligned,
    build_tree,
    button,
    card,
    checkbox,
    center,
    dump_tree,
    frame,
    for_each,
    grid,
    hstack,
    keyed,
    image,
    layout_limits,
    max_width,
    padding,
    progress_bar,
    scroll_view,
    slider,
    spacer,
    stack,
    svg,
    text,
    text_area,
    text_field,
    text_sized,
    title,
    virtual_list,
    vstack,
    validate_ready,
    theme_update,
    view,
)


def flatten(node):
    yield node
    for child in node["children"]:
        yield from flatten(child)


class ViewBuilderTests(unittest.TestCase):
    def test_shared_tree_and_action_fixtures(self):
        fixture_root = Path(__file__).resolve().parents[2] / "tests" / "fixtures"
        tree_cases = json.loads((fixture_root / "view-tree-v80.json").read_text())[
            "cases"
        ]
        for case in tree_cases:
            with self.subTest(case=case["name"]):
                input_tree = case["input"]
                if case["valid"]:
                    self.assertEqual(json.loads(dump_tree(input_tree)), input_tree)
                else:
                    with self.assertRaises(ValueError):
                        dump_tree(case["input"])

        action_cases = json.loads((fixture_root / "actions-v2.json").read_text())[
            "cases"
        ]
        for case in action_cases:
            with self.subTest(case=case["name"]):
                if case["valid"]:
                    self.assertIsNotNone(parse_action(case["input"]))
                else:
                    with self.assertRaises(HostProtocolError):
                        parse_action(case["input"])

    def test_tree_assigns_preorder_ids_and_slot_paths(self):
        tree = build_tree(vstack(title("Title"), aligned("end", text("内容"))))
        nodes = list(flatten(tree["root"]))

        self.assertEqual(tree["version"], TREE_VERSION)
        self.assertEqual([node["id"] for node in nodes], [0, 1, 2, 3])
        self.assertEqual(
            [node["identity"]["segments"] for node in nodes],
            [
                [],
                [{"kind": "slot", "value": 0}],
                [{"kind": "slot", "value": 1}],
                [
                    {"kind": "slot", "value": 1},
                    {"kind": "slot", "value": 0},
                ],
            ],
        )

    def test_keyed_items_keep_identity_when_reordered(self):
        def make_tree(keys):
            return build_tree(
                vstack(
                    for_each(
                        *(keyed(text(key), key) for key in keys),
                    )
                )
            )

        before = make_tree(["alpha", "beta"])
        after = make_tree(["beta", "alpha"])
        before_items = {
            node["kind"]["value"]: node["identity"]["segments"]
            for node in before["root"]["children"][0]["children"]
        }
        after_items = {
            node["kind"]["value"]: node["identity"]["segments"]
            for node in after["root"]["children"][0]["children"]
        }

        self.assertEqual(before_items, after_items)
        self.assertEqual(
            before_items["alpha"],
            [
                {"kind": "slot", "value": 0},
                {
                    "kind": "key",
                    "value": {"type": "string", "value": "alpha"},
                },
            ],
        )

    def test_duplicate_for_each_keys_are_rejected(self):
        tree = vstack(for_each(keyed(text("first"), 8), keyed(text("second"), 8)))

        with self.assertRaisesRegex(ValueError, "duplicate structural identity"):
            build_tree(tree)

    def test_virtual_list_uses_stable_keys_and_shared_contract(self):
        before = build_tree(
            virtual_list(240, 48, 2, keyed(text("first"), 10), keyed(text("second"), 20))
        )
        after = build_tree(
            virtual_list(240, 48, 2, keyed(text("second"), 20), keyed(text("first"), 10))
        )
        before_rows = {row["kind"]["value"]: row["identity"] for row in before["root"]["children"]}
        after_rows = {row["kind"]["value"]: row["identity"] for row in after["root"]["children"]}
        self.assertEqual(before_rows, after_rows)
        self.assertEqual(before["root"]["kind"]["value"], {"height": 240, "row_height": 48, "overscan": 2, "total_count": 2, "start_index": 0})
        self.assertEqual(json.loads(dump_tree(before)), before)

    def test_virtual_list_requires_stable_unique_keys_and_valid_dimensions(self):
        with self.assertRaisesRegex(ValueError, "stable key"):
            build_tree(virtual_list(100, 40, 1, text("unkeyed")))
        with self.assertRaisesRegex(ValueError, "duplicate structural identity"):
            build_tree(virtual_list(100, 40, 1, keyed(text("one"), "x"), keyed(text("two"), "x")))
        with self.assertRaises(ValueError):
            virtual_list(100, 0, 1)

    def test_for_each_requires_keys_and_restricts_key_usage(self):
        with self.assertRaisesRegex(ValueError, "needs a stable key"):
            build_tree(vstack(for_each(text("unkeyed"))))
        with self.assertRaisesRegex(ValueError, "only be used"):
            build_tree(vstack(keyed(text("misplaced"), "key")))

    def test_stable_keys_reject_bool_and_unsafe_integers(self):
        with self.assertRaises(TypeError):
            keyed(text("bad"), True)
        with self.assertRaises(ValueError):
            keyed(text("bad"), 9_007_199_254_740_992)

    def test_controls_encode_the_current_v30_contract(self):
        tree = build_tree(
            vstack(
                button("Save", "save", tone="primary", disabled=True),
                checkbox("Enabled", True, "enabled.changed"),
                text_field("query", change_action_id="query.changed"),
                text_area("body", height=160, submit_action_id="body.submit"),
            )
        )
        kinds = [node["kind"] for node in tree["root"]["children"]]

        self.assertEqual(kinds[0]["value"]["action_id"], "save")
        self.assertTrue(kinds[0]["value"]["disabled"])
        self.assertIs(kinds[1]["value"]["checked"], True)
        self.assertEqual(kinds[2]["value"]["change_action_id"], "query.changed")
        self.assertEqual(kinds[3]["value"]["height"], 160)
        self.assertEqual(kinds[3]["value"]["submit_action_id"], "body.submit")
        self.assertEqual(json.loads(json.dumps(tree))["version"], TREE_VERSION)

    def test_all_public_node_families_pass_shared_tree_validation(self):
        tree = build_tree(
            vstack(
                hstack(text("row"), spacer()),
                stack("horizontal", 8, text("stack")),
                grid(2, 12, text("grid one"), text("grid two")),
                center(text("center")),
                card(text("card")),
                scroll_view(80, text("scroll")),
                frame(40, 20, text("frame")),
                max_width(320, text("max")),
                layout_limits(min_width=10, children=[text("limited")]),
                padding(text("padded"), top=2, right=3),
                for_each(keyed(text("keyed"), "stable")),
                view("conditional", {"branch": "then"}, [text("branch")]),
                text_sized("sized", 19, "title"),
                progress_bar(60),
                svg("<svg/>", 20, 20),
                image("asset-id", 30, 20),
                button("Save", "save"),
                checkbox("Enabled", True, "enabled.changed"),
                text_field("query", change_action_id="query.changed"),
                text_area("body", height=64, submit_action_id="body.submit"),
            )
        )
        self.assertEqual(json.loads(dump_tree(tree)), tree)

    def test_image_and_svg_fit_modes_are_shared_tree_values(self):
        for fit in ("contain", "cover", "fill"):
            with self.subTest(fit=fit):
                tree = build_tree(
                    vstack(
                        image("data:image/png;base64,AA==", 40, 24, fit=fit),
                        svg('<svg xmlns="http://www.w3.org/2000/svg"/>', 24, 40, fit=fit),
                    )
                )
                nodes = tree["root"]["children"]
                self.assertEqual(
                    [node["kind"]["value"]["fit"] for node in nodes], [fit, fit]
                )
                dump_tree(tree)
        with self.assertRaisesRegex(ValueError, "fit must be"):
            image("data:image/png;base64,AA==", 40, 24, fit="stretch")
        with self.assertRaisesRegex(ValueError, "fit must be"):
            svg("<svg/>", 24, 40, fit="stretch")

    def test_asset_image_uses_opaque_revisioned_host_identity(self):
        tree = build_tree(asset_image("avatars.user-7", 3, 64, 64, fit="cover"))
        self.assertEqual(tree["version"], TREE_VERSION)
        self.assertEqual(
            tree["root"]["kind"]["value"],
            {
                "asset_id": "avatars.user-7",
                "revision": 3,
                "width": 64,
                "height": 64,
                "fit": "cover",
            },
        )
        dump_tree(tree)
        with self.assertRaisesRegex(ValueError, "asset_id"):
            asset_image("", 0, 64, 64)
        with self.assertRaises(ValueError):
            asset_image("photo", 9_007_199_254_740_992, 64, 64)

    def test_builders_reject_values_outside_the_shared_contract(self):
        with self.assertRaises(TypeError):
            checkbox("Enabled", 1)
        with self.assertRaises(ValueError):
            text_area("body", height=32)
        with self.assertRaises(ValueError):
            button("Save", tone="unknown")

    def test_action_parser_preserves_json_value_types(self):
        text_action = parse_action(
            {
                "type": "action_invoked",
                "data": {"target": 2, "action_id": "note.changed", "value": "日本語"},
            }
        )
        checkbox_action = parse_action(
            {
                "type": "action_invoked",
                "data": {"target": 3, "action_id": "sync.changed", "value": True},
            }
        )
        button_action = parse_action(
            {"type": "action_invoked", "data": {"target": 4, "action_id": "save"}}
        )

        self.assertEqual(text_action.value, "日本語")
        self.assertIs(checkbox_action.value, True)
        self.assertIsNone(button_action.value)
        self.assertIsNone(parse_action({"type": "close_requested"}))

    def test_protocol_handshake_versions_are_checked(self):
        validate_ready(
            {
                "type": "ready",
                "protocol_version": HOST_PROTOCOL_VERSION,
                "tree_version": TREE_VERSION,
            }
        )
        with self.assertRaises(HostProtocolError):
            validate_ready(
                {"type": "ready", "protocol_version": 999, "tree_version": TREE_VERSION}
            )

    def test_theme_update_is_a_validated_host_control_record(self):
        self.assertEqual(
            json.loads(theme_update("dark")),
            {"type": "set_theme", "theme": "dark"},
        )
        with self.assertRaises(ValueError):
            theme_update("system")
        with self.assertRaises(HostProtocolError):
            parse_action(
                {
                    "type": "action_invoked",
                    "data": {"target": 0, "action_id": "bad", "value": None},
                }
            )

    def test_gesture_surface_and_backdrop_blur_validation(self):
        for kind, value in (
            ("gesture_surface", {"pinch": "zoom"}),
            ("gesture_surface", {"pan_x": "pan.x", "pan_y": "pan.y"}),
            ("backdrop_blur", {"radius": 12}),
        ):
            with self.subTest(kind=kind, value=value):
                tree = build_tree(view(kind, value, [text("hello")]))
                self.assertEqual(json.loads(dump_tree(tree)), tree)

        for kind, bad_value in (
            ("backdrop_blur", {"radius": 0}),
            ("backdrop_blur", {"radius": 129}),
            ("backdrop_blur", {"radius": True}),
            ("gesture_surface", {}),
            ("gesture_surface", {"pinch": "   "}),
        ):
            with self.subTest(kind=kind, bad_value=bad_value):
                with self.assertRaises(ValueError):
                    dump_tree(build_tree(view(kind, bad_value, [text("hello")])))

        for kind, value in (
            ("gesture_surface", {"pinch": "zoom"}),
            ("backdrop_blur", {"radius": 12}),
        ):
            with self.subTest(kind=kind, children=0):
                with self.assertRaises(ValueError):
                    dump_tree(build_tree(view(kind, value, [])))
            with self.subTest(kind=kind, children=2):
                with self.assertRaises(ValueError):
                    dump_tree(build_tree(view(kind, value, [text("a"), text("b")])))


    def test_timeline_rejects_inverted_region_bounds(self):
        base = {"playhead": 1.0, "duration": 10.0, "height": 64}
        for region in ("loop_region", "selection"):
            with self.subTest(region=region):
                valid = build_tree(view("timeline", {**base, region: [2.0, 8.0]}))
                self.assertEqual(json.loads(dump_tree(valid)), valid)
                reversed_tree = build_tree(view("timeline", {**base, region: [8.0, 2.0]}))
                with self.assertRaisesRegex(ValueError, "start must not exceed end"):
                    dump_tree(reversed_tree)

    def test_curve_editor_rejects_non_monotonic_x(self):
        valid = build_tree(view("curve_editor", {"points": [
            {"x": 0, "y": 0}, {"x": 0.5, "y": 0.8}, {"x": 1, "y": 1},
        ]}))
        self.assertEqual(json.loads(dump_tree(valid)), valid)
        points = [{"x": 0, "y": 0}, {"x": 0.75, "y": 0.5}, {"x": 0.25, "y": 0.2}, {"x": 1, "y": 1}]
        with self.assertRaisesRegex(ValueError, "ordered by x"):
            dump_tree(build_tree(view("curve_editor", {"points": points})))

    def test_v80_slider_styles_text_field_validation_and_accessibility(self):
        styled_slider = build_tree(
            slider(
                0.5,
                0,
                1,
                track_color="#FF0000",
                active_color="#00FF00",
                thumb_color="#0000FF",
                track_thickness=4,
                height=32,
            )
        )
        self.assertEqual(json.loads(dump_tree(styled_slider)), styled_slider)

        validated_field = build_tree(
            text_field("x", "", invalid=True, debounce_ms=200)
        )
        self.assertEqual(json.loads(dump_tree(validated_field)), validated_field)

        accessible_tree = build_tree(text("Hello"))
        accessible_tree["root"]["accessibility"] = {
            "name": "Greeting",
            "role": "heading",
            "description": "Primary greeting",
            "live": "polite",
            "reading_order": 1,
            "fallback_name": "Hello",
            "custom_actions": [{"name": "Archive", "action_id": "msg.archive"}],
            "expanded": False,
            "selected": True,
            "level": 2,
            "row_index": 0,
            "column_index": 1,
            "row_count": 3,
            "column_count": 2,
        }
        self.assertEqual(json.loads(dump_tree(accessible_tree)), accessible_tree)

        # Invalid optional values and unknown fields must still be rejected.
        for bad_slider in (
            {"value": 0.5, "min": 0, "max": 1, "disabled": False, "track_color": "red"},
            {"value": 0.5, "min": 0, "max": 1, "disabled": False, "track_thickness": 1},
            {"value": 0.5, "min": 0, "max": 1, "disabled": False, "height": 100},
            {"value": 0.5, "min": 0, "max": 1, "disabled": False, "unknown": True},
        ):
            with self.subTest(bad_slider=bad_slider):
                with self.assertRaises(ValueError):
                    dump_tree(build_tree(view("slider", bad_slider)))

        for bad_field in (
            {"value": "x", "placeholder": "", "debounce_ms": 5001},
            {"value": "x", "placeholder": "", "debounce_ms": True},
            {"value": "x", "placeholder": "", "invalid": "yes"},
            {"value": "x", "placeholder": "", "unknown": 1},
        ):
            with self.subTest(bad_field=bad_field):
                with self.assertRaises(ValueError):
                    dump_tree(build_tree(view("text_field", bad_field)))

        for bad_a11y in (
            {},
            {"expanded": "yes"},
            {"custom_actions": [{"name": "Archive"}]},
            {"role": "invalid_role"},
            {"name": ""},
            {"reading_order": -1},
            {"name": "ok", "extra": 1},
        ):
            with self.subTest(bad_a11y=bad_a11y):
                bad_tree = build_tree(text("Hello"))
                bad_tree["root"]["accessibility"] = bad_a11y
                with self.assertRaises(ValueError):
                    dump_tree(bad_tree)

    def test_v80_schema_conformance_for_slider_text_field_and_accessibility(self):
        schema_path = Path(__file__).resolve().parents[2] / "schemas" / "ame-view-tree-v80.schema.json"
        schema = json.loads(schema_path.read_text(encoding="utf-8"))
        a11y_schema = schema["$defs"]["node"]["properties"]["accessibility"]
        for role in a11y_schema["properties"]["role"]["enum"]:
            tree = build_tree(text("ok"))
            tree["root"]["accessibility"] = {"role": role}
            self.assertEqual(json.loads(dump_tree(tree)), tree)
        for live in a11y_schema["properties"]["live"]["enum"]:
            tree = build_tree(text("ok"))
            tree["root"]["accessibility"] = {"role": "status", "live": live}
            self.assertEqual(json.loads(dump_tree(tree)), tree)
        a11y_sample = {
            "role": "button",
            "name": "Save",
            "description": "Save the file",
            "live": "polite",
            "reading_order": 1,
            "fallback_name": "Save",
            "custom_actions": [{"name": "Archive", "action_id": "msg.archive"}],
            "expanded": True,
            "selected": False,
            "level": 1,
            "row_index": 0,
            "column_index": 1,
            "row_count": 2,
            "column_count": 3,
        }
        self.assertEqual(set(a11y_sample), set(a11y_schema["properties"]))
        tree = build_tree(text("ok"))
        tree["root"]["accessibility"] = a11y_sample
        self.assertEqual(json.loads(dump_tree(tree)), tree)

        one_of = schema["$defs"]["viewKind"]["oneOf"]
        by_type = {item["properties"]["type"]["const"]: item for item in one_of}
        slider_props = by_type["slider"]["properties"]["value"]["properties"]
        slider_sample = {"value": 0.5, "min": 0, "max": 1, "disabled": False}
        for key in slider_props:
            if key in slider_sample:
                continue
            if key.endswith("_color"):
                slider_sample[key] = "#12AB34"
            elif key == "action_id":
                slider_sample[key] = "slider.changed"
            elif "minimum" in slider_props[key]:
                slider_sample[key] = slider_props[key]["minimum"]
        slider_tree = build_tree(view("slider", slider_sample))
        self.assertEqual(json.loads(dump_tree(slider_tree)), slider_tree)

        tf_props = by_type["text_field"]["properties"]["value"]["properties"]
        tf_sample = {"value": "abc", "placeholder": "hint"}
        for key in tf_props:
            if key in tf_sample:
                continue
            if key == "debounce_ms":
                tf_sample[key] = tf_props[key]["maximum"]
            elif key == "invalid":
                tf_sample[key] = True
            elif key.endswith("_action_id"):
                tf_sample[key] = f"tf.{key}"
        tf_tree = build_tree(view("text_field", tf_sample))
        self.assertEqual(json.loads(dump_tree(tf_tree)), tf_tree)

if __name__ == "__main__":
    unittest.main()
