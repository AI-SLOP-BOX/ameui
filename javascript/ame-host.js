import { spawn } from "node:child_process";

export const PROTOCOL_VERSION = 10;
export const TREE_VERSION = 80;

const MAX_RECORD_BYTES = 8 * 1024 * 1024;
const MAX_VALUE_DEPTH = 128;

/** Bounded JSON Lines reader: one event cannot exceed the shared 8 MiB limit. */
class BoundedLineReader {
  #stream;
  #maxBytes;
  #parts = [];
  #length = 0;
  #queue = [];
  #waiters = [];
  #ended = false;
  #closed = false;
  #error = null;
  #onData;
  #onEnd;
  #onError;

  constructor(stream, maxBytes) {
    this.#stream = stream;
    this.#maxBytes = maxBytes;
    this.#onData = (chunk) => this.#pushChunk(chunk);
    this.#onEnd = () => this.#end();
    this.#onError = (error) => this.#fail(error);
    stream.on("data", this.#onData);
    stream.on("end", this.#onEnd);
    stream.on("close", this.#onEnd);
    stream.on("error", this.#onError);
  }

  read() {
    if (this.#queue.length > 0) {
      const item = this.#queue.shift();
      return item.error ? Promise.reject(item.error) : Promise.resolve(item.value);
    }
    if (this.#error) return Promise.reject(this.#error);
    if (this.#ended) return Promise.resolve(null);
    return new Promise((resolve, reject) => {
      this.#waiters.push({ resolve, reject });
    });
  }

  close() {
    if (this.#closed) return;
    this.#closed = true;
    this.#parts = [];
    this.#length = 0;
    this.#stream.off("data", this.#onData);
    this.#stream.off("end", this.#onEnd);
    this.#stream.off("close", this.#onEnd);
    this.#stream.off("error", this.#onError);
    this.#ended = true;
    for (const waiter of this.#waiters.splice(0)) waiter.resolve(null);
  }

  #push(item) {
    const waiter = this.#waiters.shift();
    if (!waiter) {
      this.#queue.push(item);
      return;
    }
    if (item.error) waiter.reject(item.error);
    else waiter.resolve(item.value);
  }

  #pushChunk(chunk) {
    if (this.#closed || this.#error) return;
    const bytes = typeof chunk === "string" ? Buffer.from(chunk) : chunk;
    let offset = 0;
    while (offset < bytes.length) {
      const newline = bytes.indexOf(0x0a, offset);
      if (newline === -1) {
        const part = bytes.subarray(offset);
        this.#length += part.length;
        if (this.#length > this.#maxBytes) {
          this.#fail(new RangeError("Ame host event exceeded 8 MiB"));
          return;
        }
        if (part.length > 0) this.#parts.push(part);
        return;
      }
      const part = bytes.subarray(offset, newline);
      this.#length += part.length;
      if (this.#length > this.#maxBytes) {
        this.#fail(new RangeError("Ame host event exceeded 8 MiB"));
        return;
      }
      if (part.length > 0) this.#parts.push(part);
      let line = Buffer.concat(this.#parts, this.#length).toString("utf8");
      if (line.endsWith("\r")) line = line.slice(0, -1);
      this.#parts = [];
      this.#length = 0;
      this.#push({ value: line });
      offset = newline + 1;
    }
  }

  #end() {
    if (this.#closed || this.#ended || this.#error) return;
    if (this.#length > 0) {
      let line = Buffer.concat(this.#parts, this.#length).toString("utf8");
      if (line.endsWith("\r")) line = line.slice(0, -1);
      this.#parts = [];
      this.#length = 0;
      this.#push({ value: line });
    }
    this.#ended = true;
    for (const waiter of this.#waiters.splice(0)) waiter.resolve(null);
  }

  #fail(error) {
    if (this.#closed || this.#error) return;
    this.#error = error;
    this.#parts = [];
    this.#length = 0;
    for (const waiter of this.#waiters.splice(0)) waiter.reject(error);
  }
}

/** Process and protocol adapter. Rendering and layout remain in the Ame runtime. */
export class AmeHost {
  static async start(command, initialTree) {
    validateTree(initialTree);
    const host = this.#launch(command);
    try {
      await host.#write(initialTree);
      await host.#readReady();
      return host;
    } catch (error) {
      await host.close().catch(() => {});
      throw host.processError ?? error;
    }
  }

  static async startProgram(command) {
    const host = this.#launch(command);
    try {
      await host.#readReady();
      return host;
    } catch (error) {
      await host.close().catch(() => {});
      throw host.processError ?? error;
    }
  }

  static #launch(command) {
    if (!Array.isArray(command) || command.length === 0) {
      throw new TypeError("Ame host command must not be empty");
    }
    const child = spawn(command[0], command.slice(1), {
      stdio: ["pipe", "pipe", "inherit"],
    });
    const lines = new BoundedLineReader(child.stdout, MAX_RECORD_BYTES);
    return new AmeHost(child, lines);
  }

  async #readReady() {
    const ready = await this.next();
    if (
      ready.type !== "ready" ||
      ready.protocol_version !== PROTOCOL_VERSION ||
      ready.tree_version !== TREE_VERSION
    ) {
      await this.close().catch(() => {});
      throw new Error(`incompatible Ame host handshake: ${JSON.stringify(ready)}`);
    }
    this.ready = true;
  }

  constructor(child, lines) {
    this.child = child;
    this.lines = lines;
    this.ready = false;
    this.closed = false;
    this.closePromise = null;
    this.writeChain = Promise.resolve();
    this.processError = null;
    this.exited = false;
    this.exitCode = null;
    this.exitSignal = null;
    this.#exitPromise = new Promise((resolve) => {
      this.#resolveExit = resolve;
    });

    // Subscribe immediately after spawn so ENOENT / launch errors reject
    // startup promises instead of crashing Node with an unhandled 'error' event.
    child.once("error", (error) => {
      this.processError = error;
      this.exited = true;
      this.lines.close();
      this.#destroyStreams();
      this.#resolveExit();
    });
    child.stdout.on("error", (error) => {
      if (!this.processError) this.processError = error;
    });
    // Prevent unhandled stdin EPIPE errors from crashing the Node process (#1602).
    if (child.stdin) {
      child.stdin.on("error", (error) => {
        if (!this.processError && error && error.code !== "EPIPE") {
          this.processError = error;
        }
      });
    }
    child.once("exit", (code, signal) => {
      this.exited = true;
      this.exitCode = code;
      this.exitSignal = signal;
      this.#resolveExit();
    });
  }

  #exitPromise;
  #resolveExit;

  #destroyStreams() {
    if (this.child.stdin && !this.child.stdin.destroyed) this.child.stdin.destroy();
    if (this.child.stdout && !this.child.stdout.destroyed) this.child.stdout.destroy();
  }

  #exitError() {
    if (this.processError) return this.processError;
    const code = this.exitCode ?? this.child.exitCode;
    const signal = this.exitSignal ?? this.child.signalCode;
    if (signal !== null && signal !== undefined) {
      return new Error(`Ame host exited with signal ${signal}`);
    }
    if (code !== null && code !== undefined && code !== 0) {
      return new Error(`Ame host exited with status ${code}`);
    }
    return null;
  }

  async next() {
    if (this.processError) {
      throw this.processError;
    }
    const line = await this.lines.read();
    if (this.processError) {
      throw this.processError;
    }
    if (line === null) {
      throw new Error("Ame host closed stdout");
    }
    try {
      const event = JSON.parse(line);
      if (!event || Array.isArray(event) || typeof event !== "object") {
        throw new Error("event must be a JSON object");
      }
      return event;
    } catch (error) {
      throw new Error(`invalid JSON from Ame host: ${error.message}`);
    }
  }

  sendTree(tree) {
    try {
      validateTree(tree);
    } catch (error) {
      return Promise.reject(error);
    }
    return this.#write(tree);
  }

  // Protocol v10: an optional #RRGGBB accent pins the host's brand colour.
  // Omitting it keeps the runtime theme palette unchanged for v9 callers.
  sendTheme(theme, accent = null) {
    if (theme !== "light" && theme !== "dark") {
      return Promise.reject(new TypeError(`unknown Ame theme ${theme}`));
    }
    if (accent !== null && (typeof accent !== "string" || !/^#[0-9a-fA-F]{6}$/.test(accent))) {
      return Promise.reject(new TypeError("accent must be '#RRGGBB'"));
    }
    const record = { type: "set_theme", theme };
    if (accent !== null) record.accent = accent;
    return this.#write(record);
  }

  sendBinding(name, value) {
    if (typeof name !== "string" || name.length === 0) {
      return Promise.reject(new TypeError("binding name must not be empty"));
    }
    if (name.length > 128) {
      return Promise.reject(new TypeError("binding name must contain at most 128 characters"));
    }
    if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(name)) {
      return Promise.reject(new TypeError("binding name must be an Ame identifier"));
    }
    try {
      validateValue(value);
    } catch (error) {
      return Promise.reject(error);
    }
    return this.#write({ type: "set_binding", name, value });
  }

  sendAsset(assetId, revision, mime, data) {
    try {
      validateAssetIdentity(assetId, revision);
    } catch (error) {
      return Promise.reject(error);
    }
    if (!["image/png", "image/jpeg", "image/webp", "image/gif", "image/svg+xml"].includes(mime)) {
      return Promise.reject(new TypeError(`unsupported Ame asset MIME type ${mime}`));
    }
    if (!(data instanceof Uint8Array) || data.byteLength < 1 || data.byteLength > 4 * 1024 * 1024) {
      return Promise.reject(new TypeError("Ame asset data must contain 1–4 MiB of bytes"));
    }
    if (mime === "image/svg+xml") {
      try {
        new TextDecoder("utf-8", { fatal: true }).decode(data);
      } catch {
        return Promise.reject(new TypeError("SVG asset data must be valid UTF-8"));
      }
    }
    // Node Buffer performs base64 encoding without constructing a large binary string.
    const encoded = Buffer.from(data.buffer, data.byteOffset, data.byteLength).toString("base64");
    return this.#write({
      type: "asset_response",
      asset_id: assetId,
      revision,
      mime,
      data: encoded,
    });
  }

  failAsset(assetId, revision, message) {
    try {
      validateAssetIdentity(assetId, revision);
    } catch (error) {
      return Promise.reject(error);
    }
    if (typeof message !== "string" || message.length === 0) {
      return Promise.reject(new TypeError("Ame asset error message must not be empty"));
    }
    return this.#write({
      type: "asset_response",
      asset_id: assetId,
      revision,
      error: [...message].slice(0, 1024).join(""),
    });
  }

  close() {
    if (this.closePromise) return this.closePromise;
    this.closed = true;
    this.lines.close();
    this.closePromise = this.#close();
    return this.closePromise;
  }

  async #close() {
    const alreadyExited =
      this.exited || this.child.exitCode !== null || this.child.signalCode !== null;
    if (alreadyExited) {
      this.#destroyStreams();
      const error = this.#exitError();
      if (error) throw error;
      return;
    }
    if (this.child.stdin && !this.child.stdin.destroyed) {
      this.child.stdin.end();
    }
    let killTimer = null;
    const timer = setTimeout(() => {
      if (!this.exited) {
        this.child.kill("SIGTERM");
        killTimer = setTimeout(() => {
          if (!this.exited) {
            this.#destroyStreams();
            this.child.kill("SIGKILL");
          }
        }, 2000);
      }
    }, 2000);
    try {
      await this.#exitPromise;
    } finally {
      clearTimeout(timer);
      if (killTimer) clearTimeout(killTimer);
      this.#destroyStreams();
    }
    const error = this.#exitError();
    if (error) throw error;
  }

