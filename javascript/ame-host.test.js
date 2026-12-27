import assert from "node:assert/strict";
import { once } from "node:events";
import { mkdtemp, writeFile, rm } from "node:fs/promises";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { AmeHost, PROTOCOL_VERSION, TREE_VERSION } from "./ame-host.js";

test("host sends a tree, validates versions, and exchanges a theme update", async () => {
  const directory = await mkdtemp(join(tmpdir(), "ame-js-host-"));
  const helper = join(directory, "helper.mjs");
  await writeFile(
    helper,
    `import readline from 'node:readline';\n` +
      `const input = readline.createInterface({input: process.stdin});\n` +
      `let first = true;\n` +
      `input.on('line', line => {\n` +
      ` const record = JSON.parse(line);\n` +
      ` if (first) { first = false; if (record.version !== ${TREE_VERSION}) process.exit(4);\n` +
      `  console.log(JSON.stringify({type:'ready',protocol_version:${PROTOCOL_VERSION},tree_version:${TREE_VERSION}}));\n` +
      `  console.log(JSON.stringify({type:'headless_frame',theme:'light'})); return; }\n` +
	      ` if (record.type === 'set_theme') console.log(JSON.stringify({type:'headless_frame',theme:record.theme,accent:record.accent ?? null}));\n` +
      `});\n`,
  );
  const host = await AmeHost.start([process.execPath, helper], {
    version: TREE_VERSION,
    root: { id: 0, identity: { segments: [] }, kind: { type: "text", value: "JS host" }, children: [] },
  });
  try {
    assert.equal((await host.next()).type, "headless_frame");
    await host.sendTheme("dark");
    assert.equal((await host.next()).theme, "dark");
    // Host protocol v10: the optional accent must reach the runtime verbatim.
    await host.sendTheme("dark", "#E98245");
    const accented = await host.next();
    assert.equal(accented.theme, "dark");
    assert.equal(accented.accent, "#E98245");
    await assert.rejects(
      () => host.sendTheme("dark", "#ABC"),
      /accent must be '#RRGGBB'/,
    );
  } finally {
    await host.close();
    await rm(directory, { recursive: true, force: true });
  }
});

test("program host sends typed binding updates", async () => {
  const directory = await mkdtemp(join(tmpdir(), "ame-js-program-"));
  const helper = join(directory, "helper.mjs");
  await writeFile(
    helper,
    `import readline from 'node:readline';\n` +
      `const input = readline.createInterface({input: process.stdin});\n` +
      `console.log(JSON.stringify({type:'ready',protocol_version:${PROTOCOL_VERSION},tree_version:${TREE_VERSION}}));\n` +
      `console.log(JSON.stringify({type:'headless_frame'}));\n` +
      `input.on('line', line => { const r=JSON.parse(line);\n` +
      ` if(r.type==='set_binding') { console.log(JSON.stringify({type:'binding_updated',name:r.name,value:r.value}));\n` +
      ` console.log(JSON.stringify({type:'headless_frame'})); } });\n`,
  );
  const host = await AmeHost.startProgram([process.execPath, helper]);
  try {
    assert.equal((await host.next()).type, "headless_frame");
    await host.sendBinding("query", "東京");
    const updated = await host.next();
    assert.equal(updated.type, "binding_updated");
    assert.equal(updated.value, "東京");
    assert.equal((await host.next()).type, "headless_frame");
    await host.sendBinding("subtitle", null);
    const optionalUpdate = await host.next();
    assert.equal(optionalUpdate.type, "binding_updated");
    assert.equal(optionalUpdate.value, null);
    assert.equal((await host.next()).type, "headless_frame");
  } finally {
    await host.close();
    await rm(directory, { recursive: true, force: true });
  }
});

test("missing executable rejects startProgram and start promises cleanly (#1520)", async () => {
  await assert.rejects(
    () => AmeHost.startProgram(["/nonexistent/ame-ui-host"]),
    /ENOENT/,
  );
  await assert.rejects(
    () =>
      AmeHost.start(["/nonexistent/ame-ui-host"], {
        version: TREE_VERSION,
        root: { id: 0, identity: { segments: [] }, kind: { type: "text", value: "missing" }, children: [] },
      }),
    /ENOENT/,
  );
});

test("close settles immediately after child exited by signal (#1521)", async () => {
  const script = `console.log(JSON.stringify({type:'ready',protocol_version:${PROTOCOL_VERSION},tree_version:${TREE_VERSION}})); process.stdin.resume();`;
  const host = await AmeHost.startProgram([process.execPath, "-e", script]);
  const exited = once(host.child, "exit");
  host.child.kill("SIGTERM");
  await exited;
  await assert.rejects(() => host.close(), /signal SIGTERM/);
});

test("sendAsset accepts protocol v10 image/gif and rejects unsupported MIME (#1523)", async () => {
  const script =
    `import readline from 'node:readline';\n` +
    `console.log(JSON.stringify({type:'ready',protocol_version:${PROTOCOL_VERSION},tree_version:${TREE_VERSION}}));\n` +
    `const rl = readline.createInterface({input: process.stdin});\n` +
    `rl.on('line', line => { const r = JSON.parse(line); if (r.type === 'asset_response') console.log(JSON.stringify(r)); });\n`;
  const directory = await mkdtemp(join(tmpdir(), "ame-js-gif-"));
  const helper = join(directory, "helper.mjs");
  await writeFile(helper, script);
  const host = await AmeHost.startProgram([process.execPath, helper]);
  try {
    const gif = Buffer.from(
      "R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7",
      "base64",
    );
    await host.sendAsset("gif", 1, "image/gif", gif);
    const echoed = await host.next();
    assert.equal(echoed.type, "asset_response");
    assert.equal(echoed.mime, "image/gif");
    assert.equal(echoed.data, gif.toString("base64"));
    await assert.rejects(
      () => host.sendAsset("bmp", 1, "image/bmp", gif),
      /unsupported Ame asset MIME type image\/bmp/,
    );
  } finally {
    await host.close();
    await rm(directory, { recursive: true, force: true });
  }
});
