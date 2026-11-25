#!/usr/bin/env python3
"""Build one cache-busted user-facing GUI review sheet from real frames.

Collects the frames produced by the honest E2E scripts (no mocks, no injected
state) plus the latest showcase render, and writes a labelled montage to the
Desktop. This is the hand-off evidence: a human can see all flagship surfaces
in one image without running anything.
"""

from __future__ import annotations

import argparse
import subprocess
import time
from pathlib import Path

DESKTOP = Path("/Users/dev/Desktop")
HOST = "aislopbox@192.168.0.21"


def scp(remote: str, local: Path) -> bool:
    result = subprocess.run(
        ["scp", "-o", "BatchMode=yes", "-o", "ConnectTimeout=12",
         f"{HOST}:{remote}", str(local)],
        capture_output=True,
        text=True,
    )
    return result.returncode == 0 and local.exists()


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--showcase", help="local showcase PNG")
    parser.add_argument("--out", help="output path (default: cache-busted Desktop PNG)")
    args = parser.parse_args()

    stamp = time.strftime("%Y%m%d_%H%M%S")
    out = Path(args.out) if args.out else DESKTOP / f"ameui-gui-review-{stamp}.png"
    work = Path("/tmp") / f"ameui_gui_review_{stamp}"
    work.mkdir(parents=True, exist_ok=True)

    frames: list[tuple[str, Path]] = []
    candidates = [
        ("Filer (real pixels)", Path("/tmp/filer_visual_report.png"), None),
        ("Control Center (real OS)", work / "control.png", "/tmp/control_center_mac_open.png"),
        ("Standard theme (no orange)", work / "standard.png", "/tmp/standard_visual_e2e.png"),
    ]
    for label, local, remote in candidates:
        if remote and not scp(remote, local):
            print(f"[WARN] missing frame: {remote}")
            continue
        if local.exists():
            frames.append((label, local))

    showcases = sorted(DESKTOP.glob("ameui-showcase-*.png"))
    if args.showcase:
        showcases.insert(0, Path(args.showcase))
    if showcases:
        frames.insert(0, ("Daily-use showcase", showcases[-1]))

    if not frames:
        print("[FAIL] no GUI frames available")
        return 1

    from PIL import Image, ImageDraw

    tile_w, tile_h, label_h = 900, 560, 34
    sheet = Image.new("RGB", (tile_w * 2 + 24, (tile_h + label_h) * 2 + 16), "#0f1011")
    draw = ImageDraw.Draw(sheet)
    for index, (label, path) in enumerate(frames[:4]):
        image = Image.open(path).convert("RGB")
        image.thumbnail((tile_w, tile_h))
        x = 8 + (index % 2) * (tile_w + 8)
        y = 8 + (index // 2) * (tile_h + label_h + 8)
        draw.text((x + 4, y + 4), label, fill="#f7f8f8")
        sheet.paste(image, (x, y + label_h))
    sheet.save(out, quality=92)
    print(f"GUI_REVIEW_SHEET: {out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
