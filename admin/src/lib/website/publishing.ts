import { baseOf, contentPages, fieldsFor, survey, used, type Clash, type Stock } from './entries';
import { api, describeError, isMock, PUBLIC_ROLE_ID, type Permission } from '../api';
import { library } from '../studio/media';
import { feeds, forms } from './catalog';
import { fieldsOf, formSpec } from './form';
import { fontLibrary, inUse } from './fontset';
import { fromTheme } from './themes';
import { visitorAccess } from './delivery';
import { remove } from './grid';
import { collection, parseSite, unreachable, type Site } from './site';

/** One saved release. The same content keeps its version number when it is restored. */
export type Release = {
  id: string;
  number: number;
  at: string;
  by?: string;
  staged?: boolean;
  /** Set for a version that an automatic update made: what changed. */
  auto?: News[];
};
/** What changed in the entries of one content page. */
export type News = { name: string; added: number; edited: number; gone: number };
export const rhythms = ['soon', 'hour', 'day', 'week'] as const;
export type Rhythm = (typeof rhythms)[number];
/** Automatic updates of one place. */
export type Automatic = {
  on: boolean;
  when: Rhythm;
  last?: { at: string; news: News[] };
  waiting?: { since: string | number; count: number };
  stopped?:
    | { kind: 'gone'; name: string; source: string; gone: number; before: number }
    | {
        kind: 'clash';
        name: string;
        source: string;
        /** The content page, and the entries with one address. */
        page: string;
        path: string;
        fixed: boolean;
        entries: { id: string; title: string; at: string }[];
      };
  /** Why the last tries did not work. The service tries again by itself. */
  trouble?: string;
};
export type LiveVersion = {
  /** Every address of the version, when it has content pages. */
  paths?: string[];
  id: string;
  number: number;
  at: string;
  pages: number;
  refresh: boolean;
  document: unknown;
};
export type DnsRecord = { type: string; name: string; value: string };
/** An account that a key opens, with the projects it can publish to. */
export type Account = { id: string; name: string; projects: { name: string; domain: string }[] };
export type Target = {
  name: string;
  provider: string;
  domain: string;
  revision: string;
  live: LiveVersion | null;
  /** Set for a server that was connected here. Other destinations come from the installation's settings. */
  server?: string;
  aliases?: string[];
  connected?: boolean;
  /** Set for an account at a hosting service that was connected here. */
  owner?: string;
  /** The service does not accept the saved key any more. */
  refused?: boolean;
  /** The owner's web address. `domain` is the free one, which always works. */
  address?: { domain: string; live: boolean; records: DnsRecord[] };
  events: { id: string; state: string; at: string; release: string }[];
};
export type Status = {
  active: string;
  live: LiveVersion | null;
  /** The name of another website in the live place, empty when its name is unknown. */
  other: string | null;
  targets: Target[];
  /** Website servers that are already connected, for any website. */
  servers?: string[];
  history: Release[];
  /** Addresses where people sign in to Contentera. A website with outside code cannot use them. */
  signIn?: string[];
  /** Automatic updates by place, `here` for this computer. */
  updates?: Record<string, Automatic>;
};
/** The answer to a change of a connected place: the new status and what that change found. */
export type Managed = Status & { added?: string; astray?: string[]; accounts?: Account[] };
export type Build = {
  files: Record<string, string>;
  assets?: Record<string, string>;
};
export type Review = Build & { digest: string; active: string; total?: { pages: number; files: number; bytes: number } };

// Delivery accepts requests only from the admin on this computer.
export const local =
  isMock || (['localhost', '127.0.0.1'].includes(location.hostname) && location.port === '8081');
export const liveHost = location.hostname + ':8082';

