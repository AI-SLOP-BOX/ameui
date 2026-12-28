import { spawn } from "node:child_process";
import { createInterface } from "node:readline";

export const PROTOCOL_VERSION = 10;
export const TREE_VERSION = 80;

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
    const lines = createInterface({ input: child.stdout, crlfDelay: Infinity });
    const iterator = lines[Symbol.asyncIterator]();
    return new AmeHost(child, lines, iterator);
  }

  async #readReady() {
    const ready = await this.next();
    if (
      ready.type !== "ready" ||
      ready.protocol_version !== PROTOCOL_VERSION ||
      ready.tree_version !== TREE_VERSION
    ) {
      await this.close();
      throw new Error(`incompatible Ame host handshake: ${JSON.stringify(ready)}`);
    }
    this.ready = true;
  }

  constructor(child, lines, iterator) {
    this.child = child;
    this.lines = lines;
    this.iterator = iterator;
    this.ready = false;
    this.closed = false;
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
      this.#resolveExit();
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
    const result = await this.iterator.next();
    if (result.done) {
      if (this.processError) throw this.processError;
      throw new Error("Ame host closed stdout");
    }
    try {
      const event = JSON.parse(result.value);
      if (!event || Array.isArray(event) || typeof event !== "object") {
        throw new Error("event must be a JSON object");
      }
      return event;
    } catch (error) {
      throw new Error(`invalid JSON from Ame host: ${error.message}`);
    }
  }

  sendTree(tree) {
    validateTree(tree);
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
    if (!/^[A-Za-z_][A-Za-z0-9_]*$/.test(name)) {
      return Promise.reject(new TypeError("binding name must be an Ame identifier"));
    }
    validateValue(value);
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

  async close() {
    if (this.closed) return;
    this.closed = true;
    this.lines.close();
    const alreadyExited =
      this.exited || this.child.exitCode !== null || this.child.signalCode !== null;
    if (alreadyExited) {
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
          if (!this.exited) this.child.kill("SIGKILL");
        }, 2000);
      }
    }, 2000);
    try {
      await this.#exitPromise;
    } finally {
      clearTimeout(timer);
      if (killTimer) clearTimeout(killTimer);
    }
    const error = this.#exitError();
    if (error) throw error;
  }

  #write(record) {
    const line = `${JSON.stringify(record)}\n`;
    this.writeChain = this.writeChain.then(
      () =>
        new Promise((resolve, reject) => {
          if (this.processError) {
            reject(this.processError);
          } else if (this.closed || this.child.stdin.destroyed) {
            reject(new Error("Ame host is closed"));
          } else {
            this.child.stdin.write(line, "utf8", (error) =>
              error ? reject(this.processError ?? error) : resolve(),
            );
          }
        }),
    );
    return this.writeChain;
  }
}

function validateTree(tree) {
  if (!tree || tree.version !== TREE_VERSION) {
    throw new TypeError(`ViewTree must use version ${TREE_VERSION}`);
  }
}

function validateValue(value) {
  if (value === null || typeof value === "boolean" || typeof value === "string") return;
  if (typeof value === "number") {
    if (Number.isSafeInteger(value) || (Number.isFinite(value) && !Number.isInteger(value))) return;
    throw new TypeError("Ame binding numbers must be finite; integers must be cross-language safe");
  }
  if (Array.isArray(value)) {
    value.forEach(validateValue);
    return;
  }
  if (value && typeof value === "object" && Object.getPrototypeOf(value) === Object.prototype) {
    Object.values(value).forEach(validateValue);
    return;
  }
  throw new TypeError("unsupported Ame binding value");
}

function validateAssetIdentity(assetId, revision) {
  if (typeof assetId !== "string" || [...assetId].length < 1 || [...assetId].length > 1024) {
    throw new TypeError("Ame asset ID must contain 1–1024 characters");
  }
  if (!Number.isSafeInteger(revision) || revision < 0) {
    throw new TypeError("Ame asset revision must be a safe non-negative integer");
  }
}
