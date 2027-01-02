#!/usr/bin/env python3
"""Generate the verified platform capability matrix (#3289).

Scans `src/platform/` and `crates/ameui-platform-contracts/src/` for modules
that define a `Noop*Backend` fallback and classifies every target (`linux`,
`macos`, `windows`, `android`, `ios`, `wasm32`) from source evidence:

* `native` — target-specific `cfg` code plus direct native API evidence.
* `cli` — shells out to OS tooling (`Command::new(...)`).
* `bridge` — host adapter registration (`register_host_*` / `Host*` slot);
  returns an explicit unsupported error until a host registers its bridge.
* `stub` — no platform evidence beyond the `Noop*Backend` fallback.

The rendered manifest is committed to `docs/platform-matrix.json`, and the
table in `docs/platform-embedding.md` is regenerated between the
`<!-- platform-matrix:start -->` / `<!-- platform-matrix:end -->` markers.
`--check` fails when the committed files drift from the source.
"""

from __future__ import annotations

import argparse
import json
import re
import sys
from pathlib import Path

TARGETS = ("linux", "macos", "windows", "android", "ios", "wasm32")
SCAN_ROOTS = (
    "src/platform",
    "crates/ameui-platform-contracts/src",
)

TARGET_PATTERNS = {
    "linux": r'target_os\s*=\s*"linux"',
    "macos": r'target_os\s*=\s*"macos"',
    "windows": r'target_os\s*=\s*"windows"',
    "android": r'target_os\s*=\s*"android"',
    "ios": r'target_os\s*=\s*"ios"',
    "wasm32": r'target_arch\s*=\s*"wasm32"|target_os\s*=\s*"emscripten"',
}

NOOP_RE = re.compile(r"struct\s+Noop[A-Za-z0-9_]*Backend")
# Modules whose whole file is platform-scoped even without an explicit
# `#[cfg]` attribute (the capability is only meaningful on the listed targets).
MODULE_TARGET_SCOPES = {
    "xdg_portal": frozenset({"linux"}),
    "pdf_render": frozenset({"linux"}),
    "android_system": frozenset({"android"}),
}

# Targets whose app sandbox forbids spawning arbitrary helper processes.
CLI_TARGETS = frozenset({"linux", "macos", "windows", "android"})

NATIVE_RE = re.compile(
    r"objc2|msg_send!|sel!|class!|jni::|JavaVM|JNIEnv|windows_sys|windows::Win32|"
    r"x11rb|zbus|ashpd|web_sys|wasm_bindgen|libc::|core_foundation|core_graphics|"
    r"NSWorkspace|NSApplication|CGEventSource|GetLastInputInfo|"
    r"SetThreadExecutionState|IOPMAssertion|SetWindowDisplayAffinity|UIDevice|"
    r"UIScreen|android_backend|ndk"
)
CLI_RE = re.compile(r"(?:Command|CliCommand)::new\s*\(")
BRIDGE_RE = re.compile(
    r"register_host_|Host[A-Za-z0-9_]*(?:Backend|Bridge|Handler)|"
    r"host_[a-z_]+_(?:backend|bridge|handler)|set_[a-z_]+_backend"
)
TEST_RE = re.compile(r"#\[cfg\(test\)\]|#\[test\]")

MARKER_START = "<!-- platform-matrix:start -->"
MARKER_END = "<!-- platform-matrix:end -->"

# Dogfooding Tier-1 APIs named in #3289. `None` means the capability is not a
# `Noop*Backend` platform module (tracked in docs/platform-embedding.md).
TIER1 = (
    ("IME", None),
    ("Clipboard listener", "clipboard_listener"),
    ("Secure store", None),
    ("Permissions", "permissions"),
    ("File / media picker", "media_picker"),
    ("Notifications", "local_notification"),
    ("Push notifications", "push_notifications"),
    ("App lifecycle", "ios_scene_lifecycle"),
    ("Deep links", None),
    ("Haptics", "haptics"),
    ("Share", "share_sheet"),
    ("Keep-awake", "keep_awake"),
)


def is_test_file(rel: Path) -> bool:
    return "tests" in rel.parts or rel.name == "tests.rs" or rel.name.endswith("_tests.rs")


