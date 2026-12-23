import { randomBytes } from 'node:crypto';
import { readFile } from 'node:fs/promises';

export const newKey = () => randomBytes(32).toString('hex');
export const readable = (data) => [Buffer.from(data), { os: 3, attrs: 0o644 << 16 }];
export const secret = (data) => [Buffer.from(data), { os: 3, attrs: 0o600 << 16 }];
/** Everything a website server needs. The .env file holds its key, so the package is a secret. */
export async function serverFiles(host, key) {
  const files = {
    '.env': secret('DEPLOY_HOST=' + host + '\nDEPLOY_KEY=' + key + '\n'),
    'README.txt': readable(
      [
        'This folder turns a server with Docker into a website server for Contentera.',
        '',
        '1. Point ' + host + ' and your website addresses to this server. Open ports 80 and 443.',
        '2. Copy this folder to the server.',
        '3. Run in this folder: docker compose up -d',
        '',
        'The .env file holds the key that lets Contentera publish here. Keep it private.',
        ''
      ].join('\n')
    )
  };
  for (const name of ['compose.yaml', 'Caddyfile', 'receiver.mjs'])
    files[name] = readable(await readFile(new URL(name, import.meta.url)));
  return Object.fromEntries(Object.entries(files).map(([name, file]) => ['contentera-server/' + name, file]));
}
