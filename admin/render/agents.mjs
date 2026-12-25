/**
 * Tools for agents such as Claude Code, over MCP. An agent writes a theme as a draft, has it checked, and looks
 * at it. It cannot install a theme, and nothing here reaches a website. Every request carries the agent's own
 * token, which the CMS checks, and the server keeps nothing between two requests.
 */
import { guide, isText } from '../build-render/compiler.js';
import { shown } from './drafts.mjs';

const modern = '2026-07-28';
/** Older clients start with `initialize`. For these tools the versions do not differ. */
const legacy = ['2025-11-25', '2025-06-18', '2025-03-26'];
const about = { name: 'contentera-themes', version: '1.0.0' };
const largest = 2000000;
const capabilities = { tools: {} };
const instructions =
  'Write a website theme for Contentera. Start with theme_guide, then start_theme, write_files and check_theme. Correct what the check reports. ' +
  'Look at the page from preview_theme if you have a browser. Then call hand_over, because only a person can install a theme.';

const text = { type: 'string' };
const draft = { type: 'string', description: 'The id of the draft, from start_theme or list_themes' };
const tool = (name, title, description, properties = {}, required = [], readOnlyHint = false) => ({
  name, title, description,
  inputSchema: { type: 'object', properties, ...(required.length ? { required } : {}), additionalProperties: false },
  annotations: { readOnlyHint, destructiveHint: name === 'write_files', openWorldHint: false }
});
export const tools = [
  tool('theme_guide', 'Rules for themes', 'How a Contentera theme is made: its files, theme.json, what each section gets, and the style variables. Read it first.', {}, [], true),
  tool('list_themes', 'Themes and drafts', 'Installed themes, themes that come with Contentera, and drafts.', {}, [], true),
  tool(
    'start_theme', 'Start a draft',
    'Starts a draft and returns its id. With `from` it copies a theme, as id@version from list_themes. Without it, the draft has one section to begin with.',
    { name: { ...text, description: 'The name of the new theme, up to 40 characters' }, from: { ...text, description: 'Such as field-notes@1.3.0' } },
    ['name']
  ),
  tool('read_files', 'Read files', 'The files of a draft. Without `paths` it lists them. With `paths` it returns their text.', { draft, paths: { type: 'array', items: text, maxItems: 30 } }, ['draft'], true),
  tool(
    'write_files', 'Write files',
    'Creates, replaces or deletes files of a draft. `revision` is the number that the last answer about this draft had.',
    {
      draft,
      revision: { type: 'integer' },
      files: {
        type: 'array', minItems: 1, maxItems: 60,
        items: {
          type: 'object',
          properties: {
            path: { ...text, description: 'Such as sections/Hero.astro' },
            text: { ...text, description: 'The whole new text of the file' },
            base64: { ...text, description: 'Instead of text, for pictures and fonts' },
            delete: { type: 'boolean' }
          },
          required: ['path'],
          additionalProperties: false
        }
      }
    },
    ['draft', 'revision', 'files']
  ),
  tool('check_theme', 'Check the theme', 'Compiles the draft and draws every section once. Reports the first mistake with its file and line, and colors that are hard to read.', { draft }, ['draft'], true),
  tool('draw_section', 'Draw a section', 'The HTML that one section gives, as visitors get it before any script runs. `props` replaces some of the sample content.', { draft, section: { ...text, description: 'Its name in theme.json' }, props: { type: 'object' } }, ['draft', 'section'], true),
  tool('preview_theme', 'Preview page', 'A web address that shows a page with every section, for a browser on this computer. It works for 30 minutes and shows the draft as it is now.', { draft }, ['draft'], true),
  tool('hand_over', 'Hand over', 'Tells people that the draft is ready. They look at it and decide whether to install it. The draft has to pass the check.', { draft, note: { ...text, description: 'One or two sentences about what you made' } }, ['draft'])
];

const segment = (pattern, part) => pattern === '*' || pattern === part || (/^\{.+\}$/.test(pattern) && pattern.slice(1, -1).split(',').includes(part));
/** The same rule as `matches` in the CMS (contentera-auth, scope.rs). */
export function matches(pattern, name) {
  const [want, have] = [pattern.split('.'), name.split('.')];
  if (want.length > have.length || !want.every((p, i) => segment(p, have[i]))) return false;
  return want.at(-1) === '*' || want.length === have.length;
}
/** Whether the scope of an agent lets it use this. Without a list of what is allowed, everything is. */
export const may = ({ allow = [], deny = [] } = {}, name) => !deny.some((p) => matches(p, name)) && (!allow.length || allow.some((p) => matches(p, name)));