def module_name(rel: Path) -> str:
    """Top-level platform module named by a file path under `src/platform/`.

    Files are grouped into domain subdirectories (`core/`, `media/`, ...), so
    the leading group component is skipped; the next component names the
    module and also covers nested part directories (`sensors/geolocation/...`).
    """
    head = rel.parts[0]
    if not head.endswith(".rs"):
        head = rel.parts[1] if len(rel.parts) > 1 else head
    return head[:-3] if head.endswith(".rs") else head


def module_sources(root: Path) -> dict[str, dict]:
    """Map module name -> combined production source text plus test evidence."""
    sources: dict[str, list[str]] = {}
    has_tests: dict[str, bool] = {}
    for scan_root in SCAN_ROOTS:
        platform = root / scan_root
        if not platform.exists():
            continue
        for path in sorted(platform.rglob("*.rs")):
            rel = path.relative_to(platform)
            module = module_name(rel)
            if is_test_file(rel):
                text = path.read_text(encoding="utf-8")
                if "fn " in text:
                    has_tests[module] = True
                continue
            text = path.read_text(encoding="utf-8")
            if not NOOP_RE.search(text):
                continue
            sources.setdefault(module, []).append(text)
            if TEST_RE.search(text):
                has_tests[module] = True
    return {
        module: {
            "text": "\n".join(parts),
            "unit_tests": has_tests.get(module, False),
        }
        for module, parts in sources.items()
    }


def _split_cfg_args(body: str) -> list[str]:
    args = []
    depth = 0
    start = 0
    for index, ch in enumerate(body):
        if ch == "(":
            depth += 1
        elif ch == ")":
            depth -= 1
        elif ch == "," and depth == 0:
            args.append(body[start:index].strip())
            start = index + 1
    tail = body[start:].strip()
    if tail:
        args.append(tail)
    return [arg for arg in args if arg]


def _unwrap_cfg_call(body: str, name: str) -> str | None:
    body = body.strip()
    if not body.startswith(name + "(") or not body.endswith(")"):
        return None
    return body[len(name) + 1 : -1]


def cfg_enabled(expr: str, target: str) -> bool:
    """Evaluate a `cfg(...)` predicate list against one supported target."""
    expr = expr.strip()
    inner = _unwrap_cfg_call(expr, "not")
    if inner is not None:
        return not cfg_enabled(inner, target)
    inner = _unwrap_cfg_call(expr, "any")
    if inner is not None:
        return any(cfg_enabled(arg, target) for arg in _split_cfg_args(inner))
    inner = _unwrap_cfg_call(expr, "all")
    if inner is not None:
        return all(cfg_enabled(arg, target) for arg in _split_cfg_args(inner))
    match = re.fullmatch(r'target_os\s*=\s*"([^"]+)"', expr)
    if match:
        return match.group(1) == target or (
            target == "wasm32" and match.group(1) == "emscripten"
        )
    match = re.fullmatch(r'target_arch\s*=\s*"([^"]+)"', expr)
    if match:
        return match.group(1) == target
    match = re.fullmatch(r'target_family\s*=\s*"([^"]+)"', expr)
    if match:
        family = match.group(1)
        if family == "unix":
            return target in {"linux", "macos", "android", "ios"}
        if family == "windows":
            return target == "windows"
        return target == "wasm32" and family == "wasm"
    if expr == "unix":
        return target in {"linux", "macos", "android", "ios"}
    if expr == "windows":
        return target == "windows"
    if expr == "test":
        return False
    # Unknown predicates (e.g. feature flags) are kept so evidence is not lost.
    return True


def _cfg_attr_end(text: str, start: int) -> int:
    bracket_depth = 0
    pos = start
    while pos < len(text):
        if text[pos] == "[":
            bracket_depth += 1
        elif text[pos] == "]":
            bracket_depth -= 1
            if bracket_depth == 0:
                return pos + 1
        pos += 1
    return len(text)


