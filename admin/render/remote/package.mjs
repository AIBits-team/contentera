// Makes the files for a website server and the matching settings for the CMS:
//   node render/remote/package.mjs deploy.example.org SITE_ID www.example.org [example.org ...] > remote.zip
import { randomBytes } from 'node:crypto';
import { readFile } from 'node:fs/promises';
import { zipSync } from '../../build-render/compiler.js';
import { configured } from '../hosting.mjs';

const [host, site, domain, ...aliases] = process.argv.slice(2);
if (!host || !site || !domain || process.stdout.isTTY) {
  console.error(
    'Usage: node render/remote/package.mjs DEPLOY_ADDRESS SITE_ID WEBSITE_ADDRESS [OTHER_ADDRESS ...] > remote.zip'
  );
  process.exit(1);
}
const name = ('site-' + domain.replace(/[^a-z0-9]+/g, '-')).slice(0, 56).replace(/-+$/, '');
const target = { name, provider: 'remote', site, domain, aliases, endpoint: 'https://' + host };
configured([target]);
const key = randomBytes(32).toString('hex');
const here = (file) => readFile(new URL(file, import.meta.url));
const readable = (data) => [Buffer.from(data), { os: 3, attrs: 0o644 << 16 }];
const secret = (data) => [Buffer.from(data), { os: 3, attrs: 0o600 << 16 }];
process.stdout.write(
  zipSync({
    'server/compose.yaml': readable(await here('compose.yaml')),
    'server/Caddyfile': readable(await here('Caddyfile')),
    'server/receiver.mjs': readable(await here('receiver.mjs')),
    'server/.env': secret('DEPLOY_HOST=' + host + '\nDEPLOY_KEY=' + key + '\n'),
    'cms/targets.json': readable(JSON.stringify([target], null, 2) + '\n'),
    ['cms/tokens/' + name]: secret(key)
  })
);
