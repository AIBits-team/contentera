<!-- The Publish view of Website Studio: checks with fixes, one button to go live, and versions to go back to. -->
<script lang="ts">
  import ThemeStopped from './ThemeStopped.svelte';
  import type { ThemeStop } from './themes';
  import { onMount, untrack } from 'svelte';
  import { api } from '../api';
  import type { Permission, WorkflowMode } from '../api/types';
  import { library } from '../studio/media';
  import Icon from '../components/Icon.svelte';
  import Alert from '../components/kit/Alert.svelte';
  import Button from '../components/kit/Button.svelte';
  import Dialog from '../components/kit/Dialog.svelte';
  import Page from './Page.svelte';
  import Places, { type Choice } from './Places.svelte';
  import AnswerStore from './AnswerStore.svelte';
  import AppCard from './AppCard.svelte';
  import AutoUpdates from './AutoUpdates.svelte';
  import Engine from './Engine.svelte';
  import FormReach from './FormReach.svelte';
  import { completeStore, letVisitorsSend } from './answers';
  import { feeds, forms } from './catalog';
  import {
    asks,
    codes,
    nameOf,
    outside,
    reasons,
    signals,
    signature,
    whereElement,
    whereRuns,
    withoutOutside,
    type Outside
  } from './connections';
  import { elementName, styleClass } from './element';
  import { address } from './consent';
  import CodeLines from './CodeLines.svelte';
  import { openTheme } from './themed.svelte';
  import { dayOf, type ThemeScript } from './themes';
  import { contentPages, survey, type Clash, type Stock } from './entries';
  import { loadBrief } from './stock.svelte.ts';
  import { stateField } from './form';
  import { diagnose } from './checks';
  import { editableSite, type Block, type Site } from './site';
  import type { Loaded } from './storage';
  import {
    addressOf,
    changes,
    clashes,
    contentKind,
    contentNote,
    entryChanges,
    closeToVisitors,
    credits,
    delivery,
    dropWidgets,
    findProblems,
    folded,
    framed,
    letVisitorsRead,
    liveHost,
    local,
    message,
    newsNote,
    nextNote,
    pagesNote,
    readable,
    shared,
    takeBack,
    versions,
    type Build,
    type Managed,
    type Problem,
    type Release,
    type Review,
    type Status
  } from './publishing';

  let {
    site,
    name,
    loaded,
    store,
    approve,
    change,
    undo,
    openSearch,
    chooseIcon,
    openChecks,
    openPart,
    working = $bindable(false),
    badge = $bindable({ text: '', tone: '' })
  }: {
    site: Site;
    name: string;
    loaded: Loaded | null;
    /** Save the draft, and approve it for visitors. Both return what is saved. */
    store: () => Promise<Loaded>;
    approve: () => Promise<Loaded>;
    change: (edit: (s: Site) => void) => void;
    undo: () => void;
    openSearch: () => void;
    /** Opens the library for the icon of the website. */
    chooseIcon: () => void;
    openChecks: () => void;
    /** Shows a page in the editor, with this element selected. */
    openPart: (page: string, node?: string) => void;
    working?: boolean;
    badge?: { text: string; tone: string };
  } = $props();

  type Fix = { key: string; title: string; text: string; after?: string; undo: () => Promise<void> | void };
  let user = $state(false),
    admin = $state(false),
    status = $state.raw<Status | null>(null),
    statusError = $state(''),
    problems = $state.raw<Problem[] | null>(null),
    fixes = $state.raw<Fix[]>([]),
    workflows = $state.raw<Record<string, WorkflowMode | undefined>>({}),
    build = $state.raw<Build | null>(null),
    checkError = $state(''),
    /** The theme could not draw a page: found by a check, or while publishing. */
    checkStop = $state.raw<ThemeStop>(),
    stopped = $state.raw<ThemeStop>(),
    told = $state(false),
    error = $state(''),
    notice = $state('');
  let place = $state('here'),
    choosing = $state<Choice | null>(null),
    keepLists = $state(true),
    asking = $state(0),
    step = $state(-1),
    busy = $state(false),
    copied = $state(false),
    agreed = $state(''),
    leaving = $state(false),
    turning = $state(false),
    timing = $state(false),
    unfolded = $state<number[]>([]);
  let path = $state('/'),
    phone = $state(false),
    space = $state(0);
  const controller = new AbortController();
  const key = $derived(JSON.stringify(site));
  const id = $derived(loaded?.id ?? '');

  const target = $derived(status?.targets.find((t) => t.name === place) ?? null);
  const spot = $derived(
    target
      ? { label: providerName(target.provider), address: addressOf(target), url: 'https://' + addressOf(target) }
      : { label: 'This computer', address: liveHost, url: 'http://' + liveHost }
  );
  const live = $derived((target ? target.live : status?.live) ?? null);
  // Without the website service or administrator rights a publisher can still approve.
  const canGoLive = $derived(local && admin && !!status);
  // Releases made before versions kept their content are compared with the approved website.
  let stock = $state.raw<Stock>({});
  const contents = $derived(contentPages(site));
  const total = $derived(contents.every((p) => stock[p.id]) ? survey(site, stock).total : site.pages.length);
  const entryNews = $derived(entryChanges(site, stock, live));
  const auto = $derived(status?.updates?.[place]);
  /** Content that changes without the design: entries, and lists that nothing else keeps up to date. */
  const moving = $derived.by(() => {
    const shown = live && readable(live.document);
    if (!shown) return false;
    return contentPages(shown).length > 0 || (!live.refresh && hasLists(shown));
  });
  // With automatic updates, new entries need nobody.
  const diff = $derived(
    live ? [...changes(readable(live.document) ?? loaded?.published ?? site, site), ...(auto?.on ? [] : entryNews)] : []
  );
  // Code of other companies. What visitors already get was reviewed before.
  const running = $derived(codes(site));
  const reviewed = $derived(live ? codes(readable(live.document) ?? {}) : []);
  const fresh = $derived(
    running.flatMap((s) => {
      const before = reviewed.find((v) => v.key === s.key);
      return before?.sign === s.sign ? [] : [{ ...s, before, tag: before ? 'Changed' : 'New' }];
    })
  );
  /** The code of theme scripts by theme and version. The document has only what somebody allowed. */
  let themeCode = $state.raw<Record<string, ThemeScript[]>>({});
  const scriptCode = (on: Site | null | undefined, file: string) => {
    const chosen = on?.package;
    const script = chosen && themeCode[chosen.id + '@' + chosen.version]?.find((s) => s.file === file);
    // Only the code that was allowed is the code that runs.
    return script && script.digest === chosen.scripts?.[file]?.digest ? script.code : '';
  };
  $effect(() => {
    if (!fresh.some((s) => s.theme)) return;
    for (const chosen of [site.package, live && readable(live.document)?.package]) {
      const at = chosen && chosen.id + '@' + chosen.version;
      if (!at || untrack(() => themeCode[at])) continue;
      openTheme(chosen).then(({ scripts }) => (themeCode = { ...themeCode, [at]: scripts }), () => undefined);
    }
  });
  const placeOf = (s: Outside, on: Site) => (s.snippet ? whereRuns(s.snippet, on) : s.element ? whereElement(s.element, on) : '');
  /** Elements with styles of their own, and the events. Neither brings code from outside. */
  const styled = $derived(site.pages.flatMap((p) => p.blocks.flatMap((b) => (styleClass(b) ? [elementName(b, p)] : []))));
  const events = $derived(signals(site));
  const receivers = $derived(outside(site).map((s) => nameOf(s.id)));
  const freshKey = $derived(fresh.map((s) => s.sign).join());
  const unseen = $derived(canGoLive && fresh.length > 0 && agreed !== freshKey);
  const mode = $derived(step >= 0 ? 'publishing' : !live ? 'before' : diff.length ? 'changed' : 'live');
  const unsaved = $derived(!loaded || JSON.stringify(loaded.site) !== key);
  const waiting = $derived(unsaved || !loaded?.published || loaded.version > 0);
  const hasLists = (s: Site) => s.pages.some((p) => p.blocks.some((b) => b.kind === 'Articles' || feeds.includes(b.kind)));
  const lists = $derived(hasLists(site));
  const formCount = $derived(site.pages.reduce((n, p) => n + p.blocks.filter((b) => forms.includes(b.kind)).length, 0));
  /** The website goes to another server, and nobody said yet how its forms work there. */
  const cut = $derived(!!target && formCount > 0 && !site.forms);
  /** People sign in to Contentera at the address of this website, so outside code there could act for them. */
  const unsafe = $derived(
    running.length > 0 &&
      !!target &&
      [target.domain, target.address?.domain].some((d) => !!d && !!status?.signIn?.includes(d))
  );
  const todo = $derived((problems?.length ?? 0) + (cut ? 1 : 0) + (unsafe ? 1 : 0));
  let storing = $state.raw<Problem | null>(null);
  const rows = $derived(versions(status?.history ?? []));
  const pages = $derived(pagesNote(site, total));
  const pictures = $derived(problems?.find((p) => p.source === library));
  const others = $derived(diagnose(site).filter((f) => !['seo', 'map'].includes(f.target ?? '')).length);
  const steps = $derived([
    'Build ' + (total === 1 ? '1 page' : total.toLocaleString('en') + ' pages'),
    'Check what visitors see',
    target ? 'Send it to ' + target.domain : 'Switch to the new version'
  ]);
  const visible = $derived(site.pages.find((p) => p.path === path) ?? site.pages[0]);
  const width = $derived(phone ? 390 : 1280);
  const scale = $derived(space ? Math.min(1, space / width) : 1);
  const lastEvent = $derived(target?.events[0]);

  $effect(() => {
    badge =
      mode === 'publishing'
        ? { text: 'Publishing', tone: '' }
        : !status
          ? { text: waiting ? 'Draft' : 'Approved', tone: '' }
          : mode === 'before'
            ? { text: 'Not live yet', tone: '' }
            : auto?.stopped
              ? { text: 'Update stopped', tone: 'warn' }
            : mode === 'live'
              ? { text: 'Live', tone: 'ok' }
              : {
                  text: 'Live, ' + (diff.length === 1 ? '1 change' : diff.length + ' changes') + ' waiting',
                  tone: 'warn'
                };
  });
  $effect(() => {
    working = busy || step >= 0;
  });

  function providerName(provider: string) {
    if (provider === 'pages') return 'Cloudflare Pages';
    if (provider === 'netlify') return 'Netlify';
    if (provider === 'workers') return 'Cloudflare';
    return ['vps', 'remote'].includes(provider) ? 'Your own server' : 'Your web address';
  }
  function call<T>(action: string, body: object = {}) {
    return delivery<T>(id, action, body, controller.signal);
  }
  const remembered = () => 'contentera.publish.place.' + id;
  async function refresh() {
    if (!local || !admin || !id) return;
    try {
      status = await call<Status>('history');
      statusError = '';
      if (!status.targets.some((t) => t.name === place)) place = 'here';
    } catch (e) {
      if (controller.signal.aborted) return;
      status = null;
      statusError = message(e);
    }
  }
  // Automatic updates make new versions while this view is open.
  $effect(() => {
    if (!auto?.on) return;
    const timer = setInterval(async () => {
      if (busy || step >= 0) return;
      try {
        const next = await call<Status>('history');
        if (!busy && JSON.stringify(next) !== JSON.stringify(status)) status = next;
      } catch {
        // The next look tells.
      }
    }, 20000);
    return () => clearInterval(timer);
  });
  onMount(() => {
    void (async () => {
      admin = (await api.me()).admin;
      user = true;
      place = localStorage.getItem(remembered()) ?? 'here';
      await refresh();
    })().catch((e) => (statusError = message(e)));
    // Only to say whether drafts of a collection stay private.
    void api
      .getSchema()
      .then((s) => (workflows = Object.fromEntries(s.collections.map((c) => [c.name, c.workflow]))))
      .catch(() => {});
    return () => controller.abort();
  });

  let round = 0;
  async function check() {
    const mine = ++round;
    checkError = '';
    checkStop = undefined;
    try {
      const found = await findProblems(site);
      // Only what visitors can read can be counted.
      const open = contents.filter((p) => !found.some((f) => f.places.some((v) => v.kind === contentKind && v.id === p.id)));
      const lists = await Promise.all(open.map((p) => loadBrief(p, true)));
      if (mine !== round) return;
      stock = Object.fromEntries(open.map((p, i) => [p.id, lists[i]]));
      found.push(...clashes(site, stock));
      problems = found;
      build = null;
      if (found.length || !local || !id) return;
      const result = await call<Build>('check', { document: editableSite(site) }).catch((e) => {
        // A missing service is shown under "Where it goes".
        if (mine === round && status) {
          checkError = message(e);
          checkStop = stopOf(e);
        }
        return null;
      });
      if (mine === round) build = result;
    } catch (e) {
      if (mine === round) checkError = message(e);
    }
  }
  const seen = $derived(status ? status.active + ':' + live?.id : '');
  $effect(() => {
    void key;
    void seen;
    if (untrack(() => step >= 0)) return;
    const timer = setTimeout(() => void check(), 300);
    return () => clearTimeout(timer);
  });

  async function run(task: () => Promise<void>) {
    if (busy) return;
    busy = true;
    error = notice = '';
    try {
      await task();
    } catch (e) {
      if (!controller.signal.aborted) error = message(e);
    } finally {
      busy = false;
    }
  }
  const stopOf = (e: unknown) => (e as { details?: { theme?: ThemeStop } }).details?.theme;
  async function copyStop() {
    const { name, version, section, reason, pages } = stopped!;
    await navigator.clipboard.writeText([name + ' ' + version, 'Section: ' + section, reason, 'Pages: ' + pages.map((p) => p.name).join(', ')].join('\n'));
    told = true;
  }
  function titleOf(p: Problem) {
    if (shared[p.source]) return shared[p.source].title;
    if (p.clash) return p.places[0].page;
    const kinds = [...new Set(p.places.map((v) => v.kind))];
    return kinds.join(', ') + ' on ' + [...new Set(p.places.map((v) => v.page))].join(', ');
  }
  function reasonOf(p: Problem) {
    const more = p.places.length > 1;
    if (p.clash)
      return p.clash.fixed
        ? 'An entry has the address of another page, ' + p.clash.path + '. Give it another slug, or leave it out.'
        : p.clash.entries.length + ' entries have the same address, ' + p.clash.path + '. Give one of them another slug, or leave it out.';
    if (p.places.every((v) => v.kind === contentKind))
      return p.reason === 'missing'
        ? 'The collection ' + p.source + ' or one of its fields does not exist any more. Change the setup on the Storyboard.'
        : 'These pages show ' + p.source + ', but visitors are not allowed to read them yet.';
    if (p.reason === 'form')
      return p.source ? 'A question has no place for its answers yet.' : 'Choose where the answers go before you publish.';
    if (p.reason === 'send') return 'Visitors are not allowed to send answers yet.';
    if (p.reason === 'exposed') return 'Everyone on the internet can read these answers. Keep them private before you publish.';
    if (p.reason === 'missing' && p.key.startsWith('answers:'))
      return 'The collection for these answers, or one of its fields, does not exist any more. Set up answers again.';
    const verb = (one: string, many: string) => (more ? 'These widgets ' + many : 'This widget ' + one);
    if (p.reason === 'setup') return verb('has', 'have') + ' no collection to show. Choose one in the editor, or remove it.';
    if (p.reason === 'missing')
      return shared[p.source]
        ? shared[p.source].missing
        : verb('shows ', 'show ') + p.source + ', but that collection or one of its fields does not exist.';
    return shared[p.source]
      ? shared[p.source].closed
      : verb('lists ', 'list ') + p.source + ', but visitors are not allowed to read them yet.';
  }
  function privacyOf(p: Problem) {
    if (shared[p.source]) return shared[p.source].opens;
    return workflows[p.source] === 'draft_publish'
      ? 'Only published ' + p.source + ' become public. Drafts stay private.'
      : 'Every entry in ' + p.source + ' becomes public, because this collection has no drafts.';
  }
  function allow(p: Problem) {
    void run(async () => {
      const before: Permission | null = await letVisitorsRead(p.source, p.fields);
      fixes = [
        ...fixes.filter((f) => f.key !== p.key),
        {
          key: p.key,
          title: titleOf(p),
          text: shared[p.source]?.done ?? 'Visitors can read ' + p.source + '.',
          undo: () => takeBack(p.source, before)
        }
      ];
      await check();
    });
  }
  /** Allow visitors to send answers, or stop them from reading those. */
  function protect(p: Problem) {
    void run(async () => {
      const sending = p.reason === 'send';
      const before = sending ? await letVisitorsSend(p.source, p.fields, p.fields.includes(stateField)) : await closeToVisitors(p.source);
      fixes = [
        ...fixes.filter((f) => f.key !== p.key),
        {
          key: p.key,
          title: titleOf(p),
          text: sending ? 'Visitors can send answers, but cannot read them.' : 'Only your team can read the answers.',
          undo: () => takeBack(p.source, before, sending ? 'create' : 'read')
        }
      ];
      await check();
    });
  }
  /** The form of a problem, as it is on the website now. */
  const formAt = (p: Problem) => site.pages.find((v) => v.id === p.places[0]?.id)?.blocks[p.places[0].block];
  async function complete(p: Problem) {
    const block = formAt(p);
    if (!block) return;
    await run(async () => {
      const settings = await completeStore(block);
      keep(p, settings);
    });
  }
  function keep(p: Problem, settings: Block['settings']) {
    const { id: at, block } = p.places[0];
    change((s) => (s.pages.find((v) => v.id === at)!.blocks[block].settings = settings));
  }
  function drop(p: Problem) {
    const title = titleOf(p);
    change((s) => dropWidgets(s, p.places));
    fixes = [
      ...fixes.filter((f) => f.key !== p.key),
      { key: p.key, title, text: 'Removed from the website.', after: key, undo }
    ];
  }
  /** Takes the newest of the entries with one address off the website. It stays in the collection. */
  function leaveOut(p: Problem, { page: at, entries, fixed }: Clash) {
    const newest = [...entries].sort((a, b) => b.at.localeCompare(a.at))[0];
    const gone = fixed ? entries.map((e) => e.id) : [newest.id];
    change((s) => {
      const target = s.pages.find((v) => v.entries && v.id === at)!.entries!;
      target.without = [...(target.without ?? []), ...gone];
    });
    fixes = [
      ...fixes.filter((f) => f.key !== p.key),
      { key: p.key, title: titleOf(p), text: newest.title + ' is left out. It stays in the collection.', after: key, undo }
    ];
  }
  function reverse(fix: Fix) {
    void run(async () => {
      await fix.undo();
      fixes = fixes.filter((f) => f !== fix);
      await check();
    });
  }

  async function send(release: string) {
    if (!target) return;
    status = await call<Status>('external', {
      release,
      options: {
        name: target.name,
        revision: target.revision,
        previous: target.events[0]?.id ?? null,
        verifyOnly: false
      }
    });
  }
  /** `bare` leaves out the connected services and the cookie banner. The draft keeps them. */
  function publish(bare = false) {
    asking = 0;
    leaving = false;
    const shown = bare ? [] : signature(site);
    void run(async () => {
      try {
        step = 0;
        if (!loaded) await store();
        build = await call<Build>('check', { document: editableSite(bare ? withoutOutside(site) : site) });
        step = 1;
        await approve();
        const review = await call<Review>('review', { options: { outside: !bare } });
        build = review;
        step = 2;
        const action = target ? 'stage' : keepLists && lists ? 'deploy-live' : 'deploy';
        const result = await call<Status>(action, {
          digest: review.digest,
          active: review.active,
          options: { outside: shown }
        });
        status = result;
        if (target) await send(result.history[0].id);
        notice =
          'Version ' +
          (target ? result.history[0].number : result.live?.number) +
          (bare ? ' is published without outside code.' : ' is published.');
        fixes = [];
      } catch (e) {
        const reason = message(e);
        stopped = stopOf(e);
        told = false;
        await refresh();
        throw Error(target ? reason : reason + ' Nothing changed for visitors.', { cause: e });
      } finally {
        step = -1;
      }
    });
  }
  /** Takes outside code off the version that is live. The draft and its other changes stay as they are. */
  function quiet() {
    turning = false;
    void run(async () => {
      if (!live) return;
      const result = await call<Status>('quiet', {
        release: live.id,
        active: status?.active,
        options: { staged: !!target }
      });
      status = result;
      if (target) await send(result.history[0].id);
      notice = 'Outside code is off. Visitors get the website without it from now on.';
    });
  }
  function approveOnly() {
    void run(async () => {
      await approve();
      notice = 'Approved. Visitors see it after an administrator puts it live.';
    });
  }
  /** Updates the website now, with what an administrator decided about a stopped update. */
  function update(options: { gone?: number; leave?: string[] } = {}) {
    void run(async () => {
      const result = await call<Status & { sent: boolean }>('update', { options: { place, ...options } });
      status = result;
      if (result.sent) notice = 'Version ' + live?.number + ' is published.';
      else if (!auto?.stopped) notice = 'Nothing new. Visitors see the newest entries.';
    });
  }
  function leaveOutNow({ page: at, entries, fixed }: { page: string; entries: { id: string; at: string }[]; fixed: boolean }) {
    const [newest] = [...entries].sort((a, b) => b.at.localeCompare(a.at));
    const leave = fixed ? entries.map((e) => e.id) : [newest.id];
    // The draft leaves it out too. Otherwise the next publish would stop at the same address.
    if (site.pages.some((p) => p.id === at && p.entries))
      change((s) => {
        const { entries: setup } = s.pages.find((p) => p.id === at)!;
        setup!.without = [...new Set([...(setup!.without ?? []), ...leave])];
      });
    update({ leave });
  }
  function restore(release: Release) {
    void run(async () => {
      if (target) await send(release.id);
      else status = await call<Status>('rollback', { release: release.id, active: status?.active });
      asking = 0;
      notice = 'Version ' + release.number + ' is live again.';
    });
  }
  /** Open the dialog about places, without the error of an earlier action. */
  function open(choice: Choice) {
    error = '';
    choosing = choice;
  }
  /** Send a version again that did not arrive. */
  function resend() {
    choosing = null;
    void run(async () => {
      if (!lastEvent) return;
      await send(lastEvent.release);
      notice = 'Version ' + (target?.live?.number ?? '') + ' is published.';
    });
  }
  const awaited = $derived(target?.address && !target.address.live ? target.name : '');
  // A new address can take a day. It is checked when this view opens, and each minute while it stays open.
  $effect(() => {
    const name = awaited;
    if (!name) return;
    const look = async () => {
      if (busy || step >= 0) return;
      try {
        const next = await call<Status>('cloud-check', { options: { name } });
        if (!busy) status = next;
      } catch {
        await refresh();
      }
    };
    untrack(() => void look());
    const timer = setInterval(() => void look(), 60000);
    return () => clearInterval(timer);
  });
  function recheck() {
    void run(async () => {
      if (!target || !lastEvent) return;
      status = await call<Status>('external', {
        release: lastEvent.release,
        options: { name: target.name, revision: target.revision, previous: lastEvent.id, verifyOnly: true }
      });
    });
  }
  /** Download the newest version. A website without one is approved and saved first, not put live. */
  function download(options: object = { provider: 'static' }) {
    void run(async () => {
      let release = rows[0];
      if (!release) {
        await approve();
        const review = await call<Review>('review');
        status = await call<Status>('stage', {
          digest: review.digest,
          active: review.active,
          options: { outside: signature(site) }
        });
        release = versions(status.history)[0];
      }
      const zip = await call<Blob>('export', { release: release.id, options });
      save(zip, name.toLowerCase().replace(/[^a-z0-9]+/g, '-') + '-version-' + release.number + '.zip');
      choosing = null;
      notice = 'Version ' + release.number + ' is downloaded.';
    });
  }
  /** Change a connected place. The server package is a file, everything else answers with JSON. */
  async function manage(action: string, options: object) {
    let result: Managed | null = null;
    await run(async () => {
      if (action === 'server-package') return save(await call<Blob>(action, { options }), 'contentera-server.zip');
      result = await call<Managed>(action, { options });
      // The accounts of a new key change nothing yet.
      if (action === 'cloud-accounts') return;
      status = result;
      if (!status.targets.some((t) => t.name === place)) place = 'here';
    });
    return result;
  }
  function save(file: Blob, as: string) {
    const a = document.createElement('a');
    a.href = URL.createObjectURL(file);
    a.download = as;
    a.click();
    setTimeout(() => URL.revokeObjectURL(a.href), 30000);
  }
  function choose(next: string) {
    place = next;
    asking = 0;
    localStorage.setItem(remembered(), next);
    choosing = null;
  }
  async function copy() {
    await navigator.clipboard.writeText(spot.url);
    copied = true;
    setTimeout(() => (copied = false), 2000);
  }
  const today = (at: string | number) => new Date(at).toDateString() === new Date().toDateString();
  const clock = (at: string | number) => new Date(at).toLocaleTimeString(undefined, { hour: '2-digit', minute: '2-digit' });
  const when = (at: string) =>
    today(at)
      ? 'today at ' + clock(at)
      : new Date(at).toLocaleString(undefined, { day: 'numeric', month: 'long', hour: '2-digit', minute: '2-digit' });
  const day = (at: string) => (today(at) ? 'today' : new Date(at).toLocaleDateString(undefined, { day: 'numeric', month: 'long' }));
  const upper = (text: string) => text[0].toUpperCase() + text.slice(1);

  const rowClass = 'flex flex-wrap items-start gap-3.5 border-t border-line-soft pt-4';
  const growClass =
    'min-w-0 flex-[1_1_0] wrap-anywhere [&>button.link]:ml-[calc(-1_*_12px)] [&>button.link]:self-start';
  const buttonsClass = 'mt-2.5 flex flex-wrap items-center gap-x-2.5 gap-y-1.5';
  const rowClass2 =
    'm-0 flex flex-wrap items-start gap-3.5 border-t border-line-soft pt-4 text-sm text-muted';
  const titleClass = 'flex flex-wrap items-center gap-x-2.5 gap-y-1.5';
  const panelClass =
    'flex min-w-0 flex-col items-stretch gap-3.5 rounded-lg bg-panel p-6 shadow-card @max-[900px]:p-4 [&>button.link]:ml-[calc(-1_*_12px)] [&>button.link]:self-start';
  const titleClass2 = 'flex flex-wrap items-center justify-between gap-x-2.5 gap-y-1.5';
  const columnClass = 'flex min-w-0 flex-col gap-5 @max-[900px]:contents';
  const buttonClass =
    'min-h-9.5 border-transparent bg-transparent px-3.5 py-0 aria-pressed:bg-panel aria-pressed:shadow-[0_1px_4px_rgb(0_0_0_/_0.14)]';
