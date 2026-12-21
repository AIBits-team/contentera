import { starter, plan, compile } from '../build-render/compiler.js';
import { gzipSync } from 'node:zlib';
const site = starter(),
  data = { stories: [], images: {} };
const run = () => compile(plan(site), data, 'runtime.mjs');
const files = Object.values(run());
const times = [];
for (let i = 0; i < 120; i++) {
  const start = performance.now();
  run();
  if (i >= 20) times.push(performance.now() - start);
}
times.sort((a, b) => a - b);
console.log({
  pages: files.length,
  bytes: files.reduce((n, x) => n + Buffer.byteLength(x), 0),
  gzipBytes: files.reduce((n, x) => n + gzipSync(x).length, 0),
  medianMs: times[49],
  p95Ms: times[94]
});
