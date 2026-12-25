/**
 * Themes that somebody still works on. A draft is a file next to the installed themes, with the files of the
 * theme in it. Its code is compiled and drawn by the closed builder like that of an installed theme, but no
 * website can use it before an administrator installs it.
 */
import { randomUUID } from 'node:crypto';
import { mkdir, readdir, readFile, rename, rm, writeFile } from 'node:fs/promises';
import { blankFiles, brandValues, canHave, editManifest, idFrom, isText, lookFiles, nextVersion, parseManifest, zipSync } from '../build-render/compiler.js';
import { largest, read, unzip } from './pack.mjs';

const most = { drafts: 20, files: 300, bytes: largest, text: 500000 };
const fail = (status, message, details) => {
  throw Object.assign(Error(message), { status, details });
};
const draftId = /^[a-f0-9-]{36}$/;
const size = (files) => Object.values(files).reduce((n, f) => n + f.length, 0);

export class Drafts {
  cards = new Map();
  /** Compiled drafts by their content, the last used ones. */
  packs = new Map();
  /** Changes to one draft happen one after another. */
  turn = new Map();
  /** `sample` reads the zip file of a theme that comes with Contentera, by its ID and version. */
  constructor(dir, themes, sample = async () => null) {
    this.dir = dir + '/theme-drafts';
    this.themes = themes;
    this.sample = sample;
  }
  async init() {
    await mkdir(this.dir, { recursive: true });
    for (const name of await readdir(this.dir)) if (name.endsWith('.json')) this.cards.set(name.slice(0, -5), card(JSON.parse(await readFile(this.dir + '/' + name, 'utf8'))));
  }
  /** The newest change first. */
  list = () => [...this.cards.values()].sort((a, b) => b.at.localeCompare(a.at));
  async open(id) {
    if (typeof id !== 'string' || !draftId.test(id) || !this.cards.has(id)) fail(404, 'This draft is gone. Somebody deleted or installed it.');
    const { files, ...rest } = JSON.parse(await readFile(this.dir + '/' + id + '.json', 'utf8'));
    return { ...rest, files: Object.fromEntries(Object.entries(files).map(([path, data]) => [path, Buffer.from(data, 'base64')])) };
  }
  async save(draft) {
    const files = Object.fromEntries(Object.entries(draft.files).map(([path, data]) => [path, data.toString('base64')]));
    if (Object.keys(files).length > most.files || size(draft.files) > most.bytes) fail(413, 'A theme has up to ' + most.files + ' files and 10 MB.');
    const next = card({ ...draft, at: new Date().toISOString() });
    const path = this.dir + '/' + draft.id + '.json';
    await writeFile(path + '.new', JSON.stringify({ ...next, files }));
    await rename(path + '.new', path);
    this.cards.set(draft.id, next);
    return { ...next, files: draft.files };
  }
  queue(id, job) {
    const next = (this.turn.get(id) ?? Promise.resolve()).then(job, job);
    const done = next.catch(() => {}).then(() => this.turn.get(id) === done && this.turn.delete(id));
    this.turn.set(id, done);
    return next;
  }
  /**
   * Starts a draft: from an installed theme or a sample (`theme`), a `zip` file, a `brand`, or nothing. `next`
   * makes a newer version of the theme instead of another theme.
   */
  async start({ theme, zip, brand, name, next }, who) {
    if (this.cards.size >= most.drafts) fail(409, 'There are ' + most.drafts + ' drafts already. Install or delete one first.');
    const title = String(name ?? brand?.name ?? '').trim().slice(0, 40);
    const taken = [...this.themes.list().map((t) => t.id), ...this.list().map((d) => d.theme)];
    // Themes are passed on as files, so the email address of somebody without a name stays out of them.
    const author = who.name.includes('@') ? 'Unknown' : who.name.slice(0, 60) || 'Unknown';
    let files;
    let from = '';
    if (theme) {
      const bytes = (this.themes.has(theme) && (await this.themes.zip(theme))) || (await this.sample(theme));
      if (!bytes) fail(422, 'Contentera did not keep the files of this theme when it was installed. Open its .zip file instead.');
      files = unzip(bytes);
      const old = JSON.parse(files['theme.json'].toString());
      from = old.name + ' ' + old.version;
      const values = next
        ? { version: nextVersion(this.themes.list().find((t) => t.id === old.id)?.version ?? old.version), changes: undefined }
        : { name: title || (old.name + ' copy').slice(0, 40), id: idFrom(title || old.name + ' copy', taken), version: '1.0.0', author, changes: undefined };
      // The picture shows the other theme.
      if (brand) for (const path of Object.keys(files)) if (/^preview\./i.test(path)) delete files[path];
      files['theme.json'] = Buffer.from(editManifest(files['theme.json'].toString(), { ...values, ...(brand ? brandValues(brand) : {}) }));
    } else if (zip) {
      files = unzip(Buffer.from(String(zip), 'base64'));
      if (!files['theme.json']) fail(422, 'This zip file is not a theme. It has no theme.json.');
    } else {
      const id = idFrom(title, taken);
      const made = brand ? lookFiles(id, author, { ...brand, name: title }) : blankFiles(id, title || 'New theme', author);
      files = Object.fromEntries(Object.entries(made).map(([path, text]) => [path, Buffer.from(text)]));
    }
    // A mistake in somebody's own file can be corrected in the draft. A brand comes from Studio, and has to fit.
    if (brand)
      try {
        parseManifest(JSON.parse(files['theme.json'].toString()));
      } catch (e) {
        fail(422, e.message);
      }
    for (const path of Object.keys(files)) if (!canHave(path)) fail(422, 'A theme cannot have the file "' + path.slice(0, 200) + '".');
    return this.save({ id: randomUUID(), revision: 1, from, by: who.name, owner: who.id, ...(who.agent ? { agent: who.agent } : {}), files });
  }
  /**
   * Changes files, as text, as `{ data }` in base64, or `null` to delete one. `revision` is the one that the
   * person saw, so that nobody overwrites the work of somebody else.
   */
  write(id, revision, changes, who) {
    return this.queue(id, async () => {
      const draft = await this.open(id);
      if (draft.revision !== revision) fail(409, 'Somebody else changed this draft. Open it again to see the change.', { revision: draft.revision });
      const files = merged(draft.files, changes);
      const rest = { ...draft };
      delete rest.ready;
      return this.save({ ...rest, revision: revision + 1, last: who.agent?.name ?? who.name, files });
    });
  }
  /** An agent says that the theme is ready for people to look at. */
  ready(id, note) {
    return this.queue(id, async () => this.save({ ...(await this.open(id)), ready: String(note ?? '').slice(0, 400) || 'Ready' }));
  }
  /** Compiles the draft and draws each section once. `changes` are files that are not saved yet. */
  async check(id, changes = {}) {
    const { files } = await this.open(id);
    return this.examine(merged(files, changes));
  }
  async examine(files) {
    const pack = await read(files);
    const known = this.packs.get(pack.digest);
    if (known) this.packs.delete(pack.digest);
    const made = known ?? (await this.themes.examine(pack));
    this.packs.set(pack.digest, made);
    if (this.packs.size > 6) this.packs.delete(this.packs.keys().next().value);
    return made;
  }
  /** The compiled draft with exactly this content, for the pages that show it. */
  async pack(digest) {
    const found = this.packs.get(digest);
    if (!found) fail(409, 'This version of the draft is no longer in memory. Check it again.');
    return found;
  }
  zip = async (id) => pressed((await this.open(id)).files);
  install(id, revision, by) {
    return this.queue(id, async () => {
      const draft = await this.open(id);
      if (draft.revision !== revision) fail(409, 'Somebody changed this draft after you looked at it. Look at it again.', { revision: draft.revision });
      const { token } = await this.themes.check(pressed(draft.files));
      const theme = await this.themes.install(token, by);
      await this.remove(id);
      return theme;
    });
  }
  async remove(id) {
    if (!draftId.test(id)) fail(404, 'This draft is gone.');
    await rm(this.dir + '/' + id + '.json', { force: true });
    this.cards.delete(id);
  }
}
const pressed = (files) => Buffer.from(zipSync(files, { mtime: '2026-01-01' }));
/** What lists show. The name comes from theme.json, also while something else in it is wrong. */
function card({ files, ...draft }) {
  let about = {};
  try {
    about = JSON.parse(files['theme.json'] instanceof Buffer ? files['theme.json'].toString() : Buffer.from(files['theme.json'], 'base64').toString());
  } catch {
    // The person is in the middle of typing.
  }
  const text = (v, other) => (typeof v === 'string' && v.trim() ? v.slice(0, 60) : other);
  return { ...draft, name: text(about.name, draft.name ?? 'Theme'), theme: text(about.id, draft.theme ?? ''), version: text(about.version, draft.version ?? '1.0.0') };
}
function merged(files, changes) {
  const next = { ...files };
  if (!changes || typeof changes !== 'object') fail(400, 'Send the files by their paths.');
  for (const [path, value] of Object.entries(changes)) {
    if (value === null) {
      if (path === 'theme.json') fail(422, 'Every theme needs its theme.json.');
      delete next[path];
      continue;
    }
    if (!canHave(path)) fail(422, 'A theme cannot have the file "' + path.slice(0, 200) + '".', { author: { file: path.slice(0, 200) } });
    if (typeof value === 'string' && isText(path)) {
      if (value.length > most.text) fail(413, 'The file ' + path + ' is too large.');
      next[path] = Buffer.from(value);
    } else if (typeof value?.data === 'string') next[path] = Buffer.from(value.data, 'base64');
    else fail(422, 'Send ' + path + ' as base64, because it is not text.');
  }
  return next;
}
/** The files as an editor shows them: text, and the size of the others. */
export const shown = (files) =>
  Object.entries(files)
    .map(([path, data]) => ({ path, size: data.length, ...(isText(path) && data.length <= most.text ? { text: data.toString() } : {}) }))
    .sort((a, b) => a.path.localeCompare(b.path));
