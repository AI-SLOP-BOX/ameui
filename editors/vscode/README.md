# AmeUI Extension for VS Code / Cursor

Provides `.ame` syntax highlighting (TextMate grammar `source.ame`) and
connects automatically to `amec lsp --stdio`.

## Prerequisites

Build or install `amec` from the repository root:

```sh
cargo build --release --bin amec
# binary: target/release/amec
```

Ensure `amec` is on your `PATH`, or set `ame.amecPath` in VS Code settings.

## Build & run locally

```sh
cd editors/vscode
npm install
npm run compile
```

Open `editors/vscode` in VS Code or Cursor and press `F5` to launch an
Extension Development Host, or package a VSIX with `npx @vscode/vsce package`.

## Settings

| Setting | Default | Description |
|---|---|---|
| `ame.amecPath` | `"amec"` | Path to the `amec` executable |
| `ame.lsp.trace.server` | `"off"` | LSP protocol trace level (`off`, `messages`, `verbose`) |

## Commands

- **AmeUI: Restart Language Server** (`ame.restartLsp`): stops and restarts `amec lsp --stdio`.
