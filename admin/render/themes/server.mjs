/**
 * The closed builder as a service of its own. It has no network at all: other services reach it through a
 * socket file, and it can reach nobody. It keeps nothing between two requests.
 */
import { createServer } from 'node:http';
import { rm } from 'node:fs/promises';
import { compile, pages } from './builder.mjs';
import { ThemeError } from './package.mjs';

const path = process.env.THEMES_SOCKET ?? '/themes/builder.sock';
const largest = 32000000;
// One job at a time, so that the limits for memory hold for the whole container.
let last = Promise.resolve();
const queued = (job) => (last = last.then(job, job));
const jobs = { '/compile': ({ files }) => compile(files), '/pages': async (job) => ({ pages: await pages(job) }) };

export const builder = createServer(async (req, res) => {
  const reply = (status, body) => {
    res.writeHead(status, { 'Content-Type': 'application/json' });
    res.end(JSON.stringify(body));
  };
  // The rest of the request is not read, so nothing else can follow on this connection.
  const unread = (status) => {
    res.setHeader('Connection', 'close');
    reply(status, {});
  };
  try {
    if (req.method === 'GET' && req.url === '/health') return reply(200, {});
    const job = req.method === 'POST' && Object.hasOwn(jobs, req.url) && jobs[req.url];
    if (!job) return unread(404);
    let bytes = 0;
    const chunks = [];
    for await (const chunk of req) {
      bytes += chunk.length;
      if (bytes > largest) return unread(413);
      chunks.push(chunk);
    }
    const asked = JSON.parse(Buffer.concat(chunks).toString());
    reply(200, await queued(() => job(asked)));
  } catch (e) {
    if (e instanceof ThemeError) return reply(422, { error: e.message });
    console.error(e);
    reply(500, {});
  }
});
await rm(path, { force: true });
builder.listen(path);
