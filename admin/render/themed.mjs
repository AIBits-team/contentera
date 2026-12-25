/**
 * Installed themes, and pages drawn with them. The themes are files next to the releases. Their code runs only in
 * the closed builder (themes/README part of README.md), which this service reaches through a socket file.
 */
import { request } from 'node:http';
import { createHash, randomUUID } from 'node:crypto';
import { mkdir, readFile, readdir, rename, rm, writeFile } from 'node:fs/promises';
import { drawnBy, themeRef, within } from '../build-render/compiler.js';
import { ByteCache, keyOf } from './content.mjs';
import { open, pointed, settle, wrong } from './pack.mjs';

const fail = (status, message, details) => {
  throw Object.assign(Error(message), { status, details });
};
const missing = () => fail(503, 'The theme builder does not answer. Check that it is running, then try again.');
/** Asks the closed builder. A mistake in the theme has the status 422 and `theme`, so that callers can say where. */
export function askBuilder(path, body, ms = 90000) {
  return new Promise((ok, no) => {
    const stop = (e) => {
      try {
        if (e.name === 'TimeoutError' || e.code === 'ABORT_ERR') fail(503, 'The theme builder took too long. Try again.');
        missing();
      } catch (e) {
        no(e);
      }
    };
    const req = request(
      { socketPath: process.env.THEMES_SOCKET ?? '/themes/builder.sock', path, method: body ? 'POST' : 'GET', agent: false, signal: AbortSignal.timeout(ms) },
      async (res) => {
        try {
          const chunks = [];
          for await (const chunk of res) chunks.push(chunk);
          const answer = JSON.parse(Buffer.concat(chunks).toString());
          if (res.statusCode === 200) return ok(answer);
          no(Object.assign(Error(answer.error ?? 'The theme builder could not finish.'), { status: 422, theme: res.statusCode === 422 }));
        } catch (e) {
          stop(e);
        }
      }
    );
    req.on('error', stop);
    req.end(body && JSON.stringify(body));
  });
}
/** What a theme can count on, wherever it draws. The rest of its styles stay below this element. */
const ground =
  '.theme{container:theme/inline-size;--theme-main:var(--accent);--theme-paper:var(--paper);--theme-text:var(--ink-base);' +
  '--theme-on-main:var(--onbrand);--theme-corners:var(--round);--theme-shadow:var(--elevation);' +
  '--theme-font-headings:var(--display);--theme-font-text:var(--body);--theme-weight-headings:var(--weight)}';
/** A theme is compiled again when the builder changes, or when themes can count on something new. */
const stamp = (engine) => engine + '+' + createHash('sha256').update(ground).digest('hex').slice(0, 8);
/** The most sections that one question to the builder has, and the most of them on one of its pages. */
const most = { sections: 500, page: 5, bytes: 8000000 };

