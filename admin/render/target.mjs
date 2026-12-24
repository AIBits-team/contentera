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
    return this.history
      .filter((r) => r.site === site)
      .reverse()
      .map((r) => {
        if (!numbers.has(r.digest)) numbers.set(r.digest, numbers.size + 1);
        return { ...r, number: numbers.get(r.digest) };
      })
      .reverse();
  }
  async rollback(site, id, expected, by) {
    if (!this.history.some((r) => r.id === id && r.site === site)) throw Error('Unknown release');
    await this.activate(await this.read(id), expected, { by });
  }
  async activate(input, expected, { staged = false, by } = {}) {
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
        { id, staged, site: release.site, digest: release.digest, at: new Date().toISOString(), by },
        ...this.history
      ];
      await this.save(history);
      if (!staged) this.current = verified;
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
