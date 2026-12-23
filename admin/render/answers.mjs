import { randomUUID } from 'node:crypto';
import { answerRow, fault } from '../build-render/compiler.js';
const minute = 60000;
/** Counts requests for each key in a sliding minute and hour. */
export function limiter(perMinute, perHour, now = Date.now) {
  const seen = new Map();
  return (key) => {
    const at = now();
    if (seen.size > 5000) for (const [k, times] of seen) if (times.at(-1) < at - 60 * minute) seen.delete(k);
    // Still full of recent senders: forget the oldest instead of growing without end.
    if (seen.size > 5000) seen.delete(seen.keys().next().value);
    const times = (seen.get(key) ?? []).filter((t) => t > at - 60 * minute);
    const open = times.length < perHour && times.filter((t) => t > at - minute).length < perMinute;
    if (open) times.push(at);
    seen.set(key, times);
    return open;
  };
}
async function read(req) {
  const chunks = [];
  let size = 0;
  for await (const chunk of req) {
    size += chunk.length;
    if (size > 64000) return null;
    chunks.push(chunk);
  }
  try {
    const body = JSON.parse(Buffer.concat(chunks).toString());
    return body && typeof body.values === 'object' && body.values ? body : null;
  } catch {
    return null;
  }
}
/** People need a moment to fill in a form, and they rarely send a list of links. */
const doubtful = ({ after }, texts) =>
  !(after >= 2000) || texts.reduce((n, t) => n + (t.match(/https?:\/\//gi)?.length ?? 0), 0) > 4;

/**
 * Takes answers from visitors at /_forms/<website>/<form>. It checks them against the questions of the
 * version that is live, and stores them as a visitor, so the Public role decides what can be written.
 */
export function answers({ find, store, addressHeader, now = Date.now, request = fetch }) {
  const id = randomUUID();
  const perSender = limiter(10, 100, now);
  const together = limiter(120, 2000, now);
  async function receive(req, res, path) {
    res.setHeader('Content-Type', 'application/json');
    res.setHeader('Cache-Control', 'no-store');
    // Websites on other servers send answers here. No cookie or sign-in is read, so any origin may.
    res.setHeader('Access-Control-Allow-Origin', '*');
    const answer = (status, body = {}) => {
      if (!req.complete) res.setHeader('Connection', 'close');
      res.writeHead(status);
      res.end(JSON.stringify(body));
    };
    if (req.method === 'OPTIONS') {
      res.setHeader('Access-Control-Allow-Methods', 'POST');
      res.setHeader('Access-Control-Allow-Headers', 'Content-Type');
      res.setHeader('Access-Control-Max-Age', '86400');
      res.writeHead(204);
      return res.end();
    }
    if (path === '/_forms/ready' && req.method === 'GET') return answer(200, { id });
    if (req.method !== 'POST') return answer(405);
    if (!/^application\/json\b/.test(req.headers['content-type'] ?? '')) return answer(415);
    const [, site, form] = /^\/_forms\/([\w-]{1,90})\/([\w-]{1,90})$/.exec(path) ?? [];
    if (!site) return answer(404);
    const sender = (addressHeader && req.headers[addressHeader.toLowerCase()]) || req.socket.remoteAddress;
    if (!perSender(String(sender)) || !together('all')) return answer(429);
    const body = await read(req);
    if (!body) return answer(400);
    try {
      const spec = await find(site, form);
      if (!spec?.source) return answer(404);
      const values = Object.create(null);
      const wrong = {};
      for (const q of spec.questions) {
        const value = body.values[q.id] ?? '';
        const problem = typeof value === 'string' ? fault(q, value) : 'empty';
        if (problem) wrong[q.id] = problem;
        else values[q.id] = value;
      }
      if (Object.keys(wrong).length) return answer(422, { wrong });
      const trapped = !!body.trap;
      // A program gets the same reply as a person. Its answer goes to Spam, if there is one.
      if (!trapped || spec.tracked)
        await store(spec.source, answerRow(spec, values, trapped || doubtful(body, Object.values(values))));
      return answer(200);
    } catch (e) {
      console.error('Form answer not stored:', e.message);
      return answer(502);
    }
  }
  /** Whether this address leads back to this very service. */
  receive.reachable = async (address) => {
    const fail = (message) => {
      throw Object.assign(Error(message), { status: 422 });
    };
    const url = typeof address === 'string' && URL.canParse(address) ? new URL(address) : null;
    if (url?.protocol !== 'https:' || url.origin !== address)
      fail('Enter an address that starts with https://, without anything after the name.');
    const found = await request(address + '/_forms/ready', {
      redirect: 'error',
      cache: 'no-store',
      signal: AbortSignal.timeout(8000)
    })
      .then((r) => r.json())
      .catch(() => null);
    if (found?.id !== id)
      fail('Contentera did not answer at this address. It must lead to port 8082 on the computer that runs Contentera.');
  };
  return receive;
}