  #write(record) {
    let line;
    try {
      line = `${JSON.stringify(record)}\n`;
    } catch (error) {
      return Promise.reject(error);
    }
    if (Buffer.byteLength(line, "utf8") > MAX_RECORD_BYTES) {
      return Promise.reject(new RangeError("Ame host update exceeded 8 MiB"));
    }
    const operation = this.writeChain.then(
      () =>
        new Promise((resolve, reject) => {
          if (this.processError) {
            reject(this.processError);
          } else if (this.closed || !this.child.stdin || this.child.stdin.destroyed) {
            reject(new Error("Ame host is closed"));
          } else {
            this.child.stdin.write(line, "utf8", (error) =>
              error ? reject(this.processError ?? error) : resolve(),
            );
          }
        }),
    );
    // Keep the chain usable after a rejected write so one failed send does not
    // poison every later send with the same stale error.
    this.writeChain = operation.then(
      () => {},
      () => {},
    );
    return operation;
  }
}

function isPlainObject(value) {
  return (
    value !== null &&
    typeof value === "object" &&
    !Array.isArray(value) &&
    Object.getPrototypeOf(value) === Object.prototype
  );
}

function validateTree(tree) {
  if (!isPlainObject(tree)) {
    throw new TypeError("ViewTree must be a plain JSON object");
  }
  if (
    !Object.hasOwn(tree, "version") ||
    typeof tree.version !== "number" ||
    !Number.isSafeInteger(tree.version) ||
    tree.version !== TREE_VERSION
  ) {
    throw new TypeError(`ViewTree must use version ${TREE_VERSION}`);
  }
}

