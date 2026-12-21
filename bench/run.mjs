import assert from 'node:assert/strict';
import { availableParallelism, arch, platform } from 'node:os';
import { performance } from 'node:perf_hooks';

const mode = process.argv[2];
assert.ok(['smoke', 'full'].includes(mode), 'Use bash bench/run.sh [smoke|full]');
const seconds = mode === 'smoke' ? 7.5 : 60;
// BENCH_ROWS: posts to seed instead of the mode's default (for example 1000000
// to measure the list on a large table).
const rows = Number(process.env.BENCH_ROWS ?? (mode === 'smoke' ? 1000 : 10000));
assert.ok(Number.isInteger(rows) && rows >= 500 && rows % 500 === 0, 'BENCH_ROWS: a multiple of 500');
// BENCH_INDEX=1: after seeding, declare the index that serves the list's sort
// (ADR-027): score descending, then the id tie-breaker.
const declareIndex = process.env.BENCH_INDEX === '1';
// BENCH_RATE: also run the list at this fixed rate (open loop, latency from
// the scheduled send time) and report it as list_at_rate.
const rate = Number(process.env.BENCH_RATE ?? 0);
assert.ok(Number.isFinite(rate) && rate >= 0 && rate <= 5000, 'BENCH_RATE: 0 to 5000 requests/s');
const concurrency = Number(process.env.BENCH_CONCURRENCY ?? 8);
assert.ok(Number.isInteger(concurrency) && concurrency >= 1 && concurrency <= 64);
const origin = 'http://' + process.env.CONTENTERA_BIND;
const headers = { 'content-type': 'application/json' };

async function request(path, body) {
  const response = await fetch(origin + path, {
    method: body ? 'POST' : 'GET',
    headers,
    body: JSON.stringify(body),
    signal: AbortSignal.timeout(15000),
  });
  const result = await response.json();
  if (!response.ok || result.errors?.length) {
    throw new Error(`${path} HTTP ${response.status}: ${JSON.stringify(result).slice(0, 500)}`);
  }
  return result.data;
}

async function seed() {
  const login = await request('/auth/login', {
    email: process.env.CONTENTERA_ADMIN_EMAIL,
    password: process.env.CONTENTERA_ADMIN_PASSWORD,
  });
  headers.authorization = 'Bearer ' + login.access_token;
  await request('/schema/collections', {
    name: 'author', fields: [{ name: 'name', type: 'string' }],
  });
  await request('/schema/collections', {
    name: 'post',
    fields: [{ name: 'title', type: 'string' }, { name: 'score', type: 'integer' }],
    relations: [{ name: 'author', kind: 'many_to_one', target: 'author', inverse: 'posts' }],
  });
  await request('/schema/collections', {
    name: 'event_log', fields: [{ name: 'sequence', type: 'integer' }],
  });
  const authors = await request('/items/author',
    Array.from({ length: 50 }, (_, i) => ({ name: 'Author ' + i })));
  // Four batches at a time: a large seed takes minutes instead of an hour.
  let next = 0;
  await Promise.all(Array.from({ length: 4 }, async () => {
    while (next < rows) {
      const offset = next;
      next += 500;
      await request('/items/post', Array.from({ length: 500 }, (_, i) => ({
        title: 'Post ' + (offset + i), score: (offset + i) % 100,
        author_id: authors[i % authors.length].id,
      })));
    }
  }));
}

async function indexScore() {
  const before = performance.now();
  const response = await fetch(origin + '/schema/collections/post/indexes', {
    method: 'POST', headers,
    body: JSON.stringify({ name: 'by_score', fields: ['-score'], confirm: true }),
  });
  const result = await response.json();
  if (response.status !== 201) {
    throw new Error(`index HTTP ${response.status}: ${JSON.stringify(result).slice(0, 500)}`);
  }
  return { name: 'by_score', fields: ['-score'], build_ms: round(performance.now() - before) };
}

