import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';

const files = process.argv.slice(2);
assert.equal(files.length, 3, 'Usage: node bench/compare.mjs first.json second.json third.json');
const reports = files.map(path => JSON.parse(readFileSync(path, 'utf8')));
// Timings of the setup (seed, index build) are not settings.
const setup = ({ workloads, seed_s, index, ...settings }) => ({ workloads, settings });
for (const report of reports) {
  const { workloads, settings } = setup(report);
  const { workloads: reference, settings: expected } = setup(reports[0]);
  assert.deepEqual(settings, expected, 'Commit, workload and environment must match');
  assert.deepEqual(Object.keys(workloads), Object.keys(reference));
}

const results = {};
for (const name of ['list', 'graphql', 'write', 'mixed']) {
  results[name] = {};
  for (const metric of ['rps', 'p50_ms', 'p95_ms', 'p99_ms']) {
    const values = reports.map(report => report.workloads[name][metric]);
    assert.ok(values.every(v => Number.isFinite(v) && v > 0));
    const mean = values.reduce((sum, v) => sum + v, 0) / values.length;
    const deviation = Math.max(...values.map(v => Math.abs(v - mean))) / mean;
    results[name][metric] = {
      values, mean: Number(mean.toFixed(3)), max_deviation_pct: Number((100 * deviation).toFixed(2)),
    };
    if (deviation > 0.10) process.exitCode = 1;
  }
}
console.log(JSON.stringify(results, null, 2));
