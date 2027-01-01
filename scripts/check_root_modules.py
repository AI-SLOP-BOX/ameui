#!/usr/bin/env python3
"""Ratchet the number of flat `.rs` files at the `src/` root (#3152).

Domain modules live in subdirectories (`src/web`, `src/unstable`, ...); only
the crate entry points and the core domain modules should stay flat.
"""

from __future__ import annotations

import argparse
import sys
from pathlib import Path

DEFAULT_LIMIT = 80


def count_root_modules(root: Path) -> int:
    src = root / "src"
    return len(sorted(src.glob("*.rs"))) if src.exists() else 0


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", default=".", help="repository root to scan")
    parser.add_argument("--limit", type=int, default=DEFAULT_LIMIT)
    args = parser.parse_args(argv)
    count = count_root_modules(Path(args.root))
    if count > args.limit:
        print(
            f"root-module ratchet: FAIL {count} flat src/*.rs files exceeds limit {args.limit}",
            file=sys.stderr,
        )
        return 1
    print(f"root-module ratchet: PASS ({count} flat src/*.rs files, limit {args.limit})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