def _item_end(text: str, pos: int) -> int:
    """Index just past the item/statement that follows an attribute."""
    cursor = pos
    while True:
        while cursor < len(text) and text[cursor].isspace():
            cursor += 1
        if text.startswith("#[", cursor):
            cursor = _cfg_attr_end(text, cursor)
            continue
        break
    depth = 0
    while cursor < len(text):
        ch = text[cursor]
        if ch in "([{":
            depth += 1
        elif ch in ")]}":
            depth -= 1
            if depth == 0 and ch == "}":
                return cursor + 1
            if depth < 0:
                return cursor
        elif ch == ";" and depth == 0:
            return cursor + 1
        cursor += 1
    return cursor


def active_text(text: str, target: str) -> str:
    """Return `text` with items whose `#[cfg(...)]` is false for `target` removed."""
    chunks: list[str] = []
    index = 0
    while True:
        start = text.find("#[cfg(", index)
        if start == -1:
            break
        if text.startswith("#![cfg(", start):
            # Inner attribute handled by `module_cfg_enabled`.
            index = start + 4
            continue
        attr_end = _cfg_attr_end(text, start)
        body = text[start + len("#[cfg(") : attr_end - 2]
        chunks.append(text[index:start])
        if cfg_enabled(body, target):
            index = attr_end
        else:
            index = _item_end(text, attr_end)
    chunks.append(text[index:])
    return "".join(chunks)


def module_cfg_enabled(text: str, target: str) -> bool:
    """Check file-level inner `#![cfg(...)]` attributes."""
    for match in re.finditer(r"#!\[cfg\(", text):
        attr_end = _cfg_attr_end(text, match.start())
        body = text[match.start() + len("#![cfg(") : attr_end - 2]
        if not cfg_enabled(body, target):
            return False
    return True


def strip_comments(text: str) -> str:
    """Blank comments and string literals so prose/scripts cannot count as evidence."""
    out: list[str] = []
    index = 0
    length = len(text)
    while index < length:
        ch = text[index]
        if ch == "/" and index + 1 < length and text[index + 1] == "/":
            newline = text.find("\n", index)
            index = length if newline == -1 else newline
        elif ch == "/" and index + 1 < length and text[index + 1] == "*":
            depth = 1
            index += 2
            while index < length and depth:
                if text.startswith("/*", index):
                    depth += 1
                    index += 2
                elif text.startswith("*/", index):
                    depth -= 1
                    index += 2
                else:
                    index += 1
            out.append(" ")
        elif ch == "r" and index + 1 < length and (
            text[index + 1] == '"' or text[index + 1] == "#"
        ):
            cursor = index + 1
            hashes = 0
            while cursor < length and text[cursor] == "#":
                hashes += 1
                cursor += 1
            if cursor < length and text[cursor] == '"':
                closing = '"' + "#" * hashes
                end = text.find(closing, cursor + 1)
                index = length if end == -1 else end + len(closing)
                out.append('""')
                continue
            out.append(ch)
            index += 1
        elif ch == '"':
            index += 1
            while index < length:
                if text[index] == "\\" and index + 1 < length:
                    index += 2
                elif text[index] == '"':
                    index += 1
                    break
                else:
                    index += 1
            out.append('""')
        elif ch == "'" and index + 2 < length and (
            text[index + 2] == "'" or text[index + 1] == "\\"
        ):
            index += 3
            if index < length and text[index - 2] == "\\":
                while index < length and text[index] != "'":
                    index += 1
                index += 1
            out.append("''")
        else:
            out.append(ch)
            index += 1
    return "".join(out)


def classify(text: str, target: str, module: str | None = None) -> str:
    if module is not None:
        scope = MODULE_TARGET_SCOPES.get(module)
        if scope is not None and target not in scope:
            return "stub"
    if not module_cfg_enabled(text, target):
        return "stub"
    active = strip_comments(active_text(text, target))
    if NATIVE_RE.search(active):
        return "native"
    if target in CLI_TARGETS and CLI_RE.search(active):
        return "cli"
    if BRIDGE_RE.search(active):
        return "bridge"
    return "stub"


