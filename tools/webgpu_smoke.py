"""REQ-385: headless-Chromium WebGPU smoke test for the AmeUI wasm host.

Run on the Linux verification host (192.168.0.21), where wasm-bindgen 0.2.129
and Playwright + Chromium are installed. It proves the browser host can:

  1. load the wasm module,
  2. acquire a real WebGPU adapter + device (`navigator.gpu`),
  3. compile a `.ame` program through the shared compiler,
  4. call `WebHost.init_webgpu(canvas)` and get an adapter/backend summary.

Usage (from the repo root on the verification host):

    cargo build --offline --locked --target wasm32-unknown-unknown --lib
    ~/.cargo/bin/wasm-bindgen --target web --out-dir web/pkg \\
        target/wasm32-unknown-unknown/debug/ame_ui.wasm
    ~/.venvs/playwright/bin/python tools/webgpu_smoke.py

The script exits non-zero if any step fails. It is intentionally NOT part of
the normal CI suite because CI has no browser; the Rust pin in
`src/web_host_test.rs` guards the wiring on CI instead.
"""

import argparse
import asyncio
import functools
import http.server
import sys
import threading
from pathlib import Path

from playwright.async_api import async_playwright

WEB = Path(__file__).resolve().parents[1] / "web"
SOURCE = (
    'app WebSmoke { window { title: "W" size: 320, 200 min_size: 240, 160 } '
    'view { Text("WebGPU OK") } }'
)


async def run(engine: str = "chromium") -> bool:
    handler = functools.partial(http.server.SimpleHTTPRequestHandler, directory=str(WEB))
    server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), handler)
    port = server.server_address[1]
    threading.Thread(target=server.serve_forever, daemon=True).start()
    ok = False
    try:
        async with async_playwright() as playwright:
            if engine == "firefox":
                browser = await playwright.firefox.launch(
                    headless=True,
                    firefox_user_prefs={
                        "dom.webgpu.enabled": True,
                        "gfx.webgpu.ignore-blocklist": True,
                    },
                )
            else:
                browser = await playwright.chromium.launch(
                    headless=True,
                    args=[
                        "--enable-unsafe-webgpu",
                        "--use-angle=swiftshader",
                        "--no-sandbox",
                    ],
                )
            page = await browser.new_page()
            page_errors = []
            page.on("pageerror", lambda exc: page_errors.append(str(exc)))
            page.on(
                "console",
                lambda msg: page_errors.append(msg.text)
                if msg.type == "error" or "AMEUI PANIC:" in msg.text
                else None,
            )
            page.set_default_timeout(20000)
            await page.goto(
                f"http://127.0.0.1:{port}/index.html",
                wait_until="domcontentloaded",
                timeout=20000,
            )
            result = await page.evaluate(
                """async (source) => {
                  const mod = await import('/pkg/ame_ui.js');
                  await mod.default();
                  const canvas = document.getElementById('ame-canvas');
                  const raw = await navigator.gpu.requestAdapter();
                  if (!raw) return { step: 'raw adapter', ok: false };
                  const device = await raw.requestDevice();
                  if (!device) return { step: 'raw device', ok: false };
                  const name = mod.compile_program('web_smoke.ame', source);
                  const host = new mod.WebHost('web_smoke.ame', source, 1);
                  const timeout = new Promise((_, reject) =>
                    setTimeout(() => reject(new Error('init_webgpu timeout')), 20000));
                  const summary = await Promise.race([host.init_webgpu(canvas), timeout]);
                  host.pointer(0, 40, 40, true);
                  host.pointer(0, 40, 40, false);
                  return {
                    ok: summary.startsWith('adapter=') && name === 'WebSmoke',
                    name, summary,
                  };
                }""",
                SOURCE,
            )
            print("REQ385 browser result:", result)
            if page_errors:
                print("REQ385 browser console errors:", page_errors)
            ok = bool(result.get("ok")) and not page_errors
            await browser.close()
    finally:
        server.shutdown()
    return ok


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description="REQ-385 WebGPU browser smoke test")
    parser.add_argument(
        "--gecko", "--firefox", action="store_true", help="Run against Firefox/Gecko instead of Chromium"
    )
    args = parser.parse_args()
    engine = "firefox" if args.gecko else "chromium"
    ok = asyncio.run(run(engine=engine))
    sys.exit(0 if ok else 1)
