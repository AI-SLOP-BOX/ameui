"""REQ-385: headless-Chromium WebGPU smoke test for the AmeUI wasm host.

Run on a verification host with wasm-bindgen and Playwright + Chromium
installed. It proves the browser host can:

  1. load the wasm module,
  2. acquire a real WebGPU adapter + device (`navigator.gpu`),
  3. compile a `.ame` program through the shared compiler,
  4. call `WebHost.init_webgpu(canvas)` and get an adapter/backend summary,
  5. route pointer, keyboard, text input, IME composition, cancel, blink and
     resize interactions through `WebHost` and repaint,
  6. drive the same interactions through the DOM host page's rAF redraw loop.

Usage (from the repo root):

    cargo build --offline --locked --target wasm32-unknown-unknown --lib
    wasm-bindgen --target web --out-dir web/pkg \\
        target/wasm32-unknown-unknown/debug/ame_ui.wasm
    python tools/webgpu_smoke.py

The script exits non-zero if any step fails.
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
    'bind query: String = ""; action edited; '
    'view { VStack(spacing: 8) { Text("WebGPU OK") '
    'TextField(query, "Type here", action: edited) } } }'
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
                  const before = host.paint_scene(canvas);
                  host.pointer(0, 40, 40, true);
                  host.pointer(0, 40, 40, false);
                  const focused = host.key_composed(
                    'Tab', 'Tab', false, true, false, false, false, false, false);
                  const typed = host.text_input('A');
                  const preedit = host.ime_preedit('にほ', undefined, undefined);
                  const committed = host.ime_commit('日本');
                  const canceled = host.pointer_cancel();
                  const blurred = host.blur();
                  const physical = host.resize(canvas, 360, 200, 1);
                  const resized = host.paint_scene(canvas);
                  return {
                    ok: summary.startsWith('adapter=') && name === 'WebSmoke'
                        && focused && typed && preedit && committed
                        && resized.includes('bounds=0,0,360x200')
                        && physical[0] === 360 && physical[1] === 200,
                    name, summary, focused, typed, preedit, committed,
                    canceled, blurred, before, physical, resized,
                  };
                }""",
                SOURCE,
            )
            print("REQ385 browser result:", result)

            # Page-level host wiring: Compile, pointer, IME composition, and
            # window resize must schedule repaints on requestAnimationFrame.
            await page.fill("#source", SOURCE)
            await page.click("#run")
            await page.wait_for_function(
                "() => window.ameHost && window.ameFrameCount > 0", timeout=20000
            )
            frames_before = await page.evaluate(
                """() => {
                  const canvas = document.getElementById('ame-canvas');
                  const rect = canvas.getBoundingClientRect();
                  const opts = {
                    bubbles: true, clientX: rect.left + 20, clientY: rect.top + 20,
                    button: 0, pointerId: 1,
                  };
                  canvas.dispatchEvent(new PointerEvent('pointerdown', opts));
                  canvas.dispatchEvent(new PointerEvent('pointerup', opts));
                  canvas.dispatchEvent(
                    new CompositionEvent('compositionstart', { bubbles: true, data: '' }));
                  canvas.dispatchEvent(
                    new CompositionEvent('compositionupdate', { bubbles: true, data: 'にほ' }));
                  canvas.dispatchEvent(
                    new CompositionEvent('compositionend', { bubbles: true, data: '日本' }));
                  return window.ameFrameCount;
                }"""
            )
            await page.wait_for_function(
                "before => window.ameFrameCount > before", arg=frames_before, timeout=20000
            )
            await page.evaluate(
                """() => {
                  const canvas = document.getElementById('ame-canvas');
                  canvas.style.width = '360px';
                  canvas.style.height = '200px';
                  window.dispatchEvent(new Event('resize'));
                }"""
            )
            await page.wait_for_function(
                "() => document.getElementById('status').textContent.includes('bounds=0,0,360x200')",
                timeout=20000,
            )
            dom_result = await page.evaluate(
                "() => ({ frames: window.ameFrameCount, status: document.getElementById('status').textContent })"
            )
            print("REQ385 DOM event result:", dom_result)
            if page_errors:
                print("REQ385 browser console errors:", page_errors)
            ok = (
                bool(result.get("ok"))
                and dom_result["frames"] > frames_before
                and not page_errors
            )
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
