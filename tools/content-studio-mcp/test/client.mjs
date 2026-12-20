import { Client } from '@modelcontextprotocol/sdk/client/index.js';
import { StdioClientTransport } from '@modelcontextprotocol/sdk/client/stdio.js';
import { fileURLToPath } from 'node:url';
export async function connect() {
  const client = new Client({ name: 'studio-contract-test', version: '1.0' });
  await client.connect(
    new StdioClientTransport({
      command: process.execPath,
      args: [fileURLToPath(new URL('../server.mjs', import.meta.url))],
      env: Object.fromEntries(
        Object.entries(process.env).filter(([k]) =>
          ['STUDIO_EMAIL', 'STUDIO_PASSWORD', 'CHROME_PATH'].includes(k)
        )
      )
    })
  );
  return client;
}