</script>

{#snippet versionRow(v: Release)}
  <div class={rowClass}>
    <div class={growClass}>
      <div class={titleClass}>
        <b class="font-label">Version {v.number}</b>
        {#if live?.number === v.number}<span class="tag ok">Live</span>{/if}
        {#if v.auto}<span class="tag">Automatic</span>{/if}
      </div>
      <p class="m-0 text-sm text-muted">{upper(when(v.at))}{v.by ? ' by ' + v.by : ''}{v.auto ? '. ' + newsNote(v.auto) : ''}</p>
    </div>
    {#if live?.number !== v.number && asking !== v.number}<button class="self-center"
        disabled={busy || !canGoLive}
        aria-label={'Go back to version ' + v.number}
        onclick={() => (asking = v.number)}
      >
        Go back
      </button>{/if}
    {#if asking === v.number}
      <div class="flex-[1_1_100%] rounded-md bg-page px-4 py-3.5">
        <p class="m-0">
          Visitors see version {v.number} right away{target ? ' at ' + target.domain : ''}. The other versions
          and your draft are kept.{auto?.on ? ' Automatic updates turn off.' : ''}
        </p>
        {#if !target && status?.other !== null}<p class="m-0">
            {status?.other || 'Another website'} is live here now and gets replaced.
          </p>{/if}
        <div class={buttonsClass}>
          <Button variant="primary" {busy} onclick={() => restore(v)}>Go back to this version</Button>
          <Button variant="link" disabled={busy} onclick={() => (asking = 0)}>Cancel</Button>
        </div>
      </div>
    {/if}
  </div>
{/snippet}

{#snippet autoRows()}
  {@const stopped = auto?.on ? auto.stopped : undefined}
  {#if stopped}
    <div class={rowClass}>
      <span class="text-warn-fg"><Icon name="warning" size={22} /></span>
      <div class={growClass}>
        {#if stopped.kind === 'gone'}
          <b class="font-label">{stopped.gone} of {stopped.before} {stopped.name.toLowerCase()} are gone</b>
          <p class="m-0 text-sm text-muted">
            Automatic updates stopped before removing their pages. Visitors still see version {live?.number}. If you
            removed them on purpose, publish without them.
          </p>
        {:else}
          <b class="font-label">
            {stopped.fixed ? 'An entry has the address of another page' : stopped.entries.length + ' ' + stopped.name.toLowerCase() + ' have the same address'}
          </b>
          <p class="m-0 text-sm text-muted">
            {stopped.path}. Give {stopped.fixed ? 'the entry' : 'one of them'} another slug. The website then updates by
            itself. Visitors still see version {live?.number}.
          </p>
        {/if}
        <div class={buttonsClass}>
          <a class="button" href={'/content/' + stopped.source} target="_blank">Open the entries</a>
          {#if stopped.kind === 'gone'}
            <Button variant="link" disabled={busy} onclick={() => update({ gone: stopped.gone })}>Publish without them</Button>
          {:else}
            <Button variant="link" disabled={busy} onclick={() => leaveOutNow(stopped)}>{stopped.fixed ? 'Leave it out' : 'Leave the newer one out'}</Button>
          {/if}
        </div>
      </div>
    </div>
  {/if}
  <div class={rowClass}>
    <span class={auto?.on && !stopped && !auto.trouble ? 'text-ok-fg' : 'text-muted'}><Icon name="refresh" size={22} /></span>
    <div class={growClass}>
      <div class={titleClass}>
        <b class="font-label">Automatic updates</b>
        {#if !auto?.on}<span class="tag">Off</span>
        {:else if stopped}<span class="tag warn">{stopped.kind === 'gone' ? 'Waiting for you' : 'Waiting'}</span>
        {:else if auto.trouble}<span class="tag warn">Trying again</span>
        {:else}<span class="tag ok">On</span>{/if}
      </div>
      {#if !auto?.on}
        <p class="m-0 text-sm text-muted">Visitors keep seeing this version until you publish.</p>
      {:else if stopped?.kind === 'gone'}
        <p class="m-0 text-sm text-muted">They go on after you publish, or when the {stopped.name.toLowerCase()} are back.</p>
      {:else if stopped}
        <p class="m-0 text-sm text-muted">
          {auto.waiting
            ? (auto.waiting.count === 1 ? '1 change is' : auto.waiting.count + ' changes are') + ' waiting since ' + (today(auto.waiting.since) ? clock(auto.waiting.since) : when(new Date(auto.waiting.since).toISOString())) + '.'
            : 'New entries are waiting.'}
        </p>
      {:else}
        {#if auto.trouble}<p class="m-0 text-sm text-warn-fg">The last update did not work. {auto.trouble}</p>{/if}
        {#if auto.last}<p class="m-0 text-sm text-muted">Last update {when(auto.last.at)}: {newsNote(auto.last.news)}</p>{/if}
        <p class="m-0 text-sm text-muted">{auto.trouble ? 'Visitors still see version ' + live?.number + '. Contentera tries again by itself.' : nextNote(auto)}</p>
      {/if}
      <div class={buttonsClass}>
        {#if auto?.on && !stopped}<button disabled={busy} onclick={() => update()}>Update now</button>{/if}
        <Button
          variant="link"
          disabled={busy}
          onclick={() => {
            error = '';
            timing = true;
          }}>Change</Button
        >
      </div>
    </div>
  </div>
{/snippet}

{#snippet versionList()}
  <section class="flex min-w-0 flex-col items-stretch gap-3.5 rounded-lg bg-panel p-6 shadow-card @max-[900px]:order-2 @max-[900px]:p-4 [&>button.link]:ml-[calc(-1_*_12px)] [&>button.link]:self-start" aria-label="Versions">
    <h2 class="m-0 text-lg">Versions</h2>
    {#each folded(rows, live?.number) as group (group[0].number)}
      {@const [newest] = group}
      {@const oldest = group[group.length - 1]}
      {#if group.length === 1 || unfolded.includes(oldest.number)}
        {#each group as v (v.number)}{@render versionRow(v)}{/each}
      {:else}
        <div class={rowClass}>
          <div class={growClass}>
            <b class="font-label">{group.length} automatic updates</b>
            <p class="m-0 text-sm text-muted">
              Versions {oldest.number} to {newest.number}, {day(oldest.at) === day(newest.at) ? 'from ' + day(oldest.at) : 'from ' + day(oldest.at) + ' to ' + day(newest.at)}.
            </p>
          </div>
          <Button variant="link" class="self-center" onclick={() => (unfolded = [...unfolded, oldest.number])}>Show</Button>
        </div>
      {/if}
    {:else}
      <p class={rowClass2}>
        Nothing published yet. Each time you publish, a version is kept here so you can go back to it.
      </p>
    {/each}
    {#if auto?.on && rows.length > 1}
      <p class={rowClass2}>
        Going back to an older version turns automatic updates off. Otherwise the next one would undo it.
      </p>
    {/if}
  </section>
{/snippet}

{#snippet checked(ok: boolean, title: string, text: string)}
  <div class={rowClass}>
    <span class={['[&.bad]:text-warn-fg! [&.good]:text-ok-fg', ok ? 'good' : 'bad']}><Icon name={ok ? 'check-circle' : 'warning'} size={22} /></span>
    <div class={growClass}><b class="font-label">{title}</b><p class="m-0 text-sm text-muted">{text}</p></div>
  </div>
{/snippet}

{#snippet problemRows()}
  {#if unsafe}
    <div class={rowClass}>
      <span class="bad text-warn-fg"><Icon name="warning" size={22} /></span>
      <div class={growClass}>
        <div class={titleClass}><b class="font-label">Use another address</b><span class="tag warn">Needs you</span></div>
        <p class="m-0 text-sm text-muted">
          {spot.address} is also where you sign in to Contentera. Outside code there could act with your account. Give
          the website its own address, or publish it without the code.
        </p>
        <div class="flex flex-wrap items-center gap-2">
          <button disabled={busy} onclick={() => open('place')}>Change address</button>
          {#if todo === 1}{@render withoutCode()}{/if}
        </div>
      </div>
    </div>
  {/if}
  {#if cut && target}
    <div class={rowClass}>
      <span class="bad text-warn-fg"><Icon name="warning" size={22} /></span>
      <div class={growClass}>
        <div class={titleClass}><b class="font-label">Your {formCount === 1 ? 'form' : 'forms'} cannot reach Contentera</b><span class="tag warn">Needs you</span></div>
        <FormReach
          where={spot.label}
          check={(address) => call('form-address', { options: { address } })}
          save={(reach) => change((s) => (s.forms = reach))}
        />
      </div>
    </div>
  {/if}
  {#each problems ?? [] as p (p.key)}
    <div class={rowClass}>
      <span class="bad text-warn-fg"><Icon name="warning" size={22} /></span>
      <div class={growClass}>
        <div class={titleClass}><b class="font-label">{titleOf(p)}</b><span class="tag warn">Needs a fix</span></div>
        <p class="m-0 text-sm text-muted">{reasonOf(p)}</p>
        <div class={buttonsClass}>
          {#if (p.reason === 'send' || p.reason === 'exposed') && admin}<button disabled={busy} onclick={() => protect(p)}>
              {p.reason === 'send' ? 'Let visitors send answers' : 'Keep answers private'}
            </button>{/if}
          {#if p.reason === 'form' && p.source && admin}<button disabled={busy} onclick={() => complete(p)}>Add the missing fields</button>
          {:else if p.reason === 'form' || (p.reason === 'missing' && p.key.startsWith('answers:'))}<button disabled={busy} onclick={() => (storing = p)}>Set up answers</button>{/if}
          {#if p.reason === 'private' && admin}<button disabled={busy} onclick={() => allow(p)}>
              {shared[p.source]?.allow ?? 'Let visitors read ' + p.source}
            </button>{/if}
          {#if p.clash}
            <a class="button" href={'/content/' + p.source} target="_blank">Open the entries</a>
            <Button variant="link" disabled={busy} onclick={() => leaveOut(p, p.clash!)}>{p.clash.fixed ? 'Leave it out' : 'Leave the newer one out'}</Button>
          {/if}
          {#if !shared[p.source] && !p.places.some((v) => v.kind === contentKind)}<Button variant="link" disabled={busy} onclick={() => drop(p)}>
              Remove the {p.places.length > 1 ? 'widgets' : 'widget'}
            </Button>{/if}
        </div>
        {#if p.reason === 'private'}
          <p class="m-0 text-sm text-muted">
            {admin ? privacyOf(p) : 'An administrator can allow this on the Public role.'}
          </p>
        {/if}
      </div>
    </div>
  {/each}
  {#each fixes.filter((f) => !problems?.some((p) => p.key === f.key)) as f (f.key)}
    <div class={rowClass}>
      <span class="good text-ok-fg"><Icon name="check-circle" size={22} /></span>
      <div class={growClass}>
        <b class="font-label">{f.title}</b>
        <p class="m-0 text-sm text-muted">{f.text}</p>
        {#if !f.after || f.after === key}<Button
            variant="link"
            disabled={busy}
            onclick={() => reverse(f)}
          >
            Undo
          </Button>{/if}
      </div>
    </div>
  {/each}
{/snippet}

{#snippet contentRows()}
  {#if contents.length && contents.every((p) => stock[p.id])}
    {@render checked(true, contentKind, contentNote(site, stock).join(' '))}
    {@render checked(total < 20000, 'Website size', total.toLocaleString('en') + ' pages. Cloudflare Pages takes up to 20,000 files.')}
    {#if !site.seo?.url && contents.some((p) => p.entries!.feed)}
      {@render checked(false, 'RSS feed', 'Add a web address under Search and sharing. Without it, the website has no feed. You can still publish.')}
    {/if}
  {/if}
{/snippet}

{#snippet refusedKey()}
  {#if target?.refused}
    <Alert tone="danger" flush>
      {spot.label} no longer accepts your key. It may have ended or been deleted.
    </Alert>
    <button disabled={busy} onclick={() => open('settings')}>Connect again</button>
  {/if}
{/snippet}

{#snippet whereCard()}
  <section class={panelClass} aria-label="Where it goes">
    <div class={titleClass2}>
      <h2 class="m-0 text-lg">Where it goes</h2>
      {#if canGoLive}<Button variant="link" disabled={busy} onclick={() => open('place')}>Change</Button>{/if}
    </div>
    {#if canGoLive}
      <div class="flex items-center gap-3.5 text-link">
        <Icon name="globe" size={24} />
        <div><b class="font-label text-fg">{spot.label}</b><p class="m-0 text-sm text-muted">{spot.address}</p></div>
      </div>
      {#if !target && status?.other !== null}
        <Alert tone="warn" flush>
          {status?.other || 'Another website'} is live here now. Publishing {name} replaces it. You can put it back
          from its own Publish page.
        </Alert>
      {/if}
      {#if target}{@render refusedKey()}{/if}
      {#if target && formCount && site.forms}
        <div>
          <p class="m-0 text-sm text-muted">
            {site.forms.address
              ? 'Forms send answers to Contentera at ' + site.forms.address + '.'
              : 'Forms show an email button to ' + site.forms.email + ' instead.'}
          </p>
          <Button variant="link" disabled={busy} onclick={() => change((s) => delete s.forms)}>Change how forms work</Button>
        </div>
      {/if}
      {#if target?.provider === 'netlify'}<p class="m-0 text-sm text-muted">{credits}</p>{/if}
      {#if lists && !target}
        <label class="flex gap-3 text-control text-fg">
          <input class="size-5 flex-none" type="checkbox" bind:checked={keepLists} />
          <span>
            Keep article lists up to date
            <small class="block text-sm font-normal text-muted">New articles appear within a minute, without publishing again.</small>
          </span>
        </label>
      {/if}
      {@render publishButton('Publish website')}
    {:else}
      {#if statusError}<Alert tone="warn" flush>{statusError}</Alert>
        <button disabled={busy} onclick={() => void refresh()}>Try again</button>
      {:else if !local}
        <p class="m-0 text-sm text-muted">
          Websites go live from the computer that serves them, with the admin open at localhost:8081. Here you can
          approve the changes.
        </p>
      {:else if !id}<p class="m-0 text-sm text-muted">Save the website first. Then choose where it goes.</p>
      {:else if user && !admin}<p class="m-0 text-sm text-muted">
          You can approve the changes. An administrator then puts the website live.
        </p>
      {:else}<p class="m-0 text-sm text-muted" role="status">Looking for the live website…</p>{/if}
      {#if local && id && !statusError && (admin || !user)}
        <!-- Nothing to press until the service has answered. -->
      {:else if !id}
        <Button variant="primary" {busy} onclick={() => run(async () => {
          await store();
          await refresh();
        })}>Save website</Button>
      {:else if waiting && loaded?.canPublish}
        <Button {busy} onclick={approveOnly}>Approve changes</Button>
      {:else if waiting}<p class="m-0 text-sm text-muted">A publisher can approve this website.</p>
      {:else}<a class="button" href={'/sites/' + id} target="_blank" rel="noreferrer">
          <Icon name="external" size={18} />Public site
        </a>{/if}
    {/if}
  </section>
{/snippet}

{#snippet publishButton(label: string)}
  {@const count = todo}
  {#if count || checkError || !problems}
    <button class="primary w-full" disabled>
      {count ? 'Fix ' + (count === 1 ? '1 item' : count + ' items') + ' to publish' : label}
    </button>
  {:else if unseen}
    <button class="primary w-full" disabled>Review 1 item to publish</button>
  {:else if waiting && !loaded?.canPublish}
    <button class="primary w-full" disabled>{label}</button>
    <p class="m-0 text-sm text-muted">A publisher must approve these changes first.</p>
  {:else}
    <button class="primary w-full" disabled={busy} onclick={() => publish()}>{label}</button>
  {/if}
  {#if running.length && !count && !checkError && problems && (!waiting || loaded?.canPublish)}{@render withoutCode()}{/if}
{/snippet}

{#snippet withoutCode()}
  <Button variant="link" class="whitespace-normal" disabled={busy} onclick={() => (leaving = true)}>Publish without outside code</Button>
{/snippet}

{#snippet codeRow()}
  {#if fresh.length}
    <div class={rowClass}>
      <span class={unseen ? 'bad text-warn-fg' : 'good text-ok-fg'}><Icon name={unseen ? 'warning' : 'check-circle'} size={22} /></span>
      <div class={growClass}>
        <div class={titleClass}><b class="font-label">Outside code</b>{#if unseen}<span class="tag warn">Needs a review</span>{/if}</div>
        <p class="m-0 text-sm text-muted">This code will run on your website. It can see what visitors do and type there.</p>
        {#each fresh as s (s.key)}
          <div class="mt-3 border-t border-line-soft pt-3">
            <div class={titleClass2}><b class="min-w-0 font-label wrap-anywhere">{s.name}</b>
              {#if s.element?.block.code?.ai}<span class="tag">Written with AI</span>{/if}{#if s.element?.box}<span class="tag">Closed box</span>{/if}<span class="tag">{s.tag}</span>
            </div>
            {#if s.snippet || s.element}
              {@const now = placeOf(s, site)}
              {@const was = s.before && placeOf(s.before, readable(live?.document) ?? site)}
              <p class="m-0 text-sm text-muted">{now}.{s.element?.box ? ' It cannot see the rest of the page.' : ''}</p>
              {#if was && was !== now}<p class="m-0 text-sm text-muted">Before: {was}.</p>{/if}
              <details class="mt-1 text-sm" open={!!s.before && s.before.code !== s.code}>
                <summary class="min-h-11 cursor-pointer content-center text-link">Code</summary>
                <CodeLines name={s.name} before={s.before?.code} code={s.code} />
              </details>
            {:else if s.theme}
              {@const code = scriptCode(site, s.theme.file)}
              {@const was = s.before && live && scriptCode(readable(live.document), s.theme.file)}
              <p class="m-0 text-sm text-muted">From {s.theme.name} {s.theme.version}. Allowed on {dayOf(s.theme.on)}.</p>
              <details class="mt-1 text-sm" open={!!was && was !== code}>
                <summary class="min-h-11 cursor-pointer content-center text-link">Code</summary>
                {#if code}<CodeLines name={s.name} before={was || code} {code} />{:else}<p class="m-0 text-muted">The code cannot be shown now. Open it in the Theme tab.</p>{/if}
              </details>
            {:else if s.service && s.service !== 'search'}
              <p class="m-0 text-sm text-muted">
                {s.code}. Every page{site.banner?.own ? '' : ', after the visitor accepts ' + reasons(s.service)}.
              </p>
              <details class="mt-1 text-sm">
                <summary class="min-h-11 cursor-pointer content-center text-link">Code address</summary>
                <code class="block rounded-md bg-page p-3 font-mono wrap-anywhere">{address[s.service](s.code)}</code>
              </details>
            {/if}
          </div>
        {/each}
        {#if canGoLive}
          <label class="mt-3 flex gap-3 border-t border-line-soft pt-4">
            <input
              class="size-5 flex-none"
              type="checkbox"
              checked={!unseen}
              onchange={(e) => (agreed = e.currentTarget.checked ? freshKey : '')}
            />
            <span>I know this code and want it on this website.</span>
          </label>
        {:else}<p class="mx-0 mt-3 mb-0 text-sm text-muted">An administrator reviews this before it goes live.</p>{/if}
      </div>
    </div>
  {/if}
{/snippet}

<div class="@container h-full overflow-auto bg-page text-md [--button-radius:980px] [--control-min:44px]">
  <div class="mx-auto flex max-w-shell flex-col gap-6 px-11 pt-9 pb-14 @max-[900px]:px-4 @max-[900px]:pt-6 @max-[900px]:pb-10">
    <div>
      <h1 class="m-0 text-xl wrap-anywhere">{live ? name + ' is live' : 'Publish ' + name}</h1>
      <p class="mx-0 mt-2 mb-0 text-body text-fg-2">
        {#if mode === 'publishing'}This takes a few seconds.
        {:else if mode === 'live'}Visitors can see it now at {spot.address}.
        {:else if mode === 'changed'}Visitors see version {live?.number}. Your latest changes are not live yet.
        {:else if checkError}The website could not be checked.
        {:else if !problems}Checking what visitors can see…
        {:else if todo}{todo === 1 ? 'One thing' : todo + ' things'} to fix, then
          your website can go live.
        {:else if unseen}Look at the new outside code, then your website can go live.
        {:else}Everything is ready. Your website can go live.{/if}
      </p>
    </div>
    {#if error && !choosing && !timing && !stopped}<Alert tone="danger" flush>{error}</Alert>{/if}
    {#if notice}<p class="m-0 flex items-center gap-2 text-ok-fg" role="status"><Icon name="check-circle" size={20} />{notice}</p>{/if}
    <div class="grid grid-cols-[minmax(0,1.25fr)_minmax(0,1fr)] items-start gap-5 @max-[900px]:grid-cols-1">
      <div class={columnClass}>
        <section class="preview flex min-w-0 flex-col items-stretch gap-3.5 rounded-lg bg-panel p-6 shadow-card @max-[900px]:order-1 @max-[900px]:p-4 [&>button.link]:ml-[calc(-1_*_12px)] [&>button.link]:self-start" aria-label="Preview">
          <div class={titleClass2}>
            <h2 class="m-0 text-lg">{mode === 'live' ? 'What visitors see' : 'What visitors will see'}</h2>
            <div class="flex flex-wrap items-center gap-x-2.5 gap-y-1.5">
              <select aria-label="Page to preview" bind:value={path}>
                {#each site.pages as p (p.id)}<option value={p.path}>{p.name}</option>{/each}
              </select>
              <div class="inline-flex rounded-pill bg-page p-0.75" role="group" aria-label="Screen size">
                <button class={buttonClass} aria-pressed={!phone} onclick={() => (phone = false)}>Computer</button>
                <button class={buttonClass} aria-pressed={phone} onclick={() => (phone = true)}>Phone</button>
              </div>
            </div>
          </div>
          <div class="rounded-md bg-page p-4">
            <div class="mx-auto h-140 overflow-hidden rounded-[10px] shadow-[0_0_0_1px_var(--color-line-soft)]" style:max-width={phone ? '390px' : null} bind:clientWidth={space}>
              <div
                class="[transform-origin:0_0] bg-white [font-family:system-ui] text-field leading-[normal] font-normal text-[#172125] [color-scheme:light]"
                style:width={width + 'px'}
                style:height={560 / scale + 'px'}
                style:transform={'scale(' + scale + ')'}
              >
                {#if build?.files[visible.path]}<iframe class="block size-full border-0"
                    sandbox=""
                    referrerpolicy="no-referrer"
                    title={visible.name + ' as visitors get it'}
                    srcdoc={framed(build, visible.path)}
                  ></iframe>
                {:else}<div class="canvas h-full overflow-hidden" inert>
                    {#key visible.id}<Page
                        theme={site.theme}
                        page={visible}
                        index={site.pages.indexOf(visible)}
                        play={{}}
                      />{/key}
                  </div>{/if}
              </div>
            </div>
          </div>
          <p class="m-0 text-sm text-muted">
            {#if problems?.length}Items that need a fix are missing or empty here.
            {:else if build}These are the pages visitors get. Animations and videos do not play in this preview.
            {:else}Preview of your draft.{/if}
          </p>
        </section>
        {#if mode === 'before' || mode === 'publishing'}{@render versionList()}{/if}
        {#if canGoLive}
          <section class="flex min-w-0 flex-col items-stretch gap-3.5 rounded-lg bg-panel p-6 shadow-card @max-[900px]:order-3 @max-[900px]:p-4 [&>button.link]:ml-[calc(-1_*_12px)] [&>button.link]:self-start" aria-label="Other places">
            <h2 class="m-0 text-lg">Other places</h2>
            <div class={rowClass}>
              <div class={growClass}><b class="font-label">A public website</b><p class="m-0 text-sm text-muted">Cloudflare Pages, Netlify or your own server.</p></div>
              <button class="self-center" disabled={busy} onclick={() => open('pages')}>Connect</button>
            </div>
            <div class={rowClass}>
              <div class={growClass}>
                <b class="font-label">Website files</b>
                <p class="m-0 text-sm text-muted">
                  {rows.length
                    ? 'Version ' + rows[0].number + ' in one ZIP file.'
                    : 'One ZIP file. This saves version 1 without putting it live.'}
                </p>
              </div>
              <button class="self-center" disabled={busy || (!rows.length && (!!problems?.length || unseen))} onclick={() => download()}>
                Download
              </button>
            </div>
          </section>
        {/if}
      </div>
      <div class={columnClass}>
        {#if mode === 'publishing'}
          <section class={['first', panelClass]} aria-label="Publishing">
            <h2 class="m-0 text-lg">Publishing {name}</h2>
            <p class="m-0 text-sm text-muted">Visitors keep seeing the current website until the last step.</p>
            <progress class="h-2 w-full accent-accent" max={steps.length} value={step} aria-label="Progress"></progress>
            <div class="flex flex-col gap-3.5" aria-live="polite">
              {#each steps as text, i (i)}
                <div class={rowClass}>
                  <span class={['[&.good]:text-ok-fg [&.later]:text-muted! [&.now]:text-link', i < step ? 'good' : i === step ? 'now' : 'later']}>
                    <Icon name={i < step ? 'check-circle' : i === step ? 'loading' : 'clock'} size={22} />
                  </span>
                  <b class="min-w-0 flex-[1_1_0] font-label wrap-anywhere [&>button.link]:ml-[calc(-1_*_12px)] [&>button.link]:self-start">{text}</b>
                  <span class="text-sm text-muted">{i < step ? 'Done' : i === step ? 'Working' : 'Next'}</span>
                </div>
              {/each}
            </div>
          </section>
        {:else}
          {#if mode === 'before'}
            <section class={['first', panelClass]} aria-label="Checks">
              <div class={titleClass2}>
                <h2 class="m-0 text-lg">Before you publish</h2>
                {#if todo}<span class="tag warn">{todo} to fix</span>
                {:else if unseen}<span class="tag warn">1 to review</span>
                {:else if problems && !checkError}<span class="tag ok">Ready</span>{/if}
              </div>
              {#if checkStop}<ThemeStopped stop={checkStop} live={live ? when(live.at) : undefined} open={openPart} />
              {:else if checkError}<Alert tone="danger" flush>{checkError}</Alert>{/if}
              {#if checkError}
                <button disabled={busy} onclick={() => void check()}>Check again</button>{/if}
              {#if !problems && !checkError}<p class={rowClass2} role="status">Checking as a visitor…</p>{/if}
              {@render problemRows()}
              {@render codeRow()}
              {#if styled.length}{@render checked(
                  true,
                  'Stylesheets',
                  styled.length + ' for ' + new Intl.ListFormat('en').format([...new Set(styled)]) + '. A stylesheet only changes how that element looks and loads nothing from outside.'
                )}{/if}
              {#if events.length}{@render checked(
                  receivers.length > 0,
                  'Events',
                  receivers.length
                    ? (events.length === 1 ? '1 event' : events.length + ' events') + ' for ' + new Intl.ListFormat('en').format(receivers) + '.'
                    : 'No service is connected, so nobody receives them.'
                )}{/if}
              {#if asks(site).length}{@render checked(
                  !site.banner?.own,
                  'Cookie banner',
                  site.banner?.own
                    ? 'You use your own banner. Outside code loads right away.'
                    : 'Statistics and marketing wait until the visitor accepts.'
                )}{/if}
              {@render checked(pages.ok, 'Pages and links', pages.text)}
              {@render contentRows()}
              {#if problems && !pictures}{@render checked(true, 'Pictures', 'All pictures are ready for visitors.')}{/if}
              <div class={rowClass}>
                <span class="later text-muted"><Icon name="globe" size={22} /></span>
                <div class={growClass}>
                  <div class={titleClass}><b class="font-label">Search and sharing</b><span class="tag">Optional</span></div>
                  <p class="m-0 text-sm text-muted">
                    {site.seo?.url
                      ? 'Search engines and shared links use ' + site.seo.url + '.'
                      : 'Add a web address so search engines and shared links work.'}
                  </p>
                  {#if !site.seo?.url}<Button variant="link" onclick={openSearch}>Add web address</Button>{/if}
                </div>
              </div>
              {#if others}
                <div class={rowClass}>
                  <span class="later text-muted"><Icon name="info" size={22} /></span>
                  <div class={growClass}>
                    <div class={titleClass}>
                      <b class="font-label">{others === 1 ? '1 suggestion' : others + ' suggestions'}</b><span class="tag">Optional</span>
                    </div>
                    <p class="m-0 text-sm text-muted">Small things that make the website easier to read and use.</p>
                    <Button variant="link" onclick={openChecks}>Show suggestions</Button>
                  </div>
                </div>
              {/if}
            </section>
            {@render whereCard()}
          {:else}
            {#if mode === 'changed'}
              <section class={['first', panelClass]} aria-label="Changes">
                <div class={titleClass2}>
                  <h2 class="m-0 text-lg">{diff.length === 1 ? '1 change' : diff.length + ' changes'} to publish</h2>
                  {#if todo}<span class="tag warn">{todo} to fix</span>
                  {:else if unseen}<span class="tag warn">1 to review</span>
                  {:else if problems && !checkError}<span class="tag ok">Checks passed</span>{/if}
                </div>
                {#if checkStop}<ThemeStopped stop={checkStop} live={live ? when(live.at) : undefined} open={openPart} />
              {:else if checkError}<Alert tone="danger" flush>{checkError}</Alert>{/if}
              {#if checkError}
                  <button disabled={busy} onclick={() => void check()}>Check again</button>{/if}
                {@render problemRows()}
                {@render codeRow()}
                {@render contentRows()}
                {#each diff as c, i (i)}
                  <div class={rowClass}>
                    <div class={growClass}><b class="font-label">{c.title}</b><p class="m-0 text-sm text-muted">{c.note}</p></div>
                    <span class="tag self-center">{c.tag}</span>
                  </div>
                {/each}
                {@render publishButton('Publish changes')}
                <p class="m-0 text-sm text-muted">
                  Goes to {spot.label === 'This computer' ? 'this computer' : spot.label}, {spot.address}. Visitors
                  see version {live?.number} until then.
                </p>
              </section>
            {/if}
            <section class={panelClass} class:first={mode === 'live'} aria-label="Live website">
              <div class={titleClass2}><h2 class="m-0 text-lg">Live website</h2>
                {#if auto?.on && auto.stopped}<span class="tag warn">Update stopped</span>{:else}<span class="tag ok">Live</span>{/if}</div>
              <div class="flex items-center gap-3 rounded-md bg-page py-1.5 pr-1.5 pl-4">
                <span class="min-w-0 flex-1 wrap-anywhere">{spot.address}</span>
                <Button variant="link" onclick={() => void copy()}>{copied ? 'Copied' : 'Copy link'}</Button>
              </div>
              <a
                class="button w-full"
                class:primary={mode === 'live'}
                href={spot.url}
                target="_blank"
                rel="noreferrer"
              >
                <Icon name="external" size={18} />Open website
              </a>
              {@render refusedKey()}
              {#if lastEvent && lastEvent.state !== 'Verified'}
                <Alert tone="warn" flush>
                  {lastEvent.state === 'Upload failed'
                    ? 'The last upload failed. Visitors still get the version before it.'
                    : 'The website was sent, but ' + spot.address + ' does not show the new version yet.'}
                </Alert>
                {#if lastEvent.state !== 'Upload failed'}<button disabled={busy} onclick={recheck}>
                    Check the address again
                  </button>
                {:else if !target?.refused}<button disabled={busy} onclick={resend}>Send it again</button>{/if}
              {/if}
              {#if live}
                {@render checked(
                  true,
                  live.pages === 1 ? '1 page is live' : live.pages.toLocaleString('en') + ' pages are live',
                  'Version ' + live.number + ', live since ' + when(live.at) + '.'
                )}
                {#if moving && canGoLive}{@render autoRows()}{/if}
                {#if lists}
                  <div class={rowClass}>
                    <span class="later text-muted"><Icon name="clock" size={22} /></span>
                    <div class={growClass}>
                      <b class="font-label">Article lists</b>
                      <p class="m-0 text-sm text-muted">
                        {live.refresh
                          ? 'Refresh within a minute of publishing an article.'
                          : auto?.on
                            ? 'Change with the automatic updates.'
                            : 'Stay as they are until you publish again.'}
                      </p>
                      {#if mode === 'live' && !live.refresh && !auto?.on}<Button variant="link" disabled={busy} onclick={() => publish()}>
                          Publish again
                        </Button>{/if}
                    </div>
                  </div>
                {/if}
              {/if}
              {#if !target}
                <div class={rowClass}>
                  <span class="later text-muted"><Icon name="globe" size={22} /></span>
                  <div class={growClass}>
                    <b class="font-label">This computer only</b>
                    <p class="m-0 text-sm text-muted">
                      Other people cannot open localhost. Connect your own web address to share it.
                    </p>
                  </div>
                </div>
              {/if}
              {#if target?.owner !== undefined}
                <div class={rowClass}>
                  <span class={target.address?.live ? 'text-ok-fg' : 'text-muted'}><Icon name="globe" size={22} /></span>
                  <div class={growClass}>
                    <b class="font-label">{target.address?.live ? 'Your own address works' : 'Your own web address'}</b>
                    <p class="m-0 text-sm text-muted">
                      {#if target.address?.live}{target.domain} still works too.
                      {:else if target.address}Waiting for {target.address.domain}. {target.domain} works meanwhile.
                      {:else}Use an address you bought, such as www.example.com.{/if}
                    </p>
                    {#if !target.address?.live}<Button
                        variant="link"
                        disabled={busy}
                        onclick={() => open('address')}
                      >
                        {target.address ? 'Show the setup' : 'Add address'}
                      </Button>{/if}
                  </div>
                </div>
                <div class={rowClass}>
                  <div class={growClass}>
                    <b class="font-label">{spot.label}</b>
                    <p class="m-0 text-sm text-muted">Connected to {target.owner || 'your account'}.</p>
                  </div>
                  <button disabled={busy} onclick={() => open('settings')}>Settings</button>
                </div>
              {/if}
              {#if reviewed.length}
                <div class={rowClass}>
                  <span class="later text-muted"><Icon name="connect" size={22} /></span>
                  <div class={growClass}>
                    <b class="font-label">Outside code</b>
                    <p class="m-0 text-sm text-muted">{new Intl.ListFormat('en').format(reviewed.map((s) => s.name))}.</p>
                    {#if canGoLive}<Button class="self-start" disabled={busy} onclick={() => (turning = true)}>Turn off now</Button>{/if}
                  </div>
                </div>
              {/if}
              <Button variant="link" disabled={busy} onclick={() => open('place')}>
                Change where it goes
              </Button>
            </section>
            {@render versionList()}
          {/if}
        {/if}
        {#if mode !== 'publishing'}<AppCard
            {site}
            live={!!live && !!readable(live.document)?.app}
            address={target ? spot.address : ''}
            {busy}
            {chooseIcon}
            save={(app) =>
              change((s) => {
                if (app) s.app = app;
                else delete s.app;
              })}
          />
          <Engine
            engine={site.engine}
            needed={contents.length > 0}
            disabled={busy}
            save={(engine) => change((s) => (s.engine = engine))}
          />{/if}
      </div>
    </div>
  </div>
</div>
{#if leaving}
  <Dialog open title="Publish without outside code?" onclose={() => (leaving = false)}>
    <p>
      Visitors get the website without services, custom code, scripts of the theme and the cookie banner. Everything stays in the draft, so
      you can publish it again later.
    </p>
    {#if mode === 'changed'}<p>Your other changes in the draft go live too.</p>{/if}
    <p>Use this if outside code breaks the website.</p>
    {#snippet footer()}
      <Button variant="link" onclick={() => (leaving = false)}>Cancel</Button>
      <Button variant="primary" onclick={() => publish(true)}>Publish without code</Button>
    {/snippet}
  </Dialog>
{/if}
{#if turning}
  <Dialog open title="Turn off outside code now?" onclose={() => (turning = false)}>
    <p>
      Visitors get the website without services, custom code, scripts of the theme and the cookie banner. Everything stays in the draft, so
      you can publish it again later.
    </p>
    <p>This publishes the version that is live now, only without its code. Your other unpublished changes stay in the draft.</p>
    {#snippet footer()}
      <Button variant="link" onclick={() => (turning = false)}>Cancel</Button>
      <Button variant="primary" onclick={quiet}>Turn off</Button>
    {/snippet}
  </Dialog>
{/if}
{#if stopped}
  <Dialog open title="Publishing stopped" onclose={() => ((stopped = undefined), (error = ''))}>
    <ThemeStopped stop={stopped} live={live ? when(live.at) : undefined} open={openPart} />
    {#snippet footer()}
      <Button onclick={copyStop}>{told ? 'Copied' : 'Copy details'}</Button>
      <Button
        variant="primary"
        onclick={() => {
          stopped = undefined;
          publish();
        }}>Publish again</Button>
    {/snippet}
  </Dialog>
{/if}
{#if timing && live}
  <AutoUpdates
    {auto}
    provider={target?.provider ?? ''}
    where={target ? spot.label : 'this computer'}
    pages={live.pages}
    {busy}
    {error}
    close={() => {
      timing = false;
      error = '';
    }}
    save={(options) =>
      void run(async () => {
        status = await call<Status>('updates', { options: { place, ...options } });
        timing = false;
        notice = options.on ? 'The website updates by itself from now on.' : 'Automatic updates are off.';
      })}
  />
{/if}
{#if choosing}<Places
    {name}
    start={choosing}
    {place}
    targets={status?.targets ?? []}
    servers={status?.servers ?? []}
    {manage}
    {busy}
    {error}
    {choose}
    {download}
    {resend}
    close={() => {
      choosing = null;
      error = '';
    }}
  />{/if}
{#if storing}
  {@const block = formAt(storing)}
  {#if block}<AnswerStore {block} save={(settings) => keep(storing!, settings)} close={() => (storing = null)} />{/if}
{/if}
