/** Automatic updates: publishes the live version of a website again when its entries changed. */
import { join } from 'node:path';
import { baseOf, contentPages, most, plan, parseSite, sorting } from '../build-render/compiler.js';
import { keyOf } from './content.mjs';
import { check } from './hosting.mjs';
import { save, stored } from './store.mjs';

const minute = 60000;
/** Several edits in a row go out together, but nobody who keeps typing holds the website back for long. */
const quiet = 2 * minute;
const longest = 15 * minute;
export const rhythms = ['soon', 'hour', 'day', 'week'];

/**
 * What a website shows from the CMS, as a visitor gets it: every entry with the moment it changed, and the
 * rows of lists. It costs one small request for each collection, without texts or pictures.
 */
export async function readStamps(document, get) {
  const site = parseSite(document);
  const pages = Object.create(null);
  for (const page of contentPages(site)) {
    const e = page.entries;
    const rows = [];
    while (rows.length <= most) {
      const limit = Math.min(1000, most + 1 - rows.length);
      const query = { limit, offset: rows.length, sort: sorting(e).join(','), fields: 'id,updated_at' };
      const some = await get('/items/' + e.source + '?' + new URLSearchParams(query));
      rows.push(...some);
      if (some.length < limit) break;
    }
    pages[page.id] = Object.fromEntries(rows.map((r) => [String(r.id), String(r.updated_at ?? '')]));
  }
  return { pages, lists: await listStamps(site, get) };
}
/** One key for all article and collection lists. Null for a website without them. */
export async function listStamps(document, get) {
  const wanted = new Map();
  for (const page of plan(document).pages) {
    if (page.stories) wanted.set('articles', { source: 'articles', limit: '3' });
    for (const [source, , , category, match] of page.bindings) {
      const filter = category && match ? JSON.stringify({ [category]: { _eq: match } }) : '';
      wanted.set(source + filter, { source, limit: '100', filter });
    }
  }
  if (!wanted.size) return null;
  const rows = [];
  for (const { source, limit, filter } of wanted.values())
    rows.push(
      await get(
        '/items/' + source + '?' + new URLSearchParams({ limit, sort: '-created_at', fields: 'id,updated_at', ...(filter && { filter }) })
      )
    );
  return keyOf(rows.map((some) => some.map((r) => [r.id, r.updated_at])));
}

/** How people know the entries of a content page: by the page that lists them. */
const listName = (site, page) => site.pages.find((p) => p.id === page.entries.list)?.name ?? page.name;
/** What changed since a version was built. `lists` says whether lists on it wait for an update too. */
export function compare(live, now, lists) {
  const site = parseSite(live.document);
  const news = [];
  let lost = null;
  let any = !live.stamps;
  for (const page of contentPages(site)) {
    const left = new Set(page.entries.without);
    const current = Object.entries(now.pages[page.id] ?? {}).filter(([id]) => !left.has(id));
    const old = live.stamps?.pages[page.id];
    const known = old && Object.entries(old).filter(([id]) => !left.has(id));
    const found = { added: 0, edited: 0, gone: 0 };
    if (known) {
      const before = new Map(known);
      for (const [id, at] of current)
        if (!before.has(id)) found.added++;
        else if (before.get(id) !== at) found.edited++;
      const ids = new Set(current.map(([id]) => id));
      found.gone = known.filter(([id]) => !ids.has(id)).length;
    }
    // Versions from before automatic updates only know their addresses.
    const count = known?.length ?? live.paths.filter((p) => baseOf({ path: p }) === baseOf(page) && !site.pages.some((q) => q.path === p)).length;
    const missing = known ? found.gone : Math.max(0, count - current.length);
    const name = listName(site, page);
    if (found.added || found.edited || found.gone) {
      news.push({ name, ...found });
      any = true;
    }
    // A mistake with a collection must not empty the website.
    if (missing * 2 > count && (missing >= 5 || (!current.length && count > 1)))
      lost ??= { name, source: page.entries.source, gone: missing, before: count };
  }
  const listed = lists && !!live.stamps && live.stamps.lists !== now.lists;
  return {
    any: any || listed,
    news,
    lost,
    count: news.reduce((n, v) => n + v.added + v.edited + v.gone, 0) + (listed && !news.length ? 1 : 0)
  };
}

