"""Drive the native Ame UI runtime from Python over the shared JSON tree."""

import json
import sys
from pathlib import Path


ROOT = Path(__file__).resolve().parents[1]
from host_runner import host_command

sys.path.insert(0, str(ROOT / "python"))

from ame_ui import (
    aligned,
    build_tree,
    button,
    caption,
    checkbox,
    JsonHost,
    dump_tree,
    parse_action,
    text,
    text_area,
    text_field,
    title,
    vstack,
)


def make_tree(count, message, details_enabled=False, note_body=""):
    return build_tree(
        vstack(
            title("JSON Frontend"),
            text(f"Button activations: {count}"),
            button(
                "Increment from Python",
                "counter.increment",
                tone="primary",
            ),
            text_field(
                message,
                "Type here; Japanese IME is supported",
                change_action_id="message.changed",
                submit_action_id="message.submit",
            ),
            caption(f"Host value: {message}"),
            checkbox(
                "Show host details",
                details_enabled,
                "details.toggled",
            ),
            aligned(
                "end",
                caption(
                    "Host details are visible"
                    if details_enabled
                    else "Host details are hidden"
                ),
            ),
            text_area(
                note_body,
                "Write a multiline note…",
                height=144,
                change_action_id="note.body.changed",
                submit_action_id="note.body.submit",
            ),
        )
    )


def send_tree(host, count, message, details_enabled, note_body=""):
    host.send_tree(make_tree(count, message, details_enabled, note_body))


def main():
    if "--emit-test-stream" in sys.argv[1:]:
        print(dump_tree(make_tree(0, "初期値", False)))
        print('{"version":')
        invalid_version = make_tree(1, "途中の更新", True)
        invalid_version["version"] = 999
        print(json.dumps(invalid_version, ensure_ascii=False))
        print(dump_tree(make_tree(2, "更新後", True)))
        return

    if "--emit-tree" in sys.argv[1:]:
        print(dump_tree(make_tree(0, "", False)))
        return

    count = 0
    message = ""
    details_enabled = False
    note_body = ""
    with JsonHost(host_command(ROOT)) as host:
        send_tree(host, count, message, details_enabled, note_body)
        for event in host.events():
            if event.get("type") == "ready":
                print("Ame UI is ready; interact with the native window.", flush=True)
                continue
            if event.get("type") == "close_requested":
                break
            action = parse_action(event)
            if action is None:
                continue

            action_id = action.action_id
            if action_id == "counter.increment":
                count += 1
                print(f"Python handled counter.increment: {count}", flush=True)
                send_tree(host, count, message, details_enabled, note_body)
            elif action_id == "message.changed":
                if not isinstance(action.value, str):
                    raise RuntimeError("message.changed must carry a string")
                message = action.value
                send_tree(host, count, message, details_enabled, note_body)
            elif action_id == "message.submit":
                print(f"Python received submit: {message}", flush=True)
            elif action_id == "details.toggled":
                if not isinstance(action.value, bool):
                    raise RuntimeError("details.toggled must carry a boolean")
                details_enabled = action.value
                send_tree(host, count, message, details_enabled, note_body)
            elif action_id == "note.body.changed":
                if not isinstance(action.value, str):
                    raise RuntimeError("note.body.changed must carry a string")
                note_body = action.value
                send_tree(host, count, message, details_enabled, note_body)
            elif action_id == "note.body.submit":
                print(f"Python received note submit: {note_body}", flush=True)


if __name__ == "__main__":
    main()