export async function delivery<T>(
  id: string,
  action: string,
  body: object = {},
  signal?: AbortSignal
): Promise<T> {
  // Refreshes the access token first when it has expired.
  await api.me();
  let r: Response;
  try {
    r = await fetch('http://' + location.hostname + ':8083/' + action, {
      method: 'POST',
      headers: {
        Authorization: 'Bearer ' + api.tokens.access,
        'Content-Type': 'application/json'
      },
      body: JSON.stringify({ ...body, id }),
      credentials: 'omit',
      redirect: 'error',
      cache: 'no-store',
      signal
    });
  } catch (e) {
    if (signal?.aborted) throw e;
    throw Error('The website service does not answer. Check that it is running, then try again.', {
      cause: e
    });
  }
  if (r.ok && ['export', 'server-package', 'theme-draft-zip'].includes(action)) return (await r.blob()) as T;
  const data = await r.json().catch(() => ({}));
  if (!r.ok)
    throw Object.assign(Error(data.error || 'The website service is busy. Try again in a moment.'), { status: r.status, details: data.details });
  return data;
}

/** What people paste from the browser: https://Example.com/ becomes example.com. */
export const cleanAddress = (text: string) =>
  text
    .trim()
    .toLowerCase()
    .replace(/^https?:\/\//, '')
    .replace(/\/$/, '');
/** What Netlify charges, checked in December 2026. */
export const credits =
  'Each new version uses 15 Netlify credits. A free Netlify plan has 300 a month, and Netlify pauses your websites when they run out.';
/** The address to show visitors: the owner's own one as soon as it works. */
export const addressOf = (t: Target) => (t.address?.live ? t.address.domain : t.domain);
/**
 * Where a website that gets deleted may be online outside this computer: `asked` can be taken offline from here.
 * `fixed` comes from the installation's settings, which keep the access to it.
 */
export function leaving(targets: Target[]) {
  // An upload that failed can still have left something there.
  const sent = targets.filter((t) => t.events.length);
  const asked = sent.filter((t) => t.server || t.owner !== undefined);
  return { asked, fixed: sent.filter((t) => !asked.includes(t)) };
}
/** The suggested name of a project at a hosting service. */
export const projectFor = (name: string) =>
  name
    .toLowerCase()
    .replace(/[^a-z0-9]+/g, '-')
    .replace(/^[^a-z]+/, '')
    .slice(0, 50)
    .replace(/-+$/, '');
/** The suggested address for the server of a website. */
export function serverFor(domain: string) {
  const name = cleanAddress(domain).replace(/^www\./, '');
  return name.includes('.') ? 'deploy.' + name : '';
}

export type Place = { page: string; kind: string; id: string; block: number };
type Need = {
  source: string;
  fields: string[];
  items: string[];
  places: Place[];
};
export type Problem = {
  key: string;
  /** `send`: visitors cannot send answers yet. `exposed`: everyone can read them. */
  reason: 'private' | 'missing' | 'setup' | 'form' | 'send' | 'exposed' | 'clash';
  /** Entries with the same address, for `clash`. */
  clash?: Clash;
  source: string;
  fields: string[];
  places: Place[];
};

export const contentKind = 'Content pages';
/** Everything a published website reads from the CMS as a visitor, and widgets that cannot be published. */
export function needs(site: Site) {
  const reads = new Map<string, Need>();
  const sends = new Map<string, Need>();
  const problems: Problem[] = [];
  const read = (source: string, fields: string[], place?: Place, item?: string, key = source) => {
    const need = reads.get(key) ?? {
      source,
      fields: [],
      items: [],
      places: []
    };
    reads.set(key, need);
    need.fields = [...new Set([...need.fields, ...fields.filter(Boolean)])];
    if (item && !need.items.includes(item)) need.items.push(item);
    if (place) need.places.push(place);
  };
  for (const font of site.theme?.fonts ?? [])
    if (!fromTheme(font) && inUse(site, font.name)) for (const { id } of font.files) read(fontLibrary, ['parts', 'licence'], undefined, id);
  const picture = (id?: string, place?: Place) => id && read(library, ['picture', 'alt'], place, id);
  for (const page of site.pages) {
    page.blocks.forEach((b, block) => {
      const place = {
        page: page.name,
        kind: b.kind as string,
        id: page.id,
        block
      };
      const bad = (reason: Problem['reason'], source = '') =>
        problems.push({
          key: page.id + ':' + block,
          reason,
          source,
          fields: [],
          places: [place]
        });
      if (b.kind === 'Entry list' && !b.settings?.of) bad('setup');
      if (b.kind === 'Articles') read('articles', ['title', 'summary'], place);
      if (feeds.includes(b.kind)) {
        const o = b.settings ?? {};
        const source = o.source ?? 'articles';
        const title = o.titleField ?? 'title';
        if (!source || !title || [collection, library, fontLibrary].includes(source)) bad('setup');
        else read(source, [title, o.bodyField ?? 'summary', o.filterField ?? ''], place);
      }
      if (forms.includes(b.kind)) {
        const spec = formSpec(b);
        if (!spec.source || [collection, library, fontLibrary].includes(spec.source) || spec.questions.some((q) => !q.field))
          bad('form', spec.source);
        else {
          const need = sends.get(spec.source) ?? { source: spec.source, fields: [], items: [], places: [] };
          need.fields = [...new Set([...need.fields, ...fieldsOf(spec)])];
          need.places.push(place);
          sends.set(spec.source, need);
        }
      }
      picture(b.image, place);
      picture(b.settings?.darkImage, place);
      for (const entry of b.settings?.entries ?? []) picture(entry.image, place);
    });
    for (const { band } of page.grids) picture(band?.image);
    picture(page.seo?.image);
  }
  // A widget that names a field too many must not stop the pages, so they are read apart.
  for (const page of contentPages(site)) {
    const { source } = page.entries!;
    read(source, fieldsFor(page), { page: page.name, kind: contentKind, id: page.id, block: -1 }, undefined, page.id);
  }
  picture(site.seo?.image);
  picture(site.seo?.icon);
  return { reads: [...reads.values()], sends: [...sends.values()], problems };
}

const automatic = ['id', 'status', 'created_at', 'updated_at', 'published_at'];
/** Ask the CMS as a visitor. Every problem returned here would stop the build. */
export async function findProblems(site: Site): Promise<Problem[]> {
  const { reads, sends, problems } = needs(site);
  // Visitors get the same refusal for a collection that does not exist. Only an administrator sees them all.
  const collections = (await api.me()).admin ? (await api.getSchema()).collections : null;
  const exists = (source: string, fields: string[]) => {
    if (!collections) return true;
    const known = collections.find((c) => c.name === source)?.fields.map((f) => f.name);
    return !!known && fields.every((f) => known.includes(f) || automatic.includes(f));
  };
  const found = await Promise.all(
    reads.map(async ({ source, fields, items, places }): Promise<Problem | null> => {
      const answers = items.length
        ? await Promise.all(items.map((id) => visitorAccess(source, fields, id)))
        : [await visitorAccess(source, fields)];
      const reason = (['private', 'missing'] as const).find((r) => answers.includes(r));
      if (!reason) return null;
      const [first] = places;
      const key = first?.kind === contentKind ? 'pages:' + first.id : source;
      return { key, reason: exists(source, fields) ? reason : 'missing', source, fields, places };
    })
  );
  // Only an administrator can see what the Public role may write.
  const allowed = collections && sends.length ? await api.getPermissions(PUBLIC_ROLE_ID) : null;
  for (const { source, fields, places } of sends) {
    const problem = (reason: Problem['reason']) =>
      problems.push({ key: 'answers:' + source, reason, source, fields, places });
    const rule = allowed?.find((p) => p.collection === source && p.action === 'create');
    if (!exists(source, fields)) problem('missing');
    else if (allowed && !(rule && (!rule.fields || fields.every((f) => rule.fields!.includes(f))))) problem('send');
    else if ((await visitorAccess(source, ['id'])) === 'open') problem('exposed');
  }
  const listed: Problem[] = [];
  for (const p of found) {
    if (!p) continue;
    // Letting visitors read a collection is one decision, whatever shows it.
    const same = p.reason === 'private' && listed.find((q) => q.reason === 'private' && q.source === p.source);
    if (!same) listed.push(p);
    else {
      same.fields = [...new Set([...same.fields, ...p.fields])];
      same.places.push(...p.places);
    }
  }
  return [...listed, ...problems];
}

/** Entries that cannot have a page of their own, because their address is taken. */
export const clashes = (site: Site, stock: Stock): Problem[] =>
  survey(site, stock).clashes.map((clash) => {
    const page = site.pages.find((p) => p.id === clash.page)!;
    const place = { page: page.name, kind: contentKind, id: page.id, block: -1 };
    return { key: 'address:' + clash.path, reason: 'clash', source: page.entries!.source, fields: [], places: [place], clash };
  });
const some = (n: number, one: string, many = one + 's') => n.toLocaleString('en') + ' ' + (n === 1 ? one : many);
/** What each content page becomes, such as "248 pages, 21 list pages and 6 categories". */
export function contentNote(site: Site, stock: Stock) {
  return survey(site, stock).counts.map(({ page, entries, lists, topics, topicPages }) => {
    const parts = [some(entries, 'entry', 'entries'), lists && some(lists + topicPages, 'list page'), topics && some(topics, 'category', 'categories')].filter(
      (v) => !!v
    );
    return page.name + ': ' + (parts.length > 1 ? parts.slice(0, -1).join(', ') + ' and ' + parts.at(-1) : parts[0]) + '.';
  });
}
/** Entries that are new, changed or gone since a version went live. */
export function entryChanges(site: Site, stock: Stock, live: LiveVersion | null): Change[] {
  const before = readable(live?.document);
  if (!live?.paths || !before) return [];
  const known = new Set(live.paths);
  return contentPages(site).flatMap((page) => {
    const old = before.pages.find((p) => p.id === page.id);
    // With another address or collection every entry is new, and the change of the setup says so.
    if (!old?.entries || !stock[page.id] || old.path !== page.path || old.entries.source !== page.entries!.source) return [];
    const base = baseOf(page);
    const entries = used(page, stock);
    const paths = new Set(entries.map((e) => base + '/' + e.slug));
    const added = entries.filter((e) => !known.has(base + '/' + e.slug)).length;
    const edited = entries.filter((e) => known.has(base + '/' + e.slug) && Date.parse(e.edited) > Date.parse(live.at ?? '')).length;
    const gone = live.paths!.filter((p) => baseOf({ path: p }) === base && !paths.has(p) && !site.pages.some((q) => q.path === p)).length;
    const note = [added && added + ' new', edited && edited + ' changed', gone && gone + ' removed'].filter((v) => !!v).join(', ');
    return note ? [{ title: 'Entries of ' + page.name, note: note + '.', tag: 'Edited' as const }] : [];
  });
}

/** Give visitors read access to these fields only. Returns what `takeBack` needs to undo it. */
export async function letVisitorsRead(source: string, fields: string[]) {
  const all = await api.getPermissions(PUBLIC_ROLE_ID);
  const before = all.find((p) => p.collection === source && p.action === 'read') ?? null;
  const next: Permission = before
    ? {
        ...before,
        fields: before.fields && [...new Set([...before.fields, ...fields])]
      }
    : {
        collection: source,
        action: 'read',
        fields,
        filter: null,
        validation: null,
        presets: null
      };
  await api.setPermissions(PUBLIC_ROLE_ID, [...all.filter((p) => p !== before), next]);
  return before;
}
export async function takeBack(source: string, before: Permission | null, action: 'read' | 'create' = 'read') {
  const all = await api.getPermissions(PUBLIC_ROLE_ID);
  const rest = all.filter((p) => !(p.collection === source && p.action === action));
  await api.setPermissions(PUBLIC_ROLE_ID, before ? [...rest, before] : rest);
}

/** Nobody without an account can read this collection any more. Returns what was allowed before. */
export async function closeToVisitors(source: string) {
  const all = await api.getPermissions(PUBLIC_ROLE_ID);
  const before = all.find((p) => p.collection === source && p.action === 'read') ?? null;
  await takeBack(source, null);
  return before;
}

export function dropWidgets(site: Site, places: Place[]) {
  // From the last one, so that the positions of the others stay right.
  for (const { id, block } of [...places].sort((a, b) => b.block - a.block)) {
    const page = site.pages.find((p) => p.id === id);
    if (page?.blocks[block]) remove(page, block);
  }
}

/** How the Publish tab names the files that a website keeps in a collection. */
export const shared: Record<string, { title: string; missing: string; closed: string; opens: string; done: string; allow: string }> = {
  [library]: {
    title: 'Pictures',
    missing: 'A picture on this website was deleted from the media library. Choose another one in the editor.',
    closed: 'Visitors are not allowed to see your media library yet.',
    opens: 'Pictures and their descriptions become public. File names stay private.',
    done: 'Visitors can see your pictures.',
    allow: 'Let visitors see pictures'
  },
  [fontLibrary]: {
    title: 'Fonts',
    missing: 'The files of a font on this website were deleted. Add the font again under Theme in the editor.',
    closed: 'Visitors are not allowed to load the fonts you added yet.',
    opens: 'The font files and their licences become public. A browser needs them to show the text.',
    done: 'Visitors can load your fonts.',
    allow: 'Let visitors load fonts'
  }
};

export type Change = {
  title: string;
  note: string;
  tag: 'Edited' | 'Added' | 'Removed';
};
/** What visitors would notice between two versions. Moving a page on the storyboard does not count. */
export function changes(before: Site, after: Site): Change[] {
  const list: Change[] = [];
  const same = (a: unknown, b: unknown) => JSON.stringify(a) === JSON.stringify(b);
  const whole = [
    !same(before.theme, after.theme) && 'theme',
    !same(before.package, after.package) && 'installed theme',
    !same(before.package?.scripts, after.package?.scripts) && 'which scripts of the theme run',
    !same(before.widgets, after.widgets) && 'saved widgets',
    !same(before.seo, after.seo) && 'search and sharing',
    !same(before.forms, after.forms) && 'how forms work',
    before.engine !== after.engine && 'website engine',
    !same(before.visits, after.visits) && 'returning visitors',
    !same(before.connections, after.connections) && 'connections',
    !same(before.code, after.code) && 'custom code',
    !same(before.banner, after.banner) && 'cookie banner',
    !same(before.app, after.app) && 'app and offline'
  ].filter((v) => v !== false);
  if (whole.length)
    list.push({
      title: 'Whole website',
      note: 'Changed: ' + whole.join(', ') + '.',
      tag: 'Edited'
    });
  for (const page of after.pages) {
    const old = before.pages.find((p) => p.id === page.id);
    if (!old) {
      list.push({
        title: page.name,
        note: 'New page at ' + page.path + '.',
        tag: 'Added'
      });
      continue;
    }
    const parts = [
      (old.name !== page.name || old.path !== page.path) && 'name or address',
      !same(old.blocks, page.blocks) && 'content',
      !same(old.grids, page.grids) && 'layout',
      !same(old.links, page.links) && 'links',
      !same(old.seo, page.seo) && 'search and sharing',
      !same(old.entries, page.entries) && 'content page setup'
    ].filter((v) => v !== false);
    if (parts.length)
      list.push({
        title: page.name,
        note: 'Changed: ' + parts.join(', ') + '.',
        tag: 'Edited'
      });
  }
  for (const page of before.pages)
    if (!after.pages.some((p) => p.id === page.id))
      list.push({
        title: page.name,
        note: 'Visitors can no longer open this page.',
        tag: 'Removed'
      });
  return list;
}
/** A saved document as a website, or null when an older version cannot be read. */
export function readable(document: unknown) {
  try {
    return document ? parseSite(document) : null;
  } catch {
    return null;
  }
}

/** One row for each version: when it was first published and by whom, and the newest copy to restore. */
export function versions(history: Release[]) {
  const rows = new Map<number, Release>();
  for (const release of history) {
    const newest = rows.get(release.number);
    rows.set(release.number, newest ? { ...release, id: newest.id } : release);
  }
  return [...rows.values()].sort((a, b) => b.number - a.number);
}

const listed = (parts: string[]) => new Intl.ListFormat('en').format(parts);
/** "2 new and 1 changed in Stories." */
export const newsNote = (news: News[]) =>
  news.length
    ? listed(
        news.map(
          ({ name, added, edited, gone }) =>
            listed([added && added + ' new', edited && edited + ' changed', gone && gone + ' removed'].filter((v) => !!v) as string[]) +
            ' in ' +
            name
        )
      ) + '.'
    : 'Newest content.';
/** Automatic versions in a row become one row, except the live one. */
export function folded(rows: Release[], live?: number) {
  const groups: Release[][] = [];
  for (const row of rows) {
    const group = groups.at(-1);
    const joins = (r?: Release) => !!r?.auto && r.number !== live;
    if (group && joins(row) && joins(group[0])) group.push(row);
    else groups.push([row]);
  }
  return groups;
}
/** What each choice means for the place of the website. Netlify's prices were checked in December 2026. */
export function rhythmNote(when: Rhythm, provider: string, where: string, pages: number) {
  if (provider === 'netlify')
    return {
      warn: when !== 'week',
      text:
        'This website goes to Netlify. ' +
        {
          soon: 'Each update uses 15 credits. With more than 20 updates a month, the free plan runs out and Netlify pauses the website.',
          hour: 'Updates every hour can use 360 credits a day. The free plan has 300 a month.',
          day: 'Daily updates can use up to 465 credits a month. The free plan has 300.',
          week: 'Weekly updates use up to 75 credits a month. The free plan has 300.'
        }[when]
    };
  return {
    warn: false,
    text:
      'Goes to ' +
      where +
      ', where the website is live now. ' +
      {
        soon: 'A build of ' + some(pages, 'page') + ' takes a few seconds.',
        hour: 'At most 24 updates a day.',
        day: 'At most one update a day.',
        week: 'At most one update a week.'
      }[when]
  };
}
/** When the next update goes out. */
export function nextNote({ when, waiting }: Automatic) {
  if (when === 'soon')
    return waiting ? some(waiting.count, 'change') + (waiting.count === 1 ? ' goes' : ' go') + ' out in a few minutes.' : 'Next: about 2 minutes after a change.';
  return 'Next: ' + { hour: 'on the hour', day: 'at 06:00', week: 'on Monday at 06:00' }[when] + ', if something changed.';
}

export function pagesNote(site: Site, total = site.pages.length) {
  const lost = unreachable(site).map((p) => p.name);
  const count = some(total, 'page');
  if (!lost.length)
    return {
      ok: true,
      text: total === 1 ? '1 page.' : count + '. Every page can be reached from Home.'
    };
  return {
    ok: false,
    text: count + '. No link leads to ' + lost.join(', ') + '. You can still publish.'
  };
}

export const message = (e: unknown) => (e instanceof Error ? e.message : describeError(e));

const types: Record<string, string> = {
  woff2: 'font/woff2',
  woff: 'font/woff',
  ttf: 'font/ttf',
  otf: 'font/otf',
  svg: 'image/svg+xml',
  jpg: 'image/jpeg'
};
/** One built page for a sandboxed frame. It cannot request files, so its styles, fonts and pictures travel inside the page. */
export function framed({ files, assets }: Build, path: string) {
  const policy =
    "default-src 'none'; style-src 'unsafe-inline'; img-src data:; font-src data:; base-uri 'none'; form-action 'none'";
  return (
    '<meta http-equiv="Content-Security-Policy" content="' +
    policy +
    '">' +
    (files[path] ?? '')
      .replace(/<link rel="stylesheet" href="\/(site-[a-f0-9]{16}\.css)">/, (whole, name) =>
        assets?.[name]
          ? '<style>' + new TextDecoder().decode(Uint8Array.from(atob(assets[name]), (c) => c.charCodeAt(0))) + '</style>'
          : whole
      )
      // Code widgets run nothing here.
      .replace(/<iframe [^>]*\bsrc="\/box-[^>]*><\/iframe>/g, '<p style="border:1px dashed;padding:24px;text-align:center">Code does not run in this preview.</p>')
      .replace(/ srcset="[^"]*"|<link rel="icon"[^>]*>/g, '')
      .replace(/( src="|url\(')\/((?:font|img)-[a-f0-9]{16}\.(\w+))/g, (whole, start, name, ext) =>
        assets?.[name] ? start + 'data:' + (types[ext] ?? 'image/' + ext) + ';base64,' + assets[name] : whole
      )
  );
}
