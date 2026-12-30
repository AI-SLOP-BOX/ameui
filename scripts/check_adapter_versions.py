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

Three things are checked:

1. the declared constants in every adapter,
2. `tree_version` / `protocol_version` literals inside adapter test doubles,
   which drift the same way and break the adapter's own suite, and
3. the live view-tree schema plus the current host-protocol schema: both must
   advertise the runtime's versions. Checking only the *filename* of the
   versioned schema missed a real regression where the live schema still said
   v79 while `CURRENT_VERSION` was 80, making every generated tree invalid.
4. the current-version claims and migration notes in the docs: the roadmap
   still said "v77 is current / protocol v9" after the v80/v10 bump, so a
   reader following it would build hosts that the runtime rejects.
5. the v10 `set_theme.accent` API in each adapter: five of six announced
   protocol v10 but still hard-rejected every theme without light/dark only,
   so the advertised accent could not be sent by those hosts.

Run with `--self-test` to pin the parsers themselves.
"""

from __future__ import annotations

import json
import re
import sys
from decimal import Decimal, InvalidOperation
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

#: Host protocol v10 adds an optional `set_theme.accent`. Announcing protocol
#: v10 is not enough: five adapters used to accept only light/dark, so a host
#: could never send the accent the schema advertised. These markers pin the
#: public API surface in each adapter; their own test suites pin the behavior.
#: (label, path, required marker)
ACCENT_CAPABILITY = (
    (
        "javascript",
        "javascript/ame-host.js",
        "sendTheme(theme, accent = null)",
    ),
    (
        "go",
        "go/amehost/host.go",
        "func (h *Host) SendTheme(theme string, accent ...string)",
    ),
    (
        "java",
        "java/src/main/java/ui/ame/AmeHost.java",
        "sendTheme(String theme, String accent)",
    ),
    (
        "kotlin",
        "kotlin/ui/ame/AmeHost.kt",
        "fun sendTheme(theme: String, accent: String? = null)",
    ),
    (
        "swift",
        "swift/Sources/AmeHost/AmeHost.swift",
        "sendTheme(_ theme: String, accent: String? = nil)",
    ),
    (
        "python-host",
        "python/ame_ui/host.py",
        "def send_theme(self, theme: str, accent: str | None = None)",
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
#: The number capture must cover the whole JSON number token: matching only the
#: leading digits misread `"tree_version":8e1` as 8 and broke the gate on a
#: precision-preserving handshake test.
NUMBER_LITERAL = r"(-?(?:\d+(?:\.\d*)?|\.\d+)(?:[eE][+-]?\d+)?)"
TREE_LITERAL = re.compile(r'tree_version\\?"?\s*:\s*' + NUMBER_LITERAL)
PROTOCOL_LITERAL = re.compile(r'protocol_version\\?"?\s*:\s*' + NUMBER_LITERAL)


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


def literal_number(token: str) -> int | None:
    """Return the integer value of a JSON number token, or None if it is not integral.

    Non-integral payloads (`10.9`, `80.9`) are deliberate rejection fixtures in
    the adapter suites, not version pins, so they are not drift candidates.
    """
    try:
        value = Decimal(token)
    except InvalidOperation:
        return None
    if not value.is_finite() or value != value.to_integral_value():
        return None
    return int(value)


def literal_versions(text: str) -> list[tuple[int, int, int, str]]:
    """Return (line, column, value, kind) for handshake literals in a test double."""
    found: list[tuple[int, int, int, str]] = []
    for kind, pattern in (("tree_version", TREE_LITERAL), ("protocol_version", PROTOCOL_LITERAL)):
        for match in pattern.finditer(text):
            value = literal_number(match.group(1))
            if value is None:
                continue
            line = text.count("\n", 0, match.start()) + 1
            found.append((line, match.start(), value, kind))
    found.sort()
    return found


def ready_versions(schema: dict) -> tuple[int | None, int | None]:
    """Read the protocol / tree versions from a host-protocol `ready` variant."""
    for variant in schema.get("oneOf", []):
        props = variant.get("properties", {})
        if props.get("type", {}).get("const") == "ready":
            return (
                props.get("protocol_version", {}).get("const"),
                props.get("tree_version", {}).get("const"),
            )
    return (None, None)


def check_schemas(root: Path, tree: int, protocol: int) -> list[str]:
    """Pin the schema *contents*, not just the versioned filename."""
    problems: list[str] = []
    tree_schemas = (
        "schemas/ame-view-tree.schema.json",
        f"schemas/ame-view-tree-v{tree}.schema.json",
    )
    wanted_id = f"urn:ame-ui:schema:view-tree:v{tree}"
    wanted_title = f"Ame ViewTree v{tree}"
    documents = {}
    for relative in tree_schemas:
        path = root / relative
        if not path.is_file():
            problems.append(f"missing {relative}")
            continue
        try:
            document = json.loads(path.read_text(encoding="utf-8"))
        except json.JSONDecodeError as error:
            problems.append(f"{relative}: invalid JSON: {error}")
            continue
        documents[relative] = document
        if document.get("$id") != wanted_id:
            problems.append(f"{relative}: $id is {document.get('$id')!r}, wanted {wanted_id!r}")
        if document.get("title") != wanted_title:
            problems.append(
                f"{relative}: title is {document.get('title')!r}, wanted {wanted_title!r}"
            )
        const = document.get("properties", {}).get("version", {}).get("const")
        if const != tree:
            problems.append(f"{relative}: version.const is {const!r}, runtime is v{tree}")
    if len(documents) == len(tree_schemas) and len(set(
        json.dumps(document, sort_keys=True) for document in documents.values()
    )) != 1:
        problems.append(
            "schemas/ame-view-tree.schema.json and "
            f"schemas/ame-view-tree-v{tree}.schema.json must describe the same contract"
        )

    relative = f"schemas/ame-host-protocol-v{protocol}.schema.json"
    path = root / relative
    if not path.is_file():
        problems.append(f"missing {relative}")
        return problems
    try:
        document = json.loads(path.read_text(encoding="utf-8"))
    except json.JSONDecodeError as error:
        problems.append(f"{relative}: invalid JSON: {error}")
        return problems
    wanted_id = f"urn:ame-ui:schema:host-protocol:v{protocol}"
    if document.get("$id") != wanted_id:
        problems.append(f"{relative}: $id is {document.get('$id')!r}, wanted {wanted_id!r}")
    announced_protocol, announced_tree = ready_versions(document)
    if announced_protocol != protocol:
        problems.append(
            f"{relative}: ready.protocol_version is {announced_protocol!r}, runtime is {protocol}"
        )
    if announced_tree != tree:
        problems.append(
            f"{relative}: ready.tree_version is {announced_tree!r}, runtime is v{tree}"
        )
    return problems


def missing_doc_claims(text: str, tree: int, protocol: int) -> list[str]:
    """Current-version claims the roadmap must make, in this order."""
    wanted = (
        f"v{tree} is current",
        f"Host protocol v{protocol}",
        f"protocol_version: {protocol}",
        f"tree_version: {tree}",
    )
    return [claim for claim in wanted if claim not in text]


def has_migration_note(text: str, tree: int, protocol: int) -> bool:
    """A migration note must end at the version the runtime actually speaks."""
    return all(
        pattern.search(text)
        for pattern in (
            re.compile(rf"^## View tree v\d+ to v{tree}$", re.MULTILINE),
            re.compile(rf"^## Host protocol v\d+ to v{protocol}$", re.MULTILINE),
        )
    )


def check_docs(root: Path, tree: int, protocol: int) -> list[str]:
    problems: list[str] = []
    roadmap = root / "docs/roadmap-status.md"
    notes = root / "docs/schema-compatibility.md"
    for relative in (roadmap, notes):
        if not relative.is_file():
            problems.append(f"missing {relative.relative_to(root)}")
    if problems:
        return problems
    missing = missing_doc_claims(roadmap.read_text(encoding="utf-8"), tree, protocol)
    if missing:
        problems.append(
            "docs/roadmap-status.md does not announce the runtime versions: "
            + ", ".join(repr(claim) for claim in missing)
        )
    if not has_migration_note(notes.read_text(encoding="utf-8"), tree, protocol):
        problems.append(
            f"docs/schema-compatibility.md needs migration notes ending at "
            f"v{tree} / protocol v{protocol}"
        )
    roadmap_text = roadmap.read_text(encoding="utf-8")
    adapter_claim = re.search(r"adapters v(\d+) current", roadmap_text)
    if adapter_claim and int(adapter_claim.group(1)) != tree:
        problems.append(
            f"docs/roadmap-status.md claims adapters v{adapter_claim.group(1)} current, "
            f"runtime is v{tree}"
        )
    architecture = root / "docs/architecture.md"
    if architecture.is_file():
        architecture_text = architecture.read_text(encoding="utf-8")
        if f"currently `{tree}`" not in architecture_text:
            problems.append(
                f"docs/architecture.md does not state the current tree-format version {tree}"
            )
    return problems


def check_accents(root: Path) -> list[str]:
    problems: list[str] = []
    for label, relative, marker in ACCENT_CAPABILITY:
        path = root / relative
        if not path.is_file():
            problems.append(f"{label}: missing adapter file {relative}")
        elif marker not in path.read_text(encoding="utf-8"):
            problems.append(
                f"{label}: {relative} does not expose v10 set_theme.accent ({marker})"
            )
    return problems


def check(root: Path) -> list[str]:
    tree, protocol = runtime_versions(root)
    problems: list[str] = check_schemas(root, tree, protocol)
    problems.extend(check_docs(root, tree, protocol))
    problems.extend(check_accents(root))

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
    numeric_forms = literal_versions(
        '{"type":"ready","protocol_version":10.0,"tree_version":8e1}\n'
        '{"type":"ready","protocol_version":10.9,"tree_version":80.9}\n'
    )
    expect(
        "numeric handshake forms",
        [(value, kind) for _l, _c, value, kind in numeric_forms],
        [(10, "protocol_version"), (80, "tree_version")],
    )

    expect(
        "ready versions",
        ready_versions(
            {
                "oneOf": [
                    {
                        "properties": {
                            "type": {"const": "ready"},
                            "protocol_version": {"const": 11},
                            "tree_version": {"const": 80},
                        }
                    }
                ]
            }
        ),
        (11, 80),
    )
    expect("no ready variant", ready_versions({"oneOf": []}), (None, None))
    expect(
        "current doc claims",
        missing_doc_claims(
            "v80 is current; Host protocol v10; protocol_version: 10; tree_version: 80",
            80,
            10,
        ),
        [],
    )
    expect(
        "stale doc claim",
        missing_doc_claims("v77 is current", 80, 10),
        [
            "v80 is current",
            "Host protocol v10",
            "protocol_version: 10",
            "tree_version: 80",
        ],
    )
    expect(
        "fresh migration notes",
        has_migration_note("## View tree v79 to v80\n## Host protocol v9 to v10", 80, 10),
        True,
    )
    expect(
        "stale migration notes",
        has_migration_note("## View tree v76 to v77\n## Host protocol v8 to v9", 80, 10),
        False,
    )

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