def build_matrix(root: Path) -> dict:
    modules = module_sources(root)
    entries = {}
    for module in sorted(modules):
        info = modules[module]
        text = info["text"]
        entries[module] = {
            "noop_backends": sorted(set(re.findall(r"struct\s+(Noop[A-Za-z0-9_]*Backend)", text))),
            "targets": {target: classify(text, target, module) for target in TARGETS},
            "unit_tests": info["unit_tests"],
        }
    return {
        "schema": "ameui.platform-capability-matrix.v1",
        "generated_by": "scripts/generate_platform_matrix.py",
        "statuses": {
            "native": "direct native API (JNI / ObjC / Win32 / X11 / D-Bus / Wasm)",
            "cli": "OS tooling fallback via Command::new",
            "bridge": "host-registered adapter; explicit unsupported until registered",
            "stub": "Noop*Backend only",
        },
        "targets": list(TARGETS),
        "modules": entries,
    }


def render_table(matrix: dict) -> str:
    lines = [
        MARKER_START,
        "<!-- Generated by scripts/generate_platform_matrix.py; do not edit by hand. -->",
        "",
        "| Module | Linux | macOS | Windows | Android | iOS | Wasm | Unit tests |",
        "| --- | --- | --- | --- | --- | --- | --- | --- |",
    ]
    for module, entry in matrix["modules"].items():
        cells = [entry["targets"][target] for target in TARGETS]
        tests = "yes" if entry["unit_tests"] else "no"
        lines.append(f"| `{module}` | " + " | ".join(cells) + f" | {tests} |")
    tier1_rows = []
    for label, module in TIER1:
        if module is None:
            tier1_rows.append(f"| {label} | — | not a `Noop*Backend` module; see dedicated docs |")
            continue
        entry = matrix["modules"].get(module)
        if entry is None:
            tier1_rows.append(f"| {label} | `{module}` | missing from matrix |")
            continue
        summary = ", ".join(f"{target}={entry['targets'][target]}" for target in TARGETS)
        tier1_rows.append(f"| {label} | `{module}` | {summary} |")
    lines += [
        "",
        "### Tier-1 dogfooding APIs",
        "",
        "| Capability | Module | Status across targets |",
        "| --- | --- | --- |",
        *tier1_rows,
        "",
        MARKER_END,
    ]
    return "\n".join(lines)


def render_json(matrix: dict) -> str:
    return json.dumps(matrix, indent=2, sort_keys=False) + "\n"


def embedding_with_table(path: Path, table: str) -> str:
    current = path.read_text(encoding="utf-8")
    if MARKER_START in current and MARKER_END in current:
        start = current.index(MARKER_START)
        end = current.index(MARKER_END) + len(MARKER_END)
        return current[:start] + table + current[end:]
    marker = "## Contract stability"
    section = (
        "## Platform capability matrix\n\n"
        "This table is generated from source evidence by\n"
        "`scripts/generate_platform_matrix.py` and enforced by\n"
        "`tests/platform_matrix.rs`. The machine-readable manifest lives in\n"
        "[platform-matrix.json](platform-matrix.json).\n\n"
        f"{table}\n\n"
    )
    if marker in current:
        return current.replace(marker, section + marker, 1)
    if not current.endswith("\n"):
        current += "\n"
    return current + "\n" + section


def main(argv: list[str] | None = None) -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--root", default=".", help="repository root to scan")
    parser.add_argument(
        "--check",
        action="store_true",
        help="verify the committed manifest/table match the sources",
    )
    args = parser.parse_args(argv)
    root = Path(args.root)
    matrix = build_matrix(root)
    json_text = render_json(matrix)
    json_path = root / "docs" / "platform-matrix.json"
    embedding_path = root / "docs" / "platform-embedding.md"
    updated_embedding = embedding_with_table(embedding_path, render_table(matrix))

    if args.check:
        drift = []
        if not json_path.exists() or json_path.read_text(encoding="utf-8") != json_text:
            drift.append("docs/platform-matrix.json")
        if embedding_path.read_text(encoding="utf-8") != updated_embedding:
            drift.append("docs/platform-embedding.md")
        if drift:
            print(
                "platform matrix is stale; run scripts/generate_platform_matrix.py: "
                + ", ".join(drift),
                file=sys.stderr,
            )
            return 1
        print(f"platform matrix: PASS ({len(matrix['modules'])} modules)")
        return 0

    json_path.write_text(json_text, encoding="utf-8")
    embedding_path.write_text(updated_embedding, encoding="utf-8")
    print(f"wrote {json_path} and {embedding_path} ({len(matrix['modules'])} modules)")
    return 0


if __name__ == "__main__":
    sys.exit(main())
