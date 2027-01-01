import sys
import json
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from ame_ui import (
    HOST_PROTOCOL_VERSION, TREE_VERSION, HostProtocolError, JsonHost,
    asset_error_response, asset_response, text, theme_update,
    validate_asset_response,
)
from ame_ui.host import MAX_RECORD_BYTES, MAX_VALUE_DEPTH


def _live_host():
    return JsonHost([sys.executable, "-u", "-c", "import sys; sys.stdin.buffer.read()"])


class JsonHostTests(unittest.TestCase):
    def test_shared_asset_response_fixtures_match_python_contract(self):
        fixture_path = Path(__file__).resolve().parents[2] / "tests" / "fixtures" / "asset-responses-v3.json"
        fixtures = json.loads(fixture_path.read_text())
        for case in fixtures["cases"]:
            record = case["input"]
            try:
                validate_asset_response(record)
                valid = True
            except HostProtocolError:
                valid = False
            self.assertEqual(valid, case["valid"], case["name"])

        self.assertEqual(
            asset_response("gallery.hero", 4, "image/png", b"x"),
            {"type": "asset_response", "asset_id": "gallery.hero", "revision": 4,
             "mime": "image/png", "data": "eA=="},
        )
        self.assertEqual(
            asset_error_response("gallery.missing", 2, "not found"),
            {"type": "asset_response", "asset_id": "gallery.missing", "revision": 2,
             "error": "not found"},
        )

    def test_theme_update_can_pin_a_custom_accent(self):
        self.assertEqual(
            theme_update("dark", "#E98245"),
            '{"type":"set_theme","theme":"dark","accent":"#E98245"}',
        )
        self.assertEqual(
            json.loads(theme_update("light")),
            {"type": "set_theme", "theme": "light"},
        )
        for bad in ("orange", "#ABC", "123456", 3):
            with self.assertRaisesRegex(ValueError, "accent"):
                theme_update("dark", bad)

    def test_host_client_sends_an_accented_theme_update(self):
        host_program = '''
import json, sys
print(json.dumps({"type":"ready", "protocol_version":%d, "tree_version":%d}), flush=True)
line = sys.stdin.readline()
record = json.loads(line)
print(json.dumps({"type":"theme_seen", "theme":record["theme"],
                  "accent":record.get("accent")}), flush=True)
''' % (HOST_PROTOCOL_VERSION, TREE_VERSION)
        with JsonHost([sys.executable, "-u", "-c", host_program]) as host:
            host.send_theme("dark", "#E98245")
            events = list(host.events())
        self.assertEqual(
            events,
            [
                {"type": "ready", "protocol_version": HOST_PROTOCOL_VERSION,
                 "tree_version": TREE_VERSION},
                {"type": "theme_seen", "theme": "dark", "accent": "#E98245"},
            ],
        )

    def test_sends_validated_tree_and_theme_and_reads_protocol_events(self):
        # The handshake numbers come from the shipped constants, so a version
        # bump cannot leave this fake runtime announcing a stale tree.
        host_program = '''
import json, sys
print(json.dumps({"type":"ready", "protocol_version":%d, "tree_version":%d}), flush=True)
for _ in range(4):
    line = sys.stdin.readline()
    if not line:
        break
    record = json.loads(line)
    if record.get("type") == "set_theme":
        print(json.dumps({"type":"theme_seen", "theme":record["theme"]}), flush=True)
    elif record.get("type") == "set_binding":
        print(json.dumps({"type":"binding_seen", "name":record["name"], "value":record["value"]}), flush=True)
    else:
        print(json.dumps({"type":"tree_seen", "version":record["version"]}), flush=True)
''' % (HOST_PROTOCOL_VERSION, TREE_VERSION)
        with JsonHost([sys.executable, "-u", "-c", host_program]) as host:
            host.send_tree(text("hello"))
            host.send_theme("dark")
            host.send_binding("query", "東京")
            host.send_binding("subtitle", None)
            events = list(host.events())

        self.assertEqual(
            events,
            [
                {"type": "ready", "protocol_version": HOST_PROTOCOL_VERSION, "tree_version": TREE_VERSION},
                {"type": "tree_seen", "version": TREE_VERSION},
                {"type": "theme_seen", "theme": "dark"},
                {"type": "binding_seen", "name": "query", "value": "東京"},
                {"type": "binding_seen", "name": "subtitle", "value": None},
            ],
        )
        self.assertEqual(host.returncode, 0)

    def test_binding_client_rejects_unsafe_integers(self):
        with JsonHost([sys.executable, "-c", "pass"]) as host:
            with self.assertRaisesRegex(ValueError, "safe"):
                host.send_binding("count", 9_007_199_254_740_992)

    def test_rejects_non_ready_first_event(self):
        host_program = 'print("{}", flush=True)'
        with JsonHost([sys.executable, "-u", "-c", host_program]) as host:
            with self.assertRaisesRegex(HostProtocolError, "expected an Ame UI ready"):
                list(host.events())

    def test_rejects_invalid_stdout_json(self):
        host_program = 'print("{bad", flush=True)'
        with JsonHost([sys.executable, "-u", "-c", host_program]) as host:
            with self.assertRaisesRegex(HostProtocolError, "invalid JSON"):
                list(host.events())

    def test_binding_client_rejects_cycles_and_deep_nesting(self):
        with _live_host() as host:
            cyclic: dict = {}
            cyclic["self"] = cyclic
            with self.assertRaisesRegex(ValueError, "cycles"):
                host.send_binding("loop", cyclic)
            cyclic_list: list = []
            cyclic_list.append(cyclic_list)
            with self.assertRaisesRegex(ValueError, "cycles"):
                host.send_binding("loop", cyclic_list)

            nested: object = 0
            for _ in range(MAX_VALUE_DEPTH + 1):
                nested = [nested]
            with self.assertRaisesRegex(ValueError, "nested"):
                host.send_binding("deep", nested)

            shared = {"n": 1}
            host.send_binding("shared", [shared, shared])

    def test_binding_client_rejects_long_names(self):
        with _live_host() as host:
            host.send_binding("a" * 128, 1)
            with self.assertRaisesRegex(ValueError, "at most 128"):
                host.send_binding("a" * 129, 1)

    def test_binding_client_rejects_oversized_records(self):
        with _live_host() as host:
            with self.assertRaisesRegex(ValueError, "exceeded"):
                host.send_binding("payload", "a" * MAX_RECORD_BYTES)

    def test_rejects_oversized_stdout_line(self):
        host_program = (
            'import sys\n'
            'sys.stdout.write(\'{"type":"ready","protocol_version":%d,"tree_version":%d}\\n\')\n'
            'sys.stdout.write("x" * (%d + 1) + "\\n")\n'
            'sys.stdout.flush()\n'
        ) % (HOST_PROTOCOL_VERSION, TREE_VERSION, MAX_RECORD_BYTES)
        with JsonHost([sys.executable, "-u", "-c", host_program]) as host:
            with self.assertRaisesRegex(HostProtocolError, "exceeded"):
                list(host.events())

    def test_rejects_non_finite_json_constants(self):
        host_program = (
            'import sys\n'
            'sys.stdout.write(\'{"type":"ready","protocol_version":%d,"tree_version":%d}\\n\')\n'
            'sys.stdout.write(\'{"type":"frame","value":NaN}\\n\')\n'
            'sys.stdout.flush()\n'
        ) % (HOST_PROTOCOL_VERSION, TREE_VERSION)
        with JsonHost([sys.executable, "-u", "-c", host_program]) as host:
            with self.assertRaisesRegex(HostProtocolError, "invalid JSON"):
                list(host.events())


if __name__ == "__main__":
    unittest.main()
