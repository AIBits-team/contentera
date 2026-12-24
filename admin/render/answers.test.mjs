import { test } from 'node:test';
import assert from 'node:assert/strict';
import { createServer } from 'node:http';
import { once } from 'node:events';
import { answers, limiter } from './answers.mjs';
const contact = {
  source: 'contact_answers',
  tracked: true,
  consent: true,
  questions: [
    { id: 'name', label: 'Name', kind: 'short', required: true, field: 'name' },
    { id: 'tour', label: 'Tour', kind: 'choice', choices: ['Morning', 'Evening'], field: 'tour' }
  ]
};
async function start(t, options = {}) {
  const rows = [];
  const receive = answers({
    find: async (site, form) => (site === 'walks' && form === 'contact' ? { ...contact, ...options.spec } : null),
    store: async (source, row) => {
      if (options.broken) throw Error('refused');
      rows.push([source, row]);
    },
    ...options
  });
  const server = createServer((req, res) => receive(req, res, req.url)).listen(0, '127.0.0.1');
  await once(server, 'listening');
  t.after(() => {
    server.close();
    server.closeAllConnections();
  });
  const url = 'http://127.0.0.1:' + server.address().port + '/_forms/';
  const send = (body, { path = 'walks/contact', type = 'application/json', headers = {} } = {}) =>
    fetch(url + path, {
      method: 'POST',
      headers: { 'content-type': type, ...headers },
      body: typeof body === 'string' ? body : JSON.stringify(body)
    });
  return { rows, send, url, receive };
}
test('answers are checked against the questions, and only known ones are kept', async (t) => {
  const { rows, send } = await start(t);
  const good = { values: { name: 'Mai', tour: 'Morning', inbox: 'read', id: 'x' }, after: 4000 };
  assert.equal((await send(good)).status, 200);
  assert.deepEqual(rows, [['contact_answers', { name: 'Mai', tour: 'Morning', consent: true, inbox: 'new' }]]);
  const bad = await send({ values: { name: { nested: 1 }, tour: 'Noon' } });
  assert.deepEqual([bad.status, await bad.json()], [422, { wrong: { name: 'empty', tour: 'choice' } }]);
  assert.equal((await send(good, { path: 'walks/other' })).status, 404);
  assert.equal((await send(good, { path: 'walks/contact/more' })).status, 404);
  assert.equal((await send(good, { type: 'text/plain' })).status, 415);
  assert.equal((await send('{')).status, 400);
  assert.equal((await send({ values: { name: 'x'.repeat(70000) } })).status, 400);
  assert.equal(rows.length, 1);
});
test('doubtful answers go to spam, and traps are dropped where there is no such place', async (t) => {
  const tracked = await start(t);
  for (const body of [
    { values: { name: 'Fast' }, after: 300 },
    { values: { name: 'http://a.b '.repeat(5) }, after: 9000 },
    { values: { name: 'Trap' }, after: 9000, trap: 'x' }
  ])
    assert.equal((await tracked.send(body)).status, 200);
  assert.deepEqual(tracked.rows.map(([, row]) => row.inbox), ['spam', 'spam', 'spam']);
  const plain = await start(t, { spec: { tracked: false } });
  assert.equal((await plain.send({ values: { name: 'Trap' }, after: 9000, trap: 'x' })).status, 200);
  assert.equal((await plain.send({ values: { name: 'Fast' }, after: 300 })).status, 200);
  assert.deepEqual(plain.rows.map(([, row]) => row), [{ name: 'Fast', consent: true }]);
});
test('one sender cannot flood a form, and a refusal by the CMS is not hidden', async (t) => {
  const { send } = await start(t, { addressHeader: 'CF-Connecting-IP' });
  const body = { values: { name: 'Mai' }, after: 4000 };
  const from = (ip) => send(body, { headers: { 'cf-connecting-ip': ip } });
  for (let i = 0; i < 10; i++) assert.equal((await from('192.0.2.1')).status, 200);
  assert.equal((await from('192.0.2.1')).status, 429);
  assert.equal((await from('192.0.2.2')).status, 200);
  const log = t.mock.method(console, 'error', () => {});
  const broken = await start(t, { broken: true });
  assert.equal((await broken.send(body)).status, 502);
  assert.equal(log.mock.callCount(), 1);
  let time = 0;
  const allow = limiter(2, 3, () => time);
  assert.deepEqual([allow('a'), allow('a'), allow('a')], [true, true, false]);
  time = 61000;
  assert.deepEqual([allow('a'), allow('a')], [true, false]);
  time = 3700000;
  assert.equal(allow('a'), true);
});
test('an address is accepted only when it leads back to this service', async (t) => {
  let reply = { id: 'another service' };
  const request = async (asked) => {
    assert.equal(asked, 'https://forms.example.com/_forms/ready');
    return { json: async () => reply };
  };
  const { receive, url } = await start(t, { request });
  await assert.rejects(receive.reachable('https://forms.example.com'), /did not answer/);
  reply = await (await fetch(url + 'ready')).json();
  await receive.reachable('https://forms.example.com');
  for (const address of ['http://forms.example.com', 'https://forms.example.com/path', 'https://a:b@forms.example.com', undefined])
    await assert.rejects(receive.reachable(address), /https:/);
});
