# Editor Setup for AmeUI (`.ame`)

`amec lsp --stdio` speaks standard Language Server Protocol (JSON-RPC 2.0 over stdio), so any LSP-capable editor works out of the box.

Build or install `amec` first:

```sh
cargo build --release -p amec --bin amec
# binary: target/release/amec
```

## Zed

Add a language server entry in `~/.config/zed/settings.json`:

```json
{
  "lsp": {
    "amec-lsp": {
      "binary": {
        "path": "/path/to/amec",
        "arguments": ["lsp", "--stdio"]
      }
    }
  }
}
```

## VS Code / Cursor

Use any generic LSP client extension or register `amec lsp --stdio` for `.ame` files, and point syntax highlighting to `editors/syntaxes/ame.tmLanguage.json`.

## Neovim (`nvim-lspconfig`)

```lua
local configs = require("lspconfig.configs")
if not configs.amec_lsp then
  configs.amec_lsp = {
    default_config = {
      cmd = { "amec", "lsp", "--stdio" },
      filetypes = { "ame" },
      root_dir = require("lspconfig.util").root_pattern("ame.toml", ".git"),
    },
  }
end
require("lspconfig").amec_lsp.setup({})
```

## Helix (`~/.config/helix/languages.toml`)

```toml
[[language]]
name = "ame"
scope = "source.ame"
file-types = ["ame"]
language-servers = ["amec-lsp"]

[language-server.amec-lsp]
command = "amec"
args = ["lsp", "--stdio"]
```

## Emacs (`eglot`)

```elisp
(with-eval-after-load 'eglot
  (add-to-list 'eglot-server-programs '(ame-mode . ("amec" "lsp" "--stdio"))))
```
