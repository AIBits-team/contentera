import { mkdtemp, rm } from 'node:fs/promises';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { execFile } from 'node:child_process';
import { promisify } from 'node:util';
const dir = await mkdtemp(join(tmpdir(), 'contentera-audit-'));
process.env.RELEASE_DIR = dir;
process.env.LIVE_PORT = process.env.CONTROL_PORT = '0';
const { live, control } = await import('./server.mjs');
try {
  const url = 'http://127.0.0.1:' + live.address().port;
  for (const path of ['/', '/guides']) {
    const { stdout } = await promisify(execFile)(
      'node_modules/.bin/lighthouse',
      [
        url + path,
        '--chrome-flags=--headless --disable-gpu',
        '--quiet',
        '--output=json',
        '--output-path=stdout',
        '--only-categories=performance,accessibility,seo'
      ],
      { timeout: 100000, maxBuffer: 16000000 }
    );
    const report = JSON.parse(stdout);
    const scores = Object.fromEntries(
      Object.entries(report.categories).map(([k, v]) => [k, Math.round(v.score * 100)])
    );
    console.log(
      path,
      scores,
      Object.values(report.audits)
        .filter((a) => a.score !== null && a.score < 1)
        .map((a) => a.id)
    );
    if (report.runtimeError || scores.performance < 95 || scores.accessibility < 100 || scores.seo < 90 || report.audits["robots-txt"].score !== 1)
      process.exitCode = 1;
  }
} finally {
  live.close();
  control.close();
  await rm(dir, { recursive: true, force: true });
}
