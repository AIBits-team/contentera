import { mkdir, readFile, writeFile, rename, rm } from 'node:fs/promises';
import { randomUUID } from 'node:crypto';
export class LocalTarget {
  current = null;
  history = [];
  busy = false;
  constructor(dir) {
    this.dir = dir;
  }
  async init() {
    await mkdir(this.dir, { recursive: true });
    let raw;
    try {
      raw = await readFile(this.dir + '/index.json', 'utf8');
    } catch (e) {
      if (e.code === 'ENOENT') return;
      throw e;
    }
    this.history = JSON.parse(raw);
    const active = this.history.find((r) => !r.staged);
    if (active) this.current = await this.read(active.id);
  }
  async read(id) {
    return JSON.parse(await readFile(this.dir + '/' + id + '.json', 'utf8'));
  }
  /** The releases of one website, newest first. The same content always has the same version number. */
  releases(site) {
    const numbers = new Map();
    let newest = 0;
    return this.history
      .filter((r) => r.site === site)
      .reverse()
      .map((r) => {
        // Rows keep their number when older ones are deleted.
        const number = r.number ?? numbers.get(r.digest) ?? newest + 1;
        numbers.set(r.digest, number);
        newest = Math.max(newest, number);
        return { ...r, number };
      })
      .reverse();
  }
  async rollback(site, id, expected, by) {
    if (!this.history.some((r) => r.id === id && r.site === site)) throw Error('Unknown release');
    await this.activate(await this.read(id), expected, { by });
  }
  /** `auto` says what changed when nobody published this version by hand. */
  async activate(input, expected, { staged = false, by, auto } = {}) {
    if (this.busy || (this.current?.id ?? 'sample') !== expected)
      throw Object.assign(Error('Live release changed. Refresh first.'), { status: 409 });
    this.busy = true;
    try {
      const id = randomUUID(),
        release = { ...input, id };
      if (!release.files['/']?.includes('<main')) throw Error('Missing home');
      await writeFile(this.dir + '/' + id + '.json', JSON.stringify(release), { flag: 'wx' });
      const verified = await this.read(id);
      if (JSON.stringify(verified) !== JSON.stringify(release)) throw Error('Verification failed');
      const history = [
        { id, staged, site: release.site, digest: release.digest, at: new Date().toISOString(), by, auto },
        ...this.history
      ];
      await this.save(history);
      if (!staged) this.current = verified;
      return id;
    } finally {
      this.busy = false;
    }
  }
  /** Deletes old automatic versions, because each one is a whole website. Those in `needed` stay. */
  async prune(site, needed, keep = 10) {
    if (this.busy) return;
    const old = this.history
      .filter((r) => r.site === site && r.auto)
      .slice(keep)
      .filter((r) => !needed.includes(r.id) && r.id !== this.current?.id);
    if (!old.length) return;
    this.busy = true;
    try {
      const numbers = new Map(this.releases(site).map((r) => [r.id, r.number]));
      await this.save(
        this.history.filter((r) => !old.includes(r)).map((r) => (r.site === site ? { ...r, number: numbers.get(r.id) } : r))
      );
      for (const { id } of old) await rm(this.dir + '/' + id + '.json', { force: true });
    } finally {
      this.busy = false;
    }
  }
  async save(history) {
    await writeFile(this.dir + '/next.json', JSON.stringify(history));
    await rename(this.dir + '/next.json', this.dir + '/index.json');
    this.history = history;
  }
  /** Deletes every version of a website. If it was live, the sample takes its place. */
  async forget(site) {
    if (this.busy) throw Object.assign(Error('A website is being published. Try again shortly.'), { status: 409 });
    this.busy = true;
    try {
      const gone = this.history.filter((r) => r.site === site);
      const live = this.current?.site === site;
      // The newest version that is not staged goes live after a restart, and it would be an earlier website.
      const rest = this.history.filter((r) => r.site !== site).map((r) => (live ? { ...r, staged: true } : r));
      if (gone.length) await this.save(rest);
      if (live) this.current = null;
      for (const { id } of gone) await rm(this.dir + '/' + id + '.json', { force: true });
    } finally {
      this.busy = false;
    }
  }
}
