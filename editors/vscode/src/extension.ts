import * as vscode from "vscode";
import {
  LanguageClient,
  LanguageClientOptions,
  ServerOptions,
  TransportKind,
} from "vscode-languageclient/node";

let client: LanguageClient | undefined;

function getAmecPath(): string {
  const config = vscode.workspace.getConfiguration("ame");
  const configured = config.get<string>("amecPath", "amec").trim();
  return configured.length > 0 ? configured : "amec";
}

async function startClient(context: vscode.ExtensionContext): Promise<void> {
  const command = getAmecPath();

  const serverOptions: ServerOptions = {
    run: { command, args: ["lsp", "--stdio"], transport: TransportKind.stdio },
    debug: { command, args: ["lsp", "--stdio"], transport: TransportKind.stdio },
  };

  const clientOptions: LanguageClientOptions = {
    documentSelector: [{ scheme: "file", language: "ame" }],
    synchronize: {
      fileEvents: [
        vscode.workspace.createFileSystemWatcher("**/*.ame"),
        vscode.workspace.createFileSystemWatcher("**/ame.toml"),
      ],
    },
  };

  const instance = new LanguageClient(
    "amec-lsp",
    "AmeUI Language Server",
    serverOptions,
    clientOptions
  );

  client = instance;
  context.subscriptions.push(instance);

  try {
    await instance.start();
  } catch (err) {
    const message = err instanceof Error ? err.message : String(err);
    void vscode.window.showErrorMessage(
      `Failed to start AmeUI Language Server (\`${command} lsp --stdio\`). ` +
        `Check that \`amec\` is built and on PATH or configure \`ame.amecPath\`. Details: ${message}`
    );
  }
}

async function stopClient(): Promise<void> {
  if (!client) {
    return;
  }
  const current = client;
  client = undefined;
  await current.stop();
}

export async function activate(context: vscode.ExtensionContext): Promise<void> {
  const restartDisposable = vscode.commands.registerCommand(
    "ame.restartLsp",
    async () => {
      await stopClient();
      await startClient(context);
      void vscode.window.showInformationMessage("AmeUI Language Server restarted.");
    }
  );
  context.subscriptions.push(restartDisposable);

  await startClient(context);
}

export async function deactivate(): Promise<void> {
  await stopClient();
}
