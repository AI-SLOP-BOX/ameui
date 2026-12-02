#!/usr/bin/env python3
"""Fail when a shipped host adapter drifts from the runtime's wire versions.

`ViewTree::CURRENT_VERSION` (src/view/tree.rs) and `HOST_PROTOCOL_VERSION`
(src/event.rs) are bumped in Rust, but six host adapters each keep their own
copy of both numbers:

    javascript/ame-host.js        go/amehost/host.go
    java/.../AmeHost.java         kotlin/ui/ame/AmeHost.kt
    swift/.../AmeHost.swift       python/ame_ui/__init__.py

The adapters live outside the cargo workspace, so no Rust test can see them.
When a copy drifts the adapter rejects every real runtime handshake -- a host
that looks fine in its own unit tests cannot talk to the engine at all. That
happened: all five non-Python adapters were stuck on tree v77 while the engine
moved to v80.

Two things are checked:

1. the declared constants in every adapter, and
2. `tree_version` / `protocol_version` literals inside adapter test doubles,
   which drift the same way and break the adapter's own suite.

Run with `--self-test` to pin the parsers themselves.
"""

from __future__ import annotations

import re
import sys
from pathlib import Path

TREE_SOURCE = "src/view/tree.rs"
PROTOCOL_SOURCE = "src/event.rs"

TREE_PATTERN = re.compile(r"CURRENT_VERSION:\s*u32\s*=\s*(\d+)")
PROTOCOL_PATTERN = re.compile(r"HOST_PROTOCOL_VERSION:\s*u32\s*=\s*(\d+)")

#: (label, path, tree constant pattern, protocol constant pattern)
ADAPTERS = (
    (
        "javascript",
        "javascript/ame-host.js",
        r"export const TREE_VERSION = (\d+);",
        r"export const PROTOCOL_VERSION = (\d+);",
    ),
    (
        "go",
        "go/amehost/host.go",
        r"\bTreeVersion\s+= (\d+)",
        r"\bProtocolVersion\s+= (\d+)",
    ),
    (
        "java",
        "java/src/main/java/ui/ame/AmeHost.java",
        r"int TREE_VERSION = (\d+);",
        r"int PROTOCOL_VERSION = (\d+);",
    ),
    (
        "kotlin",
        "kotlin/ui/ame/AmeHost.kt",
        r"const val TREE_VERSION = (\d+)",
        r"const val PROTOCOL_VERSION = (\d+)",
    ),
    (
        "swift",
        "swift/Sources/AmeHost/AmeHost.swift",
        r"static let treeVersion = (\d+)",
        r"static let protocolVersion = (\d+)",
    ),
    (
        "python",
        "python/ame_ui/__init__.py",
        r"^TREE_VERSION = (\d+)$",
        r"^HOST_PROTOCOL_VERSION = (\d+)$",
    ),
)

#: Adapter test doubles that announce the handshake with literal numbers.
LITERAL_SOURCES = (
    "javascript/ame-host.test.js",
    "go/amehost/host_test.go",
    "kotlin/tests/ui/ame/AmeHostRoundTrip.kt",
    "swift/Sources/AmeHostTestHelper/main.swift",
    "swift/Tests/AmeHostTests/AmeHostTests.swift",
    "python/tests/test_host.py",
)

#: Adapter test doubles announce the handshake either as JSON (`"tree_version": 80`),
#: as an escaped JSON string inside source code (`\"tree_version\":80`), or as a
#: JavaScript object literal (`tree_version: 80`), so the quote is optional.
TREE_LITERAL = re.compile(r'tree_version\\?"?\s*:\s*(\d+)')
PROTOCOL_LITERAL = re.compile(r'protocol_version\\?"?\s*:\s*(\d+)')


def first_int(pattern: re.Pattern[str], text: str) -> int | None:
    match = pattern.search(text)
    return int(match.group(1)) if match else None


def runtime_versions(root: Path) -> tuple[int, int]:
    tree = first_int(TREE_PATTERN, (root / TREE_SOURCE).read_text(encoding="utf-8"))
    protocol = first_int(PROTOCOL_PATTERN, (root / PROTOCOL_SOURCE).read_text(encoding="utf-8"))
    if tree is None:
        raise SystemExit(f"check_adapter_versions: cannot read CURRENT_VERSION from {TREE_SOURCE}")
    if protocol is None:
        raise SystemExit(
            f"check_adapter_versions: cannot read HOST_PROTOCOL_VERSION from {PROTOCOL_SOURCE}"
        )
    return tree, protocol


def declared_versions_in(
    text: str, tree_pattern: str, protocol_pattern: str
) -> tuple[int | None, int | None]:
    return (
        first_int(re.compile(tree_pattern, re.MULTILINE), text),
        first_int(re.compile(protocol_pattern, re.MULTILINE), text),
    )


