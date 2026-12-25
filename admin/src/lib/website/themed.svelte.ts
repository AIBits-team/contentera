/* eslint-disable svelte/prefer-svelte-reactivity -- only `drawn` has to update the page, the other maps are notes */
import { SvelteMap } from 'svelte/reactivity';
import { picture } from './delivery';
import type { Checked } from './drafts';
import { delivery } from './publishing';
import ThemePart from './ThemePart.svelte';
import type { SitePackage, ThemePack } from './themes';
import type { Site } from './site';

/** One section as the theme drew it, or why it could not. */
export type Drawn = string | { error: string };
type Job = { key: string; name: string; props: object };
const types: Record<string, string> = { svg: 'svg+xml', jpg: 'jpeg' };
const words = (e: unknown) => (e instanceof Error ? e.message : String(e));
/** Themes stay the same for a version, so one download is enough. */
const packs = new Map<string, Promise<ThemePack>>();
export function openTheme({ id, version }: { id: string; version: string }) {
  const key = id + '@' + version;
  let pack = packs.get(key);
  if (!pack) {
    pack = delivery<ThemePack>('', 'theme-open', { options: { id, version } });
    packs.set(key, pack);
    pack.catch(() => packs.delete(key));
  }
  return pack;
}
/** Draws sections with a theme. The service takes a limited number of them at once. */
export async function drawWith({ id, version }: { id: string; version: string }, jobs: { name: string; props: object }[]) {
  const all: Drawn[] = [];
  for (let i = 0; i < jobs.length; i += 40) {
    const some = jobs.slice(i, i + 40).map(({ name, props }) => ({ name, props }));
    all.push(...(await delivery<{ html: Drawn[] }>('', 'theme-draw', { options: { id, version, jobs: some } })).html);
  }
  return all;
}
/**
 * The theme of the website in Studio. Its code runs only in the closed builder of the website service, so each
 * section is drawn there and shown here. Page.svelte finds this object with getContext(packKey).
 */
export class OpenTheme {
  /** Passed along, because Page.svelte is also a part of the website service, which has none of this. */
  Part = ThemePart;
  site: Pick<Site, 'package'> = $state.raw({});
  pack = $state.raw<ThemePack>();
  busy = $state(false);
  error = $state('');
  private drawn = new SvelteMap<string, Drawn>();
  private wanted = new Map<string, Job>();
  private pictures = new Map<string, Promise<string>>();
  private timer = 0;
  private running = false;

  /** Call it when the website changes. */
  async use(site: Pick<Site, 'package'>) {
    const before = this.site.package;
    const now = site.package;
    this.site = site;
    if (before?.id === now?.id && before?.version === now?.version) return;
    this.pack = undefined;
    this.error = '';
    if (now) await this.load(now);
  }
  async load(ref: SitePackage) {
    this.busy = true;
    this.error = '';
    const current = () => this.site.package?.id === ref.id && this.site.package.version === ref.version;
    try {
      const pack = await openTheme(ref);
      if (current()) this.pack = pack;
    } catch (e) {
      if (current()) this.error = words(e);
    } finally {
      if (current()) this.busy = false;
    }
  }
  retry = () => this.site.package && this.load(this.site.package);
  key = (name: string, props: object) => {
    const { id, version } = this.pack!.manifest;
    return JSON.stringify([id, version, name, props]);
  };
  get = (key: string) => this.drawn.get(key);
  /** Asks for a section. Sections that are asked for together are drawn together. */
  want(job: Job) {
    if (this.drawn.has(job.key)) return () => {};
    this.wanted.set(job.key, job);
    clearTimeout(this.timer);
    this.timer = window.setTimeout(() => void this.draw(), 120);
    // Somebody who types makes many versions. Only the last one has to be drawn.
    return () => this.wanted.delete(job.key);
  }
  protected ask(jobs: { name: string; props: object }[]) {
    return drawWith(this.pack!.manifest, jobs);
  }
  private async draw() {
    if (this.running || !this.pack) return;
    this.running = true;
    const jobs = [...this.wanted.values()].slice(0, 60);
    for (const { key } of jobs) this.wanted.delete(key);
    try {
      if (jobs.length) {
        const html = await this.ask(jobs.map(({ name, props }) => ({ name, props })));
        jobs.forEach(({ key }, i) => this.drawn.set(key, html[i]));
      }
    } catch (e) {
      for (const { key } of jobs) this.drawn.set(key, { error: words(e) });
    } finally {
      this.running = false;
    }
    while (this.drawn.size > 800) this.drawn.delete(this.drawn.keys().next().value!);
    if (this.wanted.size) void this.draw();
  }
  /** Draws a section again after an error. */
  again = (key: string) => this.drawn.delete(key);
  private shot(id: string) {
    let found = this.pictures.get(id);
    if (!found) {
      found = picture(id).then((p) => p.src, () => '');
      this.pictures.set(id, found);
    }
    return found;
  }
  /** The theme's own pictures, in its styles and in what it drew. */
  settle = (text: string) =>
    text.replace(/\/(img-[a-f0-9]{16}\.(\w+))/g, (all, name, ext) => {
      const file = this.pack?.files[name];
      return file ? 'data:image/' + (types[ext] ?? ext) + ';base64,' + file : all;
    });
  private looks = new Map<ThemePack, CSSStyleSheet>();
  /** The styles of the theme, once for all sections. */
  look() {
    const pack = this.pack!;
    let sheet = this.looks.get(pack);
    if (!sheet) {
      sheet = new CSSStyleSheet();
      sheet.replaceSync('*{box-sizing:border-box}' + this.settle(pack.css));
      this.looks.set(pack, sheet);
    }
    return sheet;
  }
  /** Puts the pictures of the website into a section. `ids` tells which address stands for which picture. */
  async fill(html: string, ids: Map<string, string>) {
    const found = new Map(await Promise.all([...ids].map(async ([at, id]) => [at, await this.shot(id)] as const)));
    return this.settle(html).replace(/\/media\/p\d+\b/g, (at) => found.get(at) ?? at);
  }
}
/** A theme that nobody installed yet. It is drawn as it was at its last check. */
export class DraftTheme extends OpenTheme {
  private digest = $state('');
  constructor(private lost: () => void) {
    super();
  }
  show({ digest, pack }: Checked) {
    this.digest = digest;
    this.pack = pack;
  }
  override async use(site: Pick<Site, 'package'>) {
    this.site = site;
  }
  override key = (name: string, props: object) => JSON.stringify([this.digest, name, props]);
  protected override async ask(jobs: { name: string; props: object }[]) {
    try {
      return (await delivery<{ html: Drawn[] }>('', 'theme-draft-draw', { options: { digest: this.digest, jobs } })).html;
    } catch (e) {
      // The service forgets old versions of a draft. Another check brings this one back.
      if ((e as { status?: number }).status === 409) this.lost();
      throw e;
    }
  }
}
