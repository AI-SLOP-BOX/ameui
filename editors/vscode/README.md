# Ame UI VS Code/Cursor extension

Minimal extension package for `.ame` files. It provides syntax highlighting and
starts `amec lsp --stdio` through `vscode-languageclient`.

## Development

```sh
npm install
npx @vscode/vsce package
```

Set `ame.amecPath` when `amec` is not on `PATH`.