def declared_versions(
    path: Path, tree_pattern: str, protocol_pattern: str
) -> tuple[int | None, int | None]:
    return declared_versions_in(path.read_text(encoding="utf-8"), tree_pattern, protocol_pattern)


def literal_versions(text: str) -> list[tuple[int, int, int, str]]:
    """Return (line, column, value, kind) for handshake literals in a test double."""
    found: list[tuple[int, int, int, str]] = []
    for kind, pattern in (("tree_version", TREE_LITERAL), ("protocol_version", PROTOCOL_LITERAL)):
        for match in pattern.finditer(text):
            line = text.count("\n", 0, match.start()) + 1
            found.append((line, match.start(), int(match.group(1)), kind))
    found.sort()
    return found


def check(root: Path) -> list[str]:
    tree, protocol = runtime_versions(root)
    problems: list[str] = []

    for label, relative, tree_pattern, protocol_pattern in ADAPTERS:
        path = root / relative
        if not path.is_file():
            problems.append(f"{label}: missing adapter file {relative}")
            continue
        adapter_tree, adapter_protocol = declared_versions(path, tree_pattern, protocol_pattern)
        if adapter_tree is None:
            problems.append(f"{label}: cannot read the tree version constant in {relative}")
        elif adapter_tree != tree:
            problems.append(
                f"{label}: {relative} pins tree v{adapter_tree}, runtime is v{tree}"
            )
        if adapter_protocol is None:
            problems.append(f"{label}: cannot read the protocol version constant in {relative}")
        elif adapter_protocol != protocol:
            problems.append(
                f"{label}: {relative} pins protocol v{adapter_protocol}, runtime is v{protocol}"
            )

    for relative in LITERAL_SOURCES:
        path = root / relative
        if not path.is_file():
            problems.append(f"missing adapter test double {relative}")
            continue
        for line, _column, value, kind in literal_versions(path.read_text(encoding="utf-8")):
            expected = tree if kind == "tree_version" else protocol
            if value != expected:
                problems.append(
                    f"{relative}:{line} announces {kind} {value}, runtime is {expected}"
                )
    return problems


def self_test() -> int:
    failures = 0

    def expect(label: str, actual: object, wanted: object) -> None:
        nonlocal failures
        if actual != wanted:
            failures += 1
            print(f"self-test: {label}: got {actual!r}, wanted {wanted!r}")

    expect(
        "tree constant",
        first_int(TREE_PATTERN, "pub const CURRENT_VERSION: u32 = 81;"),
        81,
    )
    expect(
        "protocol constant",
        first_int(PROTOCOL_PATTERN, "pub const HOST_PROTOCOL_VERSION: u32 = 11;"),
        11,
    )
    expect(
        "missing constant",
        first_int(TREE_PATTERN, "pub const VERSION: u32 = 3;"),
        None,
    )
    expect(
        "declared js",
        declared_versions_in(
            "export const TREE_VERSION = 80;\nexport const PROTOCOL_VERSION = 10;",
            ADAPTERS[0][2],
            ADAPTERS[0][3],
        ),
        (80, 10),
    )
    expect(
        "declared go",
        declared_versions_in(
            "\tProtocolVersion = 10\n\tTreeVersion     = 80\n", ADAPTERS[1][2], ADAPTERS[1][3]
        ),
        (80, 10),
    )
    expect(
        "declared python is anchored",
        declared_versions_in(
            "HOST_PROTOCOL_VERSION = 10\nTREE_VERSION = 80\n", ADAPTERS[5][2], ADAPTERS[5][3]
        ),
        (80, 10),
    )
    literals = literal_versions(
        '{"type":"ready","protocol_version":9,"tree_version":77}\n'
        'x({"type":"ready", "tree_version": 80})\n'
    )
    expect("literal count", len(literals), 3)
    expect("literal values", [value for _l, _c, value, _k in literals], [9, 77, 80])
    expect("literal kinds", [kind for _l, _c, _v, kind in literals],
           ["protocol_version", "tree_version", "tree_version"])
    expect("literal line numbers", [line for line, _c, _v, _k in literals], [1, 1, 2])

    if failures:
        print(f"self-test failed ({failures})")
        return 1
    print("check_adapter_versions: self-test OK")
    return 0


def main(argv: list[str]) -> int:
    if "--self-test" in argv:
        return self_test()
    root = Path(__file__).resolve().parent.parent
    problems = check(root)
    if problems:
        for problem in problems:
            print(f"check_adapter_versions: {problem}", file=sys.stderr)
        print(
            "check_adapter_versions: bump the adapters with the runtime "
            "(src/view/tree.rs, src/event.rs) before pushing",
            file=sys.stderr,
        )
        return 1
    tree, protocol = runtime_versions(root)
    print(f"check_adapter_versions: all adapters match tree v{tree} / protocol v{protocol}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
