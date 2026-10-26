"""Locate the already-built native host for Python frontend examples."""

from __future__ import annotations

import os
from pathlib import Path


def host_command(root: Path) -> list[str]:
    """Return a runnable host path, honoring AME_UI_HOST for packaged builds."""
    configured = os.environ.get("AME_UI_HOST")
    if configured:
        executable = Path(configured).expanduser()
        if executable.is_file():
            return [str(executable)]
        raise FileNotFoundError(f"AME_UI_HOST does not point to a file: {executable}")

    executable_name = "json_host.exe" if os.name == "nt" else "json_host"
    profile = os.environ.get("AME_UI_PROFILE", "debug")
    executable = root / "target" / profile / "examples" / executable_name
    if executable.is_file():
        return [str(executable)]
    raise FileNotFoundError(
        f"Ame UI native host not found at {executable}. Build it once with "
        "`cargo build --example json_host`, or set AME_UI_HOST to its path."
    )
