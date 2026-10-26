import { AmeHost } from "./ame-host.js";
import assert from "node:assert/strict";

const [hostExecutable, sourcePath] = process.argv.slice(2);
if (!hostExecutable || !sourcePath) {
  console.error("usage: node example.mjs JSON_HOST APP.ame");
  process.exit(2);
}
const host = await AmeHost.startProgram([hostExecutable, "--ame", sourcePath, "--headless"]);
try {
  console.log((await host.next()).type);
  await host.sendBinding("query", "東京");
  const textUpdate = await host.next();
  if (textUpdate.type !== "binding_updated" || textUpdate.value !== "東京") {
    throw new Error(`typed query binding failed: ${JSON.stringify(textUpdate)}`);
  }
  console.log("typed query binding accepted");
  await host.next();
  await host.sendTheme("dark");
  const themed = await host.next();
  if (themed.theme !== "dark") throw new Error("host did not apply the dark theme");
  console.log("dark theme applied by JavaScript host");
  await host.sendBinding("include_archived", true);
  const boolUpdate = await host.next();
  if (boolUpdate.type !== "binding_updated" || boolUpdate.value !== true) {
    throw new Error(`typed boolean binding failed: ${JSON.stringify(boolUpdate)}`);
  }
  console.log("typed boolean binding accepted");
  await host.next();
  await host.sendBinding("query", false);
  const rejected = await host.next();
  if (rejected.type !== "error" || rejected.binding !== "query") {
    throw new Error(`type mismatch was not rejected: ${JSON.stringify(rejected)}`);
  }
  console.log("binding type mismatch rejected by Rust runtime");

  for (const name of ["maybe_count", "maybe_zoom", "maybe_enabled", "maybe_label"]) {
    await assertBinding(host, name, null);
  }
  await assertBinding(host, "maybe_count", 42);
  // JavaScript serializes 1.0 as the integer token 1. The .ame Float? type
  // must preserve the intended binding type at the runtime boundary.
  await assertBinding(host, "maybe_zoom", 1);
  await assertBinding(host, "maybe_enabled", true);
  await assertBinding(host, "maybe_label", "東京");
  console.log("optional scalar null and value roundtrips accepted");
} finally {
  await host.close();
}

async function assertBinding(host, name, value) {
  await host.sendBinding(name, value);
  const update = await host.next();
  if (update.type !== "binding_updated" || update.name !== name) {
    throw new Error(`binding update for ${name} was rejected: ${JSON.stringify(update)}`);
  }
  assert.equal(update.value, value);
  const frame = await host.next();
  if (frame.type !== "headless_frame") {
    throw new Error(`binding update for ${name} did not render: ${JSON.stringify(frame)}`);
  }
}
