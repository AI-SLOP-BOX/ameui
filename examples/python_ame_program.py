"""Run an `.ame` screen natively and handle its named actions in Python."""

from __future__ import annotations

import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "python"))

from ame_ui import JsonHost
from host_runner import host_command


def main() -> None:
    source = ROOT / "examples" / "host_bound_controls.ame"
    command = host_command(ROOT) + ["--ame", str(source)]
    with JsonHost(command) as host:
        for event in host.events():
            kind = event.get("type")
            if kind == "ready":
                print("Ame UI is ready; Python owns the bindings.", flush=True)
            elif kind == "close_requested":
                break
            elif kind == "action_invoked":
                data = event.get("data", {})
                action = data.get("action_id")
                if action == "query_changed":
                    host.send_binding("query", data.get("value", ""))
                elif action == "zoom_changed":
                    host.send_binding("zoom", data.get("value"))
                elif action == "section_changed":
                    host.send_binding("section", data.get("value", "search"))
                elif action == "archived_changed":
                    host.send_binding("include_archived", data.get("value", False))
                elif action:
                    print(f"Python received {action}", flush=True)


if __name__ == "__main__":
    main()