function validateValue(value) {
  validateValueAt(value, 0, new WeakSet());
}

function validateValueAt(value, depth, ancestors) {
  if (value === null || typeof value === "boolean" || typeof value === "string") return;
  if (typeof value === "number") {
    if (
      Number.isFinite(value) &&
      (!Number.isInteger(value) || Number.isSafeInteger(value))
    ) {
      return;
    }
    throw new TypeError("Ame binding numbers must be finite; integers must be cross-language safe");
  }
  if (Array.isArray(value) || isPlainObject(value)) {
    if (depth >= MAX_VALUE_DEPTH) {
      throw new TypeError("Ame binding value is nested too deeply");
    }
    if (ancestors.has(value)) {
      throw new TypeError("Ame binding value must not contain cycles");
    }
    ancestors.add(value);
    try {
      if (Array.isArray(value)) {
        for (let index = 0; index < value.length; index += 1) {
          validateValueAt(value[index], depth + 1, ancestors);
        }
      } else {
        for (const key of Object.keys(value)) {
          validateValueAt(value[key], depth + 1, ancestors);
        }
      }
    } finally {
      ancestors.delete(value);
    }
    return;
  }
  throw new TypeError("unsupported Ame binding value");
}

function validateAssetIdentity(assetId, revision) {
  if (typeof assetId !== "string" || [...assetId].length < 1 || [...assetId].length > 1024) {
    throw new TypeError("Ame asset ID must contain 1–1024 characters");
  }
  if (typeof revision !== "number" || !Number.isSafeInteger(revision) || revision < 0) {
    throw new TypeError("Ame asset revision must be a safe non-negative integer");
  }
}
