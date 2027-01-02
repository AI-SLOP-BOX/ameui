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
            head = rel.parts[0]
            module = head[:-3] if head.endswith(".rs") else head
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


def cfg_blocks(text: str, target: str) -> str:
    """Concatenate the items guarded by a positive cfg for `target`.

    Handles the common `#[cfg(...)]` attribute forms by mirroring parens and
    then taking the balanced `{...}` item that follows. `cfg(not(...))`
    attributes are ignored because they exclude the target.
    """
    pattern = re.compile(TARGET_PATTERNS[target])
    chunks = []
    index = 0
    while True:
        start = text.find("#[cfg(", index)
        if start == -1:
            break
        open_paren = text.find("(", start)
        depth = 0
        pos = open_paren
        while pos < len(text):
            ch = text[pos]
            if ch == "(":
                depth += 1
            elif ch == ")":
                depth -= 1
                if depth == 0:
                    break
            pos += 1
        attr = text[start : pos + 1]
        index = pos + 1
        if not pattern.search(attr) or re.match(r"#\[cfg\(\s*not\s*\(", attr):
            continue
        cursor = index
        while cursor < len(text) and text[cursor].isspace():
            cursor += 1
        if cursor < len(text) and text[cursor] == "#":
            # Another attribute follows; skip to the next attribute line.
            cursor = index
        brace = text.find("{", cursor)
        if brace == -1:
            continue
        depth = 0
        end = brace
        while end < len(text):
            if text[end] == "{":
                depth += 1
            elif text[end] == "}":
                depth -= 1
                if depth == 0:
                    break
            end += 1
        chunks.append(text[cursor : end + 1])
        index = end + 1
    return "\n".join(chunks)


def classify(text: str, target: str) -> str:
    guarded = cfg_blocks(text, target)
    native = NATIVE_RE.search(guarded) is not None
    cli = CLI_RE.search(guarded) is not None
    if native:
        return "native"
    if cli:
        return "cli"
    if BRIDGE_RE.search(text):
        return "bridge"
    if (
        target != "wasm32"
        and CLI_RE.search(text)
        and not any(re.search(pattern, text) for pattern in TARGET_PATTERNS.values())
    ):
        return "cli"
    return "stub"


def build_matrix(root: Path) -> dict:
    modules = module_sources(root)
    entries = {}
    for module in sorted(modules):
        info = modules[module]
        text = info["text"]
        entries[module] = {
            "noop_backends": sorted(set(re.findall(r"struct\s+(Noop[A-Za-z0-9_]*Backend)", text))),
            "targets": {target: classify(text, target) for target in TARGETS},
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