class Refused extends Error {
  constructor(status, code, message, data) {
    super(message);
    Object.assign(this, { status, code, data });
  }
}
/** `get` asks the CMS, `preview` makes the page with every section, and `readability` finds colors that are hard to read. */
export function agentServer({ drafts, themes, samples, get, preview, readability, origins }) {
  async function whoIs(auth) {
    if (!auth?.startsWith('Bearer ')) throw new Refused(401, -32001, 'Send the token of an agent, as Authorization: Bearer.');
    const ask = (path) =>
      get(path, auth).catch((e) => {
        if (e.status) return null;
        throw new Refused(503, -32603, 'Contentera does not answer. Try again in a moment.');
      });
    const agent = await ask('/agents/me');
    const user = agent && (await ask('/users/me'));
    if (!agent?.id || !user?.id) throw new Refused(401, -32001, 'This is not a valid token of an active agent. An administrator can make one under Agents.');
    if (agent.status === 'paused') throw new Refused(403, -32003, 'This agent is paused.');
    if (!user.app_access && !user.admin) throw new Refused(403, -32003, 'The owner of this agent has no access to Studio.');
    const name = [user.first_name, user.last_name].filter(Boolean).join(' ') || String(agent.name);
    return { id: user.id, name, agent: { id: agent.id, name: String(agent.name).slice(0, 60) }, scope: agent.capability_scope ?? {} };
  }
  /** An agent changes only drafts of its own or of its owner. */
  async function mine(id, who) {
    const found = await drafts.open(id);
    if (found.agent?.id !== who.agent.id && found.owner !== who.id) throw Object.assign(Error('This draft belongs to somebody else. Start your own.'), { status: 403 });
    return found;
  }
  const brief = ({ id, name, version, revision, ready }) => ({ draft: id, name, version, revision, ...(ready ? { ready } : {}) });
  const run = {
    theme_guide: () => guide,
    list_themes: () => ({
      installed: themes.list().map((t) => ({ from: t.id + '@' + t.version, name: t.name, description: t.description, sections: Object.keys(t.sections) })),
      samples: samples.map((t) => ({ from: t.id + '@' + t.version, name: t.name })),
      drafts: drafts.list().map((d) => ({ ...brief(d), by: d.agent?.name ?? d.by }))
    }),
    async start_theme({ name, from }, who) {
      const [id, version] = String(from ?? '').split('@');
      const made = await drafts.start({ name, ...(from ? { theme: { id, version } } : {}) }, who);
      return { ...brief(made), files: Object.keys(made.files).sort() };
    },
    async read_files({ draft, paths }, who) {
      const { files, ...rest } = await mine(draft, who);
      const all = shown(files);
      if (!paths) return { ...brief(rest), files: all.map(({ path, size }) => ({ path, size })) };
      const missing = paths.find((p) => !Object.hasOwn(files, p) || !isText(p));
      if (missing !== undefined) throw Object.assign(Error('There is no text file "' + String(missing).slice(0, 200) + '" in this draft.'), { status: 404 });
      return { ...brief(rest), files: all.filter((f) => paths.includes(f.path)).map(({ path, text }) => ({ path, text })) };
    },
    async write_files({ draft, revision, files }, who) {
      await mine(draft, who);
      const changes = Object.fromEntries(files.map((f) => [f.path, f.delete ? null : typeof f.base64 === 'string' ? { data: f.base64 } : f.text]));
      const saved = await drafts.write(draft, revision, changes, who);
      return { ...brief(saved), files: Object.keys(saved.files).sort() };
    },
    async check_theme({ draft }, who) {
      const { revision } = await mine(draft, who);
      const { manifest } = await drafts.check(draft);
      const hard = readability(manifest);
      return { ok: true, revision, sections: Object.keys(manifest.sections), ...(hard.length ? { hardToRead: hard } : {}) };
    },
    async draw_section({ draft, section, props }, who) {
      await mine(draft, who);
      const pack = await drafts.check(draft);
      if (!Object.hasOwn(pack.manifest.sections, section)) throw Object.assign(Error('theme.json has no section "' + String(section).slice(0, 60) + '".'), { status: 422 });
      const [{ html }] = await themes.draw(pack, [{ name: section, props: { ...themes.sample(pack, section), ...props } }]);
      return html;
    },
    async preview_theme({ draft }, who) {
      await mine(draft, who);
      return { address: await preview(await drafts.check(draft)) };
    },
    async hand_over({ draft, note }, who) {
      await mine(draft, who);
      await drafts.check(draft);
      const { name, version } = await drafts.ready(draft, note);
      return name + ' ' + version + ' waits for a person now. They find it in Website Studio under Theme, Change theme.';
    }
  };
  async function call({ name, arguments: given = {} }, who) {
    const found = tools.find((t) => t.name === name);
    if (!found) throw new Refused(200, -32602, 'Unknown tool: ' + String(name).slice(0, 80));
    try {
      if (!may(who.scope, 'themes.' + name)) throw Object.assign(Error('This agent may not use this tool. An administrator can change that.'), { status: 403 });
      const wrong = fault(found.inputSchema, given, 'arguments');
      if (wrong) throw Object.assign(Error(wrong), { status: 422 });
      const result = await run[name](given, who);
      return { content: [{ type: 'text', text: typeof result === 'string' ? result : JSON.stringify(result, null, 1) }], isError: false };
    } catch (e) {
      if (!e.status) console.error(e);
      const { file, line, code } = e.details?.author ?? {};
      const words = [e.status ? e.message : 'This did not work. Try again.', file && file + (line ? ', line ' + line : ''), code, e.details?.revision && 'The revision is ' + e.details.revision + ' now.'];
      return { content: [{ type: 'text', text: words.filter(Boolean).join('\n') }], isError: true };
    }
  }
  async function answer(message, who, old) {
    const { method, params = {} } = message;
    const whole = (result) => (old ? result : { resultType: 'complete', ...result, _meta: { 'io.modelcontextprotocol/serverInfo': about } });
    const kept = old ? {} : { ttlMs: 300000, cacheScope: 'private' };
    if (method === 'initialize' && old)
      return { protocolVersion: legacy.includes(params.protocolVersion) ? params.protocolVersion : legacy[0], capabilities, serverInfo: about, instructions };
    if (method === 'ping' && old) return {};
    if (method === 'server/discover' && !old) return whole({ supportedVersions: [modern, ...legacy], capabilities, instructions, ...kept });
    if (method === 'tools/list') return whole({ tools, ...kept });
    if (method === 'tools/call') return whole(await call(params, who));
    throw new Refused(old ? 200 : 404, -32601, 'Method not found');
  }
  /** Clients of the newest version say everything twice, and both have to agree. */
  function era(headers, { method, params = {} }) {
    const version = headers['mcp-protocol-version'];
    const said = params._meta?.['io.modelcontextprotocol/protocolVersion'];
    if (method === 'initialize' || (!said && (!version || legacy.includes(version)))) return true;
    const asked = said ?? version;
    if (asked !== modern) throw new Refused(400, -32022, 'Unsupported protocol version', { supported: [modern, ...legacy], requested: String(asked).slice(0, 40) });
    const decoded = (v) => (/^=\?base64\?.*\?=$/.test(v ?? '') ? Buffer.from(v.slice(9, -2), 'base64').toString() : v);
    if (version !== said || headers['mcp-method'] !== method || (method === 'tools/call' && decoded(headers['mcp-name']) !== params.name))
      throw new Refused(400, -32020, 'Header mismatch: the MCP headers do not match the request.');
    return false;
  }
  return async (req, res) => {
    const reply = (status, body) => {
      res.writeHead(status, { 'Content-Type': 'application/json', 'Cache-Control': 'no-store', ...(status === 401 ? { 'WWW-Authenticate': 'Bearer' } : {}) });
      res.end(body && JSON.stringify({ jsonrpc: '2.0', ...body }));
    };
    let id = null;
    try {
      // A page in a browser could reach this address too, so only Studio's own pages may.
      if (req.headers.origin && !origins.has(req.headers.origin)) throw new Refused(403, -32003, 'This origin is not allowed.');
      if (req.method !== 'POST') return res.writeHead(405, { Allow: 'POST' }).end();
      const who = await whoIs(req.headers.authorization);
      const chunks = [];
      let bytes = 0;
      for await (const chunk of req) {
        if ((bytes += chunk.length) > largest) throw new Refused(413, -32600, 'The request is larger than 2 MB. Send fewer files at once.');
        chunks.push(chunk);
      }
      let message;
      try {
        message = JSON.parse(Buffer.concat(chunks).toString());
      } catch {
        throw new Refused(400, -32700, 'Parse error');
      }
      if (!message || typeof message.method !== 'string' || message.jsonrpc !== '2.0') throw new Refused(400, -32600, 'Invalid request');
      if (message.id === undefined) return res.writeHead(202).end();
      id = message.id;
      const old = era(req.headers, message);
      reply(200, { id, result: await answer(message, who, old) });
    } catch (e) {
      if (!e.code || !e.status) console.error(e);
      if (!res.headersSent) reply(e.status ?? 500, { id, error: { code: typeof e.code === 'number' ? e.code : -32603, message: e.status ? e.message : 'Internal error', ...(e.data ? { data: e.data } : {}) } });
    }
  };
}
/** What is wrong with a value for a tool, by its schema. Only the parts of JSON Schema that the tools above use. */
function fault(schema, value, name) {
  const kind = Array.isArray(value) ? 'array' : Number.isInteger(value) ? 'integer' : value === null ? 'null' : typeof value;
  if (kind !== schema.type) return name + ' must be of the type ' + schema.type + '.';
  if (kind === 'array') {
    if (value.length > schema.maxItems || value.length < (schema.minItems ?? 0)) return name + ' has too few or too many entries.';
    return value.map((v, i) => fault(schema.items, v, name + '[' + i + ']')).find(Boolean);
  }
  if (kind !== 'object' || !schema.properties) return;
  const missing = schema.required?.find((k) => value[k] === undefined);
  if (missing) return name + ' needs "' + missing + '".';
  const other = Object.keys(value).find((k) => !Object.hasOwn(schema.properties, k));
  if (other) return name + ' cannot have "' + other.slice(0, 40) + '".';
  return Object.entries(value).map(([k, v]) => fault(schema.properties[k], v, k)).find(Boolean);
}
