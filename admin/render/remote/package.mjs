// Makes the files for a website server and the matching settings for the CMS. The Publish tab does the same:
//   node render/remote/package.mjs deploy.example.org SITE_ID www.example.org [example.org ...] > remote.zip
import { zipSync } from '../../build-render/compiler.js';
import { configured } from '../hosting.mjs';
import { newKey, readable, secret, serverFiles } from './files.mjs';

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
const key = newKey();
process.stdout.write(
  zipSync({
    ...(await serverFiles(host, key)),
    'cms/targets.json': readable(JSON.stringify([target], null, 2) + '\n'),
    ['cms/tokens/' + name]: secret(key)
  })
);