export class Themes {
  cards = new Map();
  /** Whole themes, the last used ones. */
  open = new Map();
  /** Themes that somebody looks at before installing them. */
  waiting = new Map();
  drawn = new ByteCache(48000000);
  constructor(dir, ask = askBuilder) {
    this.dir = dir + '/themes';
    this.ask = ask;
  }
  async init() {
    await mkdir(this.dir, { recursive: true });
    for (const name of await readdir(this.dir)) {
      if (!name.endsWith('.json')) continue;
      const pack = this.parse(await readFile(this.dir + '/' + name, 'utf8'));
      this.cards.set(this.key(pack.manifest), this.card(pack));
    }
  }
  key = ({ id, version }) => id + '@' + version;
  /** Themes that were installed by an earlier Contentera have no shapes and changes. */
  parse(text) {
    const pack = JSON.parse(text);
    pack.manifest = { changes: [], shapes: {}, ...pack.manifest };
    return pack;
  }
  card({ manifest, preview, fonts, files, bytes, digest }) {
    return { ...manifest, preview, fonts: fonts.list.length, pictures: Object.keys(files).length, font: fonts.headings, bytes, digest };
  }
  has = (ref) => this.cards.has(this.key(ref));
  /** Installed themes by name, the newest version first. */
  list() {
    const number = (v) => v.split('.').reduce((n, part) => n * 10000 + Number(part), 0);
    return [...this.cards.values()].sort((a, b) => a.name.localeCompare(b.name) || number(b.version) - number(a.version));
  }
  async read(ref) {
    if (!themeRef(ref?.id, ref?.version)) fail(400, 'Choose an installed theme.');
    const key = this.key(ref);
    if (!this.cards.has(key))
      fail(422, 'The theme ' + (ref.name ?? ref.id) + ' ' + ref.version + ' is not installed. Install it again, or choose another theme.');
    let pack = this.open.get(key);
    if (pack) this.open.delete(key);
    else pack = this.parse(await readFile(this.dir + '/' + key + '.json', 'utf8'));
    this.open.set(key, pack);
    if (this.open.size > 4) this.open.delete(this.open.keys().next().value);
    return pack;
  }
  async write(pack) {
    const path = this.dir + '/' + this.key(pack.manifest) + '.json';
    const draft = path + '.' + randomUUID();
    await writeFile(draft, JSON.stringify(pack));
    await rename(draft, path);
  }
  /** Compiles a theme. What the builder says about its code goes to the author. */
  async compile(pack) {
    try {
      const { engine, css, server, scripts } = await this.ask('/compile', { files: pack.sources });
      const settled = Object.fromEntries(Object.entries(server).map(([name, code]) => [name, settle(code, pack.files)]));
      return { ...pack, engine: stamp(engine), made: { scripts, server: settled, css: ground + within(settle(css, pack.files), 'theme') } };
    } catch (e) {
      if (e.theme) throw wrong(e.message, pointed(e.message, pack.sources));
      throw e;
    }
  }
  /** Reads and compiles a zip file without installing it. Returns what the person sees before that. */
  async check(bytes) {
    const pack = await this.compile(await open(bytes));
    // Mistakes that show only while a section is drawn are found here, not on somebody's website.
    const sections = Object.entries(pack.manifest.sections);
    for (const [name, def] of sections) await this.ask('/pages', this.question(pack, [{ name, props: sampleProps(def) }])).catch((e) => {
      if (!e.theme) throw e;
      throw wrong('The section ' + def.label + ' cannot be drawn. ' + e.message, pointed(e.message, pack.sources) ?? { file: 'sections/' + name + '.astro' });
    });
    const card = this.card(pack);
    const known = this.cards.get(this.key(pack.manifest));
    if (known && known.digest !== pack.digest)
      throw wrong(card.name + ' ' + card.version + ' is installed already, and this file is different. Its author has to give it a new version number.', { file: 'theme.json' });
    const token = randomUUID();
    for (const [old, { expires }] of this.waiting) if (expires < Date.now()) this.waiting.delete(old);
    if (this.waiting.size >= 3) this.waiting.delete(this.waiting.keys().next().value);
    this.waiting.set(token, { pack, expires: Date.now() + 1800000 });
    const versions = this.list().filter((t) => t.id === card.id && t.version !== card.version).map((t) => t.version);
    return { token, theme: card, installed: !!known, versions };
  }
  async install(token, by) {
    const found = this.waiting.get(token);
    if (!found || found.expires < Date.now()) fail(409, 'This took too long. Choose the theme file again.');
    const { pack } = found;
    const key = this.key(pack.manifest);
    if (!this.cards.has(key)) {
      await this.write({ ...pack, at: new Date().toISOString(), by });
      this.cards.set(key, this.card(pack));
    }
    this.waiting.delete(token);
    return this.cards.get(key);
  }
  async remove(ref) {
    await this.read(ref);
    const key = this.key(ref);
    await rm(this.dir + '/' + key + '.json', { force: true });
    this.cards.delete(key);
    this.open.delete(key);
  }
  /** The theme, ready to draw. A newer builder compiles it again from its sources. */
  async ready(ref) {
    const pack = await this.read(ref);
    const { engine } = await this.ask('/health', undefined, 5000);
    if (stamp(engine) === pack.engine) return pack;
    const next = await this.compile(pack);
    await this.write(next);
    this.open.set(this.key(ref), next);
    return next;
  }
  question({ made }, jobs) {
    const pages = [];
    for (let i = 0; i < jobs.length; i += most.page) pages.push(jobs.slice(i, i + most.page).map(({ name, props }) => ({ name, props })));
    return { server: made.server, scripts: Object.keys(made.scripts), pages };
  }
  /**
   * The HTML of sections, `{ name, props }`. The same question is asked once. When the theme fails, the error has
   * the place of the section that it could not draw as `job`.
   */
  async draw(pack, jobs) {
    const keys = jobs.map(({ name, props }) => keyOf([pack.digest, pack.engine, name, props]));
    const found = new Map(keys.map((key) => [key, this.drawn.get(key)]));
    const open = [...found].filter(([, html]) => html === undefined).map(([key]) => keys.indexOf(key));
    const ask = async (some) => {
      const { pages } = await this.ask('/pages', this.question(pack, some.map((n) => jobs[n])));
      pages.flat().forEach((html, k) => {
        found.set(keys[some[k]], html);
        this.drawn.set(keys[some[k]], html);
      });
    };
    while (open.length) {
      let size = 0;
      let count = 0;
      while (count < open.length && count < most.sections && (!count || size < most.bytes)) size += JSON.stringify(jobs[open[count++]].props).length;
      let some = open.splice(0, count);
      try {
        await ask(some);
      } catch (e) {
        if (!e.theme) throw e;
        // Halves the list until one section is left. That one is what the owner or the author has to look at.
        let last = e;
        while (some.length > 1) {
          const half = some.slice(0, Math.ceil(some.length / 2));
          const reason = await ask(half).then(() => null, (e) => e);
          if (reason && !reason.theme) throw reason;
          if (reason) last = reason;
          some = reason ? half : some.slice(half.length);
        }
        throw Object.assign(last, { job: some[0] });
      }
    }
    return keys.map((key) => found.get(key));
  }
  /** Draws every section of the planned website that the theme has a design for. */
  async dress(tree, pack, images) {
    const { manifest, made } = pack;
    const pages = [...tree.pages, ...(tree.missing ? [tree.missing] : [])];
    const links = { href: (id) => tree.paths[id], picture: (id) => images[id] };
    const jobs = pages.flatMap((p) => drawnBy(manifest, p.props.page, links).map((job) => ({ ...job, page: p })));
    let html;
    try {
      html = await this.draw(pack, jobs);
    } catch (e) {
      if (!e.theme) throw e;
      const bad = jobs[e.job];
      const same = jobs.filter((j) => j.name === bad.name && keyOf(j.props) === keyOf(bad.props));
      const places = [...new Set(same.map((j) => j.page))].map(({ props: { page } }) => ({ id: page.of ?? page.id, name: page.name }));
      const words = manifest.name + ' could not draw ' + (places.length === 1 ? '1 page' : places.length + ' pages');
      const reason = e.message.replace(/^The theme failed: (?:\w*Error: )?/, '');
      fail(422, words + '. The section ' + bad.label + ' on ' + places[0].name + ': ' + reason, {
        theme: { name: manifest.name, version: manifest.version, title: words, section: bad.label, node: bad.node, reason, pages: places.slice(0, 20) }
      });
    }
    jobs.forEach(({ page, i }, k) => (page.drawn ??= {})[i] = html[k]);
    for (const { props, drawn } of pages) {
      const design = props.page.of ?? props.page.id;
      // In front of the owner's own styles, so that those still win.
      if (drawn && !tree.styles[design]?.startsWith(made.css)) tree.styles[design] = made.css + (tree.styles[design] ?? '');
    }
  }
}
/** What a section gets before anybody filled it in. */
function sampleProps({ label, start = {}, fields }) {
  return {
    level: 2,
    heading: start.heading ?? label,
    text: start.text ?? '',
    html: null,
    image: null,
    buttons: [],
    links: [],
    entries: (start.entries ?? []).map((e) => ({ ...e, url: '', image: null })),
    columns: [],
    highlight: null,
    fields: Object.fromEntries(Object.entries(fields).map(([key, f]) => [key, f.start]))
  };
}
