import { readFileSync, statSync } from 'node:fs';
import { homedir } from 'node:os';
import { join } from 'node:path';
import { parseEnv } from 'node:util';

// Read only driver options. Never load arbitrary Node options from a project.
const path = join(homedir(), '.config', 'contentera', 'studio-test.env');
const stat = statSync(path, { throwIfNoEntry: false });
if (stat) {
  if (!stat.isFile() || (process.platform !== 'win32' && (stat.mode & 0o077))) {
    throw new Error('Use a private studio-test.env file (chmod 600).');
  }
  const options = parseEnv(readFileSync(path, 'utf8'));
  for (const key of ['STUDIO_EMAIL', 'STUDIO_PASSWORD', 'CHROME_PATH']) {
    if (options[key]) process.env[key] ??= options[key];
  }
}
