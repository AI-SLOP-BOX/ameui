# AmeUI Python frontend

Stdlib-only Python builders and a JSON Lines host client for AmeUI
(package `ame-ui`, Python 3.10+).

- `ame_ui` builders (`vstack`, `text`, `asset_image`, …) assign ephemeral
  routing IDs and structural slot identities and serialize the shared view tree
- `JsonHost` owns a native host subprocess and exchanges validated JSONL
  records (`send_tree`, `send_theme`, `send_binding`, `send_asset`, `fail_asset`)
- Shared validation for trees, ready handshakes, and asset responses

## Quickstart

```python
from ame_ui import JsonHost, build_tree, text

host = JsonHost(["./json_host", "--headless"])
try:
    host.send_tree(build_tree(text("Hello from Python")))
    events = host.events()
    print(next(events))                  # {"type": "ready", ...}
    print(next(events))                  # {"type": "headless_frame", ...}
    host.send_theme("dark", "#E98245")   # optional host protocol v10 accent
finally:
    host.close()
```

## Tests and smoke

Run the Python frontend test suite:

```sh
python3 -B -m unittest discover -s python/tests -v
```

Run the native examples (build the shared host executable first):

```sh
cargo build --example json_host
python3 examples/python_ame_program.py   # Python-owned bindings on a .ame screen
python3 examples/python_notes.py         # Notes reference app
python3 examples/python_asset_gallery.py # Python-owned image provider
```

The Python-to-Rust round trip against the real headless runtime is covered by
`cargo test --test python_host_e2e`.

Install the package locally with `python3 -m pip install ./python` (or build a
wheel with `python3 -m pip wheel --no-deps --wheel-dir dist ./python`).

## Version and stability

- Host protocol **v10**, ViewTree schema **v80**. Constants
  `HOST_PROTOCOL_VERSION` / `TREE_VERSION` are exported from `ame_ui` and
  checked by `scripts/check_adapter_versions.py`.
- Early integration contract, not a compatibility promise: the package is
  pre-1.0 (`0.1.0`) and may change between `0.y` releases. See
  [`docs/stability-policy.md`](../docs/stability-policy.md) and
  [`docs/host-adapters.md`](../docs/host-adapters.md).
