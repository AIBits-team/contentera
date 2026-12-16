import assert from 'node:assert/strict';
import { availableParallelism, arch, platform } from 'node:os';
import { performance } from 'node:perf_hooks';

const mode = process.argv[2];
assert.ok(['smoke', 'full'].includes(mode), 'Use bash bench/run.sh [smoke|full]');
const seconds = mode === 'smoke' ? 7.5 : 60;
const rows = mode === 'smoke' ? 1000 : 10000;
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
  for (let offset = 0; offset < rows; offset += 500) {
    await request('/items/post', Array.from({ length: 500 }, (_, i) => ({
      title: 'Post ' + (offset + i), score: (offset + i) % 100,
      author_id: authors[i % authors.length].id,
    })));
  }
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

await seed();
const report = {
  commit: process.env.BENCH_COMMIT, mode, concurrency, rows, seconds_per_workload: seconds,
  platform: platform(), arch: arch(), cpus: availableParallelism(), node: process.version,
  postgres: 16, workloads: {},
};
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
console.log(JSON.stringify(report, null, 2));
