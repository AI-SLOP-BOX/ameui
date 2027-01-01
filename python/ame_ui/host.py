"""Synchronous JSON Lines client for an Ame UI native host process."""

from __future__ import annotations

import json


def _reject_non_finite(token: str) -> None:
    raise ValueError(f"non-finite JSON constant not allowed: {token}")
import math
import re
import subprocess
from collections.abc import Iterator, Sequence
from typing import Any

from . import (
    HostProtocolError,
    View,
    asset_error_response,
    asset_response,
    build_tree,
    dump_tree,
    theme_update,
    validate_ready,
)


MAX_RECORD_BYTES = 8 * 1024 * 1024
MAX_VALUE_DEPTH = 128
MAX_BINDING_NAME_CHARS = 128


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

    def send_theme(self, theme: str, accent: str | None = None) -> None:
        """Update the light/dark appearance with an optional v10 #RRGGBB accent."""
        self._write(theme_update(theme, accent))

    def send_binding(self, name: str, value: Any) -> None:
        """Update a typed binding declared by a running `.ame` program."""
        if not isinstance(name, str) or not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", name):
            raise ValueError("binding name must be an Ame identifier")
        if len(name) > MAX_BINDING_NAME_CHARS:
            raise ValueError("binding name must contain at most 128 characters")
        _validate_binding_value(value)
        self._write(json.dumps(
            {"type": "set_binding", "name": name, "value": value},
            ensure_ascii=False,
            separators=(",", ":"),
        ))

    def send_asset(self, asset_id: str, revision: int, mime: str, data: bytes) -> None:
        """Return app-owned image bytes for a requested opaque asset identity."""
        self._write(json.dumps(asset_response(asset_id, revision, mime, data), separators=(",", ":"), allow_nan=False))

    def fail_asset(self, asset_id: str, revision: int, message: str) -> None:
        """Return a recoverable asset lookup/decode error to the renderer."""
        self._write(json.dumps(asset_error_response(asset_id, revision, message), separators=(",", ":"), allow_nan=False))

    def events(self) -> Iterator[dict[str, Any]]:
        """Yield decoded protocol events, validating the initial ready record."""
        stream = self._process.stdout
        if stream is None:
            raise RuntimeError("host stdout is unavailable")
        line_number = 0
        while True:
            raw = stream.readline(MAX_RECORD_BYTES + 2)
            if not raw:
                break
            line_number += 1
            if raw.endswith(b"\n"):
                raw = raw[:-1]
                if raw.endswith(b"\r"):
                    raw = raw[:-1]
            if len(raw) > MAX_RECORD_BYTES:
                raise HostProtocolError(
                    f"host event on stdout line {line_number} exceeded {MAX_RECORD_BYTES} bytes"
                )
            try:
                line = raw.decode("utf-8")
            except UnicodeDecodeError as error:
                raise HostProtocolError(
                    f"host emitted invalid UTF-8 on stdout line {line_number}: {error}"
                ) from error
            try:
                record = json.loads(line, parse_constant=_reject_non_finite)
            except ValueError as error:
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
        payload = (line + "\n").encode("utf-8")
        if len(payload) - 1 > MAX_RECORD_BYTES:
            raise ValueError(f"Ame protocol record exceeded {MAX_RECORD_BYTES} bytes")
        try:
            stream.write(payload)
            stream.flush()
        except BrokenPipeError as error:
            raise RuntimeError(
                f"Ame UI host closed its input (status {self._process.poll()})"
            ) from error


def _validate_binding_value(
    value: Any, depth: int = 0, ancestors: set[int] | None = None
) -> None:
    if value is None:
        return
    if isinstance(value, bool) or isinstance(value, str):
        return
    if isinstance(value, int):
        if abs(value) <= 9_007_199_254_740_991:
            return
        raise ValueError("Ame binding integers must be cross-language safe")
    if isinstance(value, float):
        if math.isfinite(value):
            return
        raise ValueError("Ame binding floats must be finite")
    if isinstance(value, list) or (isinstance(value, dict) and all(isinstance(key, str) for key in value)):
        if depth >= MAX_VALUE_DEPTH:
            raise ValueError("Ame binding value is nested too deeply")
        if ancestors is None:
            ancestors = set()
        identity = id(value)
        if identity in ancestors:
            raise ValueError("Ame binding value must not contain cycles")
        ancestors.add(identity)
        try:
            items = value if isinstance(value, list) else value.values()
            for item in items:
                _validate_binding_value(item, depth + 1, ancestors)
        finally:
            ancestors.discard(identity)
        return
    raise ValueError("unsupported Ame binding value")
