// Places that were connected in the Publish tab. Their keys stay in the release volume.
import { open, readFile, rename } from 'node:fs/promises';
import { check, configured } from './hosting.mjs';

/** Entries are `{ target, key, ... }`. A target never changes, because its deployment history depends on it. */
export class Store {
  entries = [];
  targets = [];
  saving = Promise.resolve();
  gone = 'This place is no longer connected. Refresh the page.';
  constructor(file) {
    this.file = file;
  }
  async init() {
    try {
      this.use(JSON.parse(await readFile(this.file, 'utf8')));
    } catch (e) {
      if (e.code !== 'ENOENT') throw e;
    }
  }
  use(entries) {
    this.targets = configured(entries.map((e) => e.target));
    this.entries = entries;
  }
  /** One change at a time, and in memory only after it is on disk. */
  change(edit) {
    const next = this.saving.then(async () => {
      const entries = edit(this.entries);
      configured(entries.map((e) => e.target));
      const file = await open(this.file + '.next', 'w', 0o600);
      try {
        await file.writeFile(JSON.stringify(entries));
        await file.sync();
      } finally {
        await file.close();
      }
      await rename(this.file + '.next', this.file);
      this.use(entries);
    });
    this.saving = next.catch(() => {});
    return next;
  }
  find(site, name) {
    const entry = this.entries.find((e) => e.target.site === site && e.target.name === name);
    check(entry, this.gone);
    return entry;
  }
  entry(name) {
    return this.entries.find((e) => e.target.name === name);
  }
  async remove(site, name) {
    this.find(site, name);
    await this.change((entries) => entries.filter((e) => e.target.name !== name));
  }
}
