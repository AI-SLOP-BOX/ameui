const vscode = require('vscode');
const { LanguageClient, TransportKind } = require('vscode-languageclient/node');

let client;

function activate(context) {
  const command = vscode.workspace.getConfiguration('ame').get('amecPath', 'amec');
  const serverOptions = {
    command,
    args: ['lsp', '--stdio'],
    transport: TransportKind.stdio,
  };
  const clientOptions = {
    documentSelector: [{ scheme: 'file', language: 'ame' }],
  };
  client = new LanguageClient('ame', 'Ame UI Language Server', serverOptions, clientOptions);
  context.subscriptions.push(client.start());
}

async function deactivate() {
  if (client) await client.stop();
}

module.exports = { activate, deactivate };