// Open loop: one request every 1/rate s whatever the answers, so a server
// that falls behind shows it in the latency (no coordinated omission).
// Failed requests are counted, not fatal.
async function atRate(operation) {
  const samples = [];
  let errors = 0;
  let firstError;
  const pending = [];
  const start = performance.now();
  const end = start + seconds * 1000;
  for (let n = 0; ; n++) {
    const due = start + (n * 1000) / rate;
    if (due >= end) break;
    const wait = due - performance.now();
    if (wait > 0) await new Promise(resolve => setTimeout(resolve, wait));
    pending.push(operation(n).then(
      () => samples.push(performance.now() - due),
      e => { errors++; firstError ??= String(e.message ?? e).slice(0, 300); },
    ));
  }
  await Promise.all(pending);
  const elapsed = (performance.now() - start) / 1000;
  samples.sort((a, b) => a - b);
  const percentile = p => samples.length ? round(samples[Math.ceil(samples.length * p / 100) - 1]) : null;
  return {
    rate, requests: samples.length, errors, first_error: firstError, elapsed_s: round(elapsed),
    rps: round(samples.length / elapsed),
    p50_ms: percentile(50), p95_ms: percentile(95), p99_ms: percentile(99),
  };
}

const filter = JSON.stringify({ score: { _gte: 80 } });
const listPath = '/items/post?' + new URLSearchParams({ filter, limit: 20, sort: '-score' });
async function list() {
  const items = await request(listPath);
  assert.equal(items.length, 20);
  assert.ok(items.every((item, i) => item.score >= 80 && (!i || item.score <= items[i - 1].score)));
}

async function graphql() {
  const data = await request('/graphql', {
    query: '{ post_list(limit: 20) { items { title author { name } } } }',
  });
  assert.equal(data.post_list.items.length, 20);
  assert.ok(data.post_list.items.every(post => post.author?.name.startsWith('Author ')));
}

let sequence = 0;
async function write() {
  const value = ++sequence;
  const item = await request('/items/event_log', { sequence: value });
  assert.equal(item.sequence, value);
  assert.ok(item.id);
}

const mix = [list, list, graphql, write];
function mixed(index) {
  return mix[index % mix.length]();
}

const round = n => Number(n.toFixed(3));
async function measure(operation) {
  const samples = [];
  let issued = 0;
  let change;
  const start = performance.now();
  const end = start + seconds * 1000;
  async function worker() {
    while (performance.now() < end) {
      const before = performance.now();
      if (operation === mixed && !change && before >= start + seconds * 500) {
        // One worker performs DDL while the other workers continue serving traffic.
        change = { before_requests: samples.length };
        await request('/schema/collections/post/fields', {
          name: 'subtitle', type: 'string', nullable: true,
        });
        change.duration_ms = round(performance.now() - before);
        change.requests_at_completion = samples.length;
        continue;
      }
      await operation(issued++);
      samples.push(performance.now() - before);
    }
  }
  await Promise.all(Array.from({ length: concurrency }, worker));
  const elapsed = (performance.now() - start) / 1000;
  assert.ok(samples.length > 0);
  if (operation === mixed) {
    assert.ok(change?.before_requests > 0 && samples.length > change.requests_at_completion);
    const [item] = await request('/items/post?fields=subtitle&limit=1');
    assert.equal(item.subtitle, null);
  }
  samples.sort((a, b) => a - b);
  const percentile = p => round(samples[Math.ceil(samples.length * p / 100) - 1]);
  return {
    requests: samples.length, elapsed_s: round(elapsed), rps: round(samples.length / elapsed),
    p50_ms: percentile(50), p95_ms: percentile(95), p99_ms: percentile(99),
    schema_change: change,
  };
}

const seedStart = performance.now();
await seed();
const report = {
  commit: process.env.BENCH_COMMIT, mode, concurrency, rows, seconds_per_workload: seconds,
  platform: platform(), arch: arch(), cpus: availableParallelism(), node: process.version,
  postgres: 16, seed_s: round((performance.now() - seedStart) / 1000), workloads: {},
};
if (declareIndex) {
  report.index = await indexScore();
  console.error('index built in', report.index.build_ms, 'ms');
}
for (const operation of [list, graphql, write, mixed]) {
  const warmUntil = performance.now() + 2000;
  let warmIndex = 0;
  await Promise.all(Array.from({ length: concurrency }, async () => {
    do {
      await operation(warmIndex++);
    } while (performance.now() < warmUntil);
  }));
  const result = await measure(operation);
  report.workloads[operation.name] = result;
  console.error(operation.name, result.rps, 'req/s, p95', result.p95_ms, 'ms');
}
if (rate > 0) {
  const result = await atRate(list);
  report.workloads.list_at_rate = result;
  console.error('list_at_rate', result.rps, 'req/s, p95', result.p95_ms, 'ms, errors', result.errors);
}
console.log(JSON.stringify(report, null, 2));