const formats = new Map();
function clock(zone, at) {
  if (!formats.has(zone))
    formats.set(zone, new Intl.DateTimeFormat('en-GB', { timeZone: zone, weekday: 'short', hour: '2-digit', minute: '2-digit', hourCycle: 'h23' }));
  const parts = Object.fromEntries(formats.get(zone).formatToParts(at).map((p) => [p.type, p.value]));
  return { day: parts.weekday, time: parts.hour + ':' + parts.minute };
}
/** When the newest hour, day or week of updates began: at 06:00 of the administrator's time zone, on Mondays for a week. */
export function slotOf(when, zone, now) {
  const step = 15 * minute;
  for (let at = now - (now % step); ; at -= step) {
    const { day, time } = clock(zone, at);
    if (when === 'hour' ? time.endsWith(':00') : time === '06:00' && (when === 'day' || day === 'Mon')) return at;
  }
}

/**
 * One setting for each place where a website is live. `site` does the work: `live(site, place)` tells the version
 * there, `read(document)` its stamps now, and `publish(entry, live, document, news)` builds and sends a new one. That
 * returns false when nothing looks different.
 */
export class Updates {
  entries = [];
  now = Date.now;
  /** One update at a time. */
  turn = Promise.resolve();
  constructor(dir, site) {
    this.file = join(dir, 'updates.json');
    this.site = site;
  }
  async init() {
    this.entries = (await stored(this.file)) ?? [];
  }
  save() {
    this.saving = (this.saving ?? Promise.resolve()).catch(() => {}).then(() => save(this.file, this.entries));
    return this.saving;
  }
  find(site, place) {
    return this.entries.find((e) => e.site === site && e.place === place);
  }
  /** Turned on, and not turned off or deleted while an update was being built. */
  active(entry) {
    return this.entries.includes(entry);
  }
  /** Drops what belonged to the version before. */
  clear(entry) {
    for (const key of ['pending', 'stopped', 'failed', 'same', 'without']) delete entry[key];
  }
  /** Somebody published to this place. The first time decides whether updates follow by themselves. */
  async started(site, place, on) {
    const entry = this.find(site, place);
    if (entry) this.clear(entry);
    else if (on !== undefined) this.entries.push({ site, place, on, when: on ? 'soon' : 'week', zone: 'UTC' });
    await this.save();
  }
  async set(site, place, { on, when, zone } = {}) {
    check(typeof on === 'boolean' && rhythms.includes(when), 'Choose when the website updates.');
    check(typeof zone === 'string' && zone.length <= 64, 'Unknown time zone.');
    try {
      clock(zone, 0);
    } catch {
      check(false, 'Unknown time zone.');
    }
    const old = this.find(site, place);
    // A new object, so that an update that is being built for the old setting is dropped.
    const next = { site, place, on, when, zone, last: old?.last, without: old?.without, ...(when !== 'soon' && { slot: slotOf(when, zone, this.now()) }) };
    this.entries = [...this.entries.filter((e) => e !== old), next];
    await this.save();
  }
  /** The next update would undo a step back to an older version. */
  async off(site, place) {
    const old = this.find(site, place);
    this.entries = [...this.entries.filter((e) => e !== old), { when: 'soon', zone: 'UTC', ...old, site, place, on: false }];
    this.clear(this.entries.at(-1));
    await this.save();
  }
  async forget(site, place) {
    this.entries = this.entries.filter((e) => e.site !== site || (place && e.place !== place));
    await this.save();
  }
  /** What Studio shows about the places of a website. */
  describe(site) {
    return Object.fromEntries(
      this.entries
        .filter((e) => e.site === site)
        .map(({ place, on, when, last, pending, stopped, failed }) => [
          place,
          {
            on,
            when,
            last,
            ...(on && pending && { waiting: { since: pending.since, count: pending.count } }),
            ...(on && stopped && { stopped: { ...stopped, key: undefined } }),
            // One miss is a restart most of the time.
            ...(on && failed?.count > 1 && { trouble: failed.message })
          }
        ])
    );
  }
  /** Runs one after the other, whoever asks. */
  queue(task) {
    const next = this.turn.then(task);
    this.turn = next.catch(() => {});
    return next;
  }
  async tick() {
    for (const entry of [...this.entries])
      if (entry.on)
        await this.queue(() => this.active(entry) && this.look(entry)).catch((e) =>
          console.error('Automatic update of ' + entry.site + ' failed.', e)
        );
  }
  /**
   * An administrator asks for an update now. `gone` is the number of missing entries they agreed to, and `leave`
   * the entries of a clash that get no page. Returns whether visitors see something new.
   */
  async update(site, place, { gone = 0, leave } = {}) {
    return this.queue(async () => {
      const entry = this.find(site, place);
      check(entry?.on, 'Turn on automatic updates first.');
      if (leave !== undefined) {
        const { stopped } = entry;
        check(
          stopped?.kind === 'clash' && Array.isArray(leave) && leave.length && leave.every((id) => stopped.entries.some((e) => e.id === id)),
          'These entries changed. Refresh the page.'
        );
        entry.without = { ...entry.without, [stopped.page]: [...new Set([...(entry.without?.[stopped.page] ?? []), ...leave])] };
      }
      return this.look(entry, { asked: true, gone: Number(gone) || 0 });
    });
  }
  async look(entry, { asked = false, gone = 0 } = {}) {
    const now = this.now();
    const { site, place, when, zone } = entry;
    const live = await this.site.live(site, place);
    if (!live?.document) {
      check(!asked, 'This version is too old to update. Publish the website once.');
      return false;
    }
    const slot = when === 'soon' ? 0 : slotOf(when, zone, now);
    if (!asked) {
      if (entry.failed && now < entry.failed.next) return false;
      if (when !== 'soon' && !entry.stopped && !entry.failed && slot <= (entry.slot ?? 0)) return false;
    }
    const before = JSON.stringify(entry);
    try {
      return await this.follow(entry, live, now, slot, asked, gone);
    } catch (e) {
      if (e.clash) {
        const { page, path, entries, fixed, more } = e.clash;
        const site = parseSite(live.document);
        const design = site.pages.find((p) => p.id === page);
        entry.stopped = {
          kind: 'clash',
          key: entry.pending?.key,
          page,
          path,
          fixed,
          more,
          name: listName(site, design),
          source: design.entries.source,
          entries: entries.map(({ id, title, at }) => ({ id, title, at }))
        };
        delete entry.failed;
        return false;
      }
      if (asked) throw e;
      if (!e.status) console.error(e);
      const count = (entry.failed?.count ?? 0) + 1;
      entry.failed = {
        count,
        next: now + Math.min(60, 2 ** (count - 1) / 2) * minute,
        message: e.status ? e.message : 'The website could not be built.'
      };
      return false;
    } finally {
      if (this.active(entry) && JSON.stringify(entry) !== before) await this.save();
    }
  }
  async follow(entry, live, now, slot, asked, gone) {
    const document = this.leaving(entry, live.document);
    const stamps = await this.site.read(document);
    const key = keyOf([stamps, entry.without]);
    const change = compare({ ...live, document }, stamps, entry.place !== 'here' || !live.refresh);
    if (slot) entry.slot = slot;
    if (!change.any || (entry.same?.release === live.id && entry.same.key === key)) {
      for (const part of ['pending', 'stopped', 'failed']) delete entry[part];
      return false;
    }
    entry.pending = {
      key,
      since: entry.pending?.since ?? now,
      at: entry.pending?.key === key ? entry.pending.at : now,
      count: change.count
    };
    if (!asked) {
      if (entry.stopped?.key === key) return false;
      const { at, since } = entry.pending;
      if ((entry.when === 'soon' || entry.stopped) && now - at < quiet && now - since < longest) return false;
    }
    if (change.lost && change.lost.gone > gone) {
      entry.stopped = { kind: 'gone', key, ...change.lost };
      delete entry.failed;
      return false;
    }
    const sent = await this.site.publish(entry, live, document, change.news);
    for (const part of ['pending', 'stopped', 'failed', 'same']) delete entry[part];
    if (sent) entry.last = { at: new Date(this.now()).toISOString(), news: change.news };
    // An edit that visitors cannot see, such as a note for the team.
    else entry.same = { release: live.id, key };
    return sent;
  }
  /** The live version without the entries that were left out since. */
  leaving({ without }, document) {
    if (!without) return document;
    const site = structuredClone(document);
    for (const page of site.pages)
      if (page.entries && without[page.id]) page.entries.without = [...new Set([...(page.entries.without ?? []), ...without[page.id]])];
    return site;
  }
}
