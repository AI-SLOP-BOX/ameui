"""Synchronous JSON Lines client for an Ame UI native host process."""

from __future__ import annotations

import json
import subprocess
from collections.abc import Iterator, Sequence
from typing import Any

from . import (
    HostProtocolError,
    View,
    build_tree,
    dump_tree,
    theme_update,
    validate_ready,
)


class JsonHost:
    """Own a native host subprocess and exchange validated JSONL records.

    The executable is supplied by the application, so packaged applications
    can choose their own host discovery and update strategy. Host diagnostics
    inherit stderr; stdout is consumed exclusively as protocol data.
    """

    def __init__(self, command: Sequence[str]):
        if not command:
            raise ValueError("host command must not be empty")
        self._process = subprocess.Popen(
            list(command),
            stdin=subprocess.PIPE,
            stdout=subprocess.PIPE,
            text=True,
            encoding="utf-8",
            bufsize=1,
        )
        self._ready = False

    @property
    def returncode(self) -> int | None:
        """Return the host exit code, or ``None`` while it is running."""
        return self._process.poll()

    def send_tree(self, tree: View | dict[str, Any]) -> None:
        """Build or validate a shared tree and send it as one JSONL record."""
        payload = build_tree(tree) if isinstance(tree, View) else tree
        self._write(dump_tree(payload))

    def send_theme(self, theme: str) -> None:
        """Update the host's semantic light or dark appearance."""
        self._write(theme_update(theme))

    def events(self) -> Iterator[dict[str, Any]]:
        """Yield decoded protocol events, validating the initial ready record."""
        stream = self._process.stdout
        if stream is None:
            raise RuntimeError("host stdout is unavailable")
        for line_number, line in enumerate(stream, start=1):
            try:
                record = json.loads(line)
            except json.JSONDecodeError as error:
                raise HostProtocolError(
                    f"host emitted invalid JSON on stdout line {line_number}: {error}"
                ) from error
            if not isinstance(record, dict):
                raise HostProtocolError(
                    f"host event on stdout line {line_number} must be an object"
                )
            if not self._ready:
                validate_ready(record)
                self._ready = True
            yield record
        if not self._ready:
            raise HostProtocolError("host closed stdout before its ready record")
        code = self._process.poll()
        if code not in (None, 0):
            raise RuntimeError(f"Ame UI host exited with status {code}")

    def close(self) -> None:
        """Ask the host to exit by closing stdin, then terminate if necessary."""
        stream = self._process.stdin
        if stream is not None and not stream.closed:
            try:
                stream.close()
            except BrokenPipeError:
                pass
        try:
            self._process.wait(timeout=2)
        except subprocess.TimeoutExpired:
            self._process.terminate()
            try:
                self._process.wait(timeout=2)
            except subprocess.TimeoutExpired:
                self._process.kill()
                self._process.wait()
        output = self._process.stdout
        if output is not None and not output.closed:
            output.close()

    def __enter__(self) -> JsonHost:
        return self

    def __exit__(self, _kind: Any, _value: Any, _traceback: Any) -> None:
        self.close()

    def _write(self, line: str) -> None:
        stream = self._process.stdin
        if stream is None or stream.closed:
            raise RuntimeError("Ame UI host input is closed")
        if self._process.poll() is not None:
            raise RuntimeError(
                f"Ame UI host exited before accepting an update "
                f"(status {self._process.returncode})"
            )
        try:
            stream.write(line + "\n")
            stream.flush()
        except BrokenPipeError as error:
            raise RuntimeError(
                f"Ame UI host closed its input (status {self._process.poll()})"
            ) from error
