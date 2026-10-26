"""Python-owned asset provider and gallery rendered by the native Ame UI host."""

from __future__ import annotations

import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
from host_runner import host_command

sys.path.insert(0, str(ROOT / "python"))

from ame_ui import JsonHost, asset_image, build_tree, button, caption, dump_tree, hstack, parse_action, text, title, vstack


def artwork(revision: int) -> bytes:
    colors = [("#8A9B84", "#D9C9A3"), ("#6E8095", "#C4A78A"), ("#887A91", "#D5B887")]
    first, second = colors[(revision - 1) % len(colors)]
    svg = f'''<svg xmlns="http://www.w3.org/2000/svg" width="720" height="400" viewBox="0 0 720 400">
      <defs><linearGradient id="g" x2="1" y2="1"><stop stop-color="{first}"/><stop offset="1" stop-color="{second}"/></linearGradient></defs>
      <rect width="720" height="400" fill="url(#g)"/><circle cx="540" cy="120" r="74" fill="#F4E9D5" opacity=".82"/>
      <path d="M0 330 180 170l132 128 104-104 304 206H0Z" fill="#27363B" opacity=".76"/>
      <path d="M0 365 220 250l140 100 130-90 230 105v35H0Z" fill="#17272B" opacity=".82"/>
    </svg>'''
    return svg.encode("utf-8")


def make_tree(revision: int):
    return build_tree(vstack(
        title("Asset Gallery"),
        text("Python owns the bytes and revisions; Ame UI measures and renders the image."),
        hstack(
            vstack(asset_image("gallery.landscape", revision, 360, 200, fit="cover"), caption(f"Landscape · revision {revision}")),
            vstack(asset_image("gallery.landscape", revision, 180, 200, fit="contain"), caption("Same asset · contain")),
        ),
        hstack(
            button("Replace image", "gallery.replace", tone="primary"),
            button("Show failed asset", "gallery.fail"),
        ),
    ))


def main() -> None:
    revision = 1
    if "--emit-tree" in sys.argv[1:]:
        print(dump_tree(make_tree(revision)))
        return
    with JsonHost(host_command(ROOT)) as host:
        host.send_tree(make_tree(revision))
        for event in host.events():
            if event.get("type") == "close_requested":
                break
            if event.get("type") == "asset_requested":
                data = event.get("data", {})
                asset_id, requested_revision = data.get("asset_id"), data.get("revision")
                if asset_id == "gallery.landscape":
                    host.send_asset(asset_id, requested_revision, "image/svg+xml", artwork(requested_revision))
                elif asset_id == "gallery.missing":
                    host.fail_asset(asset_id, requested_revision, "This demo asset is intentionally unavailable.")
                continue
            action = parse_action(event)
            if action is None:
                continue
            if action.action_id == "gallery.replace":
                revision += 1
                host.send_tree(make_tree(revision))
            elif action.action_id == "gallery.fail":
                host.send_tree(build_tree(vstack(
                    title("Recoverable asset error"),
                    asset_image("gallery.missing", 1, 360, 200),
                    caption("An unavailable asset leaves a placeholder; the host stays alive."),
                    button("Back to gallery", "gallery.back"),
                )))
            elif action.action_id == "gallery.back":
                host.send_tree(make_tree(revision))


if __name__ == "__main__":
    main()
