import { spawn } from "node:child_process";
import { createInterface } from "node:readline";

export const PROTOCOL_VERSION = 9;
export const TREE_VERSION = 50;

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
      throw error;
    }
  }

  static async startProgram(command) {
    const host = this.#launch(command);
    try {
      await host.#readReady();
      return host;
    } catch (error) {
      await host.close().catch(() => {});
      throw error;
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
  }

  async next() {
    const result = await this.iterator.next();
    if (result.done) throw new Error("Ame host closed stdout");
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

  sendTheme(theme) {
    if (theme !== "light" && theme !== "dark") {
      return Promise.reject(new TypeError(`unknown Ame theme ${theme}`));
    }
		return this.#write({ type: "set_theme", theme });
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

  async close() {
    if (this.closed) return;
    this.closed = true;
    this.lines.close();
    if (this.child.exitCode !== null) {
      if (this.child.exitCode !== 0) {
        throw new Error(`Ame host exited with status ${this.child.exitCode}`);
      }
      return;
    }
    const exited = new Promise((resolve, reject) => {
      this.child.once("error", reject);
      this.child.once("exit", (code) =>
        code === 0 ? resolve() : reject(new Error(`Ame host exited with status ${code}`)),
      );
    });
    this.child.stdin.end();
    const timer = setTimeout(() => this.child.kill(), 2000);
    try {
      await exited;
    } finally {
      clearTimeout(timer);
    }
  }

  #write(record) {
    const line = `${JSON.stringify(record)}\n`;
    this.writeChain = this.writeChain.then(
      () =>
        new Promise((resolve, reject) => {
          if (this.closed || this.child.stdin.destroyed) {
            reject(new Error("Ame host is closed"));
          } else {
            this.child.stdin.write(line, "utf8", (error) =>
              error ? reject(error) : resolve(),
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
