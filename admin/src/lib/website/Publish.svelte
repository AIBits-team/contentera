<!-- The Publish view of Website Studio: checks with fixes, one button to go live, and versions to go back to. -->
<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { api } from '../api';
  import type { Permission, WorkflowMode } from '../api/types';
  import { library } from '../studio/media';
  import Icon from '../components/Icon.svelte';
  import Alert from '../components/kit/Alert.svelte';
  import Button from '../components/kit/Button.svelte';
  import Page from './Page.svelte';
  import Places, { type Choice } from './Places.svelte';
  import { feeds } from './catalog';
  import { diagnose } from './checks';
  import { editableSite, type Site } from './site';
  import type { Loaded } from './storage';
  import {
    changes,
    delivery,
    dropWidgets,
    findProblems,
    framed,
    letVisitorsRead,
    liveHost,
    local,
    message,
    pagesNote,
    readable,
    takeBack,
    versions,
    type Build,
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
    openChecks,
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
    openChecks: () => void;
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
    error = $state(''),
    notice = $state('');
  let place = $state('here'),
    choosing = $state<Choice | null>(null),
    keepLists = $state(true),
    asking = $state(0),
    step = $state(-1),
    busy = $state(false),
    copied = $state(false);
  let path = $state('/'),
    phone = $state(false),
    space = $state(0);
  const controller = new AbortController();
  const key = $derived(JSON.stringify(site));
  const id = $derived(loaded?.id ?? '');

  const target = $derived(status?.targets.find((t) => t.name === place) ?? null);
  const spot = $derived(
    target
      ? { label: providerName(target.provider), address: target.domain, url: 'https://' + target.domain }
      : { label: 'This computer', address: liveHost, url: 'http://' + liveHost }
  );
  const live = $derived((target ? target.live : status?.live) ?? null);
  // Releases made before versions kept their content are compared with the approved website.
  const diff = $derived(live ? changes(readable(live.document) ?? loaded?.published ?? site, site) : []);
  const mode = $derived(step >= 0 ? 'publishing' : !live ? 'before' : diff.length ? 'changed' : 'live');
  const unsaved = $derived(!loaded || JSON.stringify(loaded.site) !== key);
  const waiting = $derived(unsaved || !loaded?.published || loaded.version > 0);
  // Without the website service or administrator rights a publisher can still approve.
  const canGoLive = $derived(local && admin && !!status);
  const lists = $derived(
    site.pages.some((p) =>
      p.blocks.some((b) => b.kind === 'Articles' || feeds.includes(b.kind))
    )
  );
  const rows = $derived(versions(status?.history ?? []));
  const pages = $derived(pagesNote(site));
  const pictures = $derived(problems?.find((p) => p.source === library));
  const others = $derived(diagnose(site).filter((f) => !['seo', 'map'].includes(f.target ?? '')).length);
  const steps = $derived([
    'Build ' + (site.pages.length === 1 ? '1 page' : site.pages.length + ' pages'),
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
    if (provider === 'workers' || provider === 'pages') return 'Cloudflare';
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
    try {
      const found = await findProblems(site);
      if (mine !== round) return;
      problems = found;
      build = null;
      if (found.length || !local || !id) return;
      const result = await call<Build>('check', { document: editableSite(site) }).catch((e) => {
        // A missing service is shown under "Where it goes".
        if (mine === round && status) checkError = message(e);
        return null;
      });
      if (mine === round) build = result;
    } catch (e) {
      if (mine === round) checkError = message(e);
    }
  }
  $effect(() => {
    void key;
    void status;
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
  function titleOf(p: Problem) {
    if (p.source === library) return 'Pictures';
    const kinds = [...new Set(p.places.map((v) => v.kind))];
    return kinds.join(', ') + ' on ' + [...new Set(p.places.map((v) => v.page))].join(', ');
  }
  function reasonOf(p: Problem) {
    const more = p.places.length > 1;
    const verb = (one: string, many: string) => (more ? 'These widgets ' + many : 'This widget ' + one);
    if (p.reason === 'form') return 'A published website cannot receive answers yet. Remove the widget to publish.';
    if (p.reason === 'setup') return verb('has', 'have') + ' no collection to show. Choose one in the editor, or remove it.';
    if (p.reason === 'missing')
      return p.source === library
        ? 'A picture on this website was deleted from the media library. Choose another one in the editor.'
        : verb('shows ', 'show ') + p.source + ', but that collection or one of its fields does not exist.';
    return p.source === library
      ? 'Visitors are not allowed to see your media library yet.'
      : verb('lists ', 'list ') + p.source + ', but visitors are not allowed to read them yet.';
  }
  function privacyOf(p: Problem) {
    if (p.source === library) return 'Pictures and their descriptions become public. File names stay private.';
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
          text: p.source === library ? 'Visitors can see your pictures.' : 'Visitors can read ' + p.source + '.',
          undo: () => takeBack(p.source, before)
        }
      ];
      await check();
    });
  }
  function drop(p: Problem) {
    const title = titleOf(p);
    change((s) => dropWidgets(s, p.places));
    fixes = [
      ...fixes.filter((f) => f.key !== p.key),
      { key: p.key, title, text: 'Removed from the website.', after: key, undo }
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
  function publish() {
    asking = 0;
    void run(async () => {
      try {
        step = 0;
        if (!loaded) await store();
        build = await call<Build>('check', { document: editableSite(site) });
        step = 1;
        await approve();
        const review = await call<Review>('review');
        build = review;
        step = 2;
        const action = target ? 'stage' : keepLists && lists ? 'deploy-live' : 'deploy';
        const result = await call<Status>(action, { digest: review.digest, active: review.active });
        if (target) await send(result.history[0].id);
        else status = result;
        notice = 'Version ' + (target ? result.history[0].number : result.live?.number) + ' is published.';
        fixes = [];
      } catch (e) {
        const reason = message(e);
        await refresh();
        throw Error(target ? reason : reason + ' Nothing changed for visitors.', { cause: e });
      } finally {
        step = -1;
      }
    });
  }
  function approveOnly() {
    void run(async () => {
      await approve();
      notice = 'Approved. Visitors see it after an administrator puts it live.';
    });
  }
  function restore(release: Release) {
    void run(async () => {
      if (target) await send(release.id);
      else status = await call<Status>('rollback', { release: release.id, active: status?.active });
      asking = 0;
      notice = 'Version ' + release.number + ' is live again.';
    });
  }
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
        status = await call<Status>('stage', { digest: review.digest, active: review.active });
        release = versions(status.history)[0];
      }
      const zip = await call<Blob>('export', { release: release.id, options });
      save(zip, name.toLowerCase().replace(/[^a-z0-9]+/g, '-') + '-version-' + release.number + '.zip');
      choosing = null;
      notice = 'Version ' + release.number + ' is downloaded.';
    });
  }
  /** Set up a website server. Its package is a file, everything else answers with the new status. */
  async function manage(action: string, options: object) {
    let result: (Status & { added?: string; astray?: string[] }) | null = null;
    await run(async () => {
      if (action === 'server-package') return save(await call<Blob>(action, { options }), 'contentera-server.zip');
      status = result = await call<Status>(action, { options });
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
  const when = (at: string) =>
    new Date(at).toLocaleString(undefined, { day: 'numeric', month: 'long', hour: '2-digit', minute: '2-digit' });
</script>

{#snippet versionList()}
  <section class="panel versions" aria-label="Versions">
    <h2>Published versions</h2>
    {#each rows as v (v.number)}
      <div class="row">
        <div class="grow">
          <b>Version {v.number}</b>
          <p class="note">{when(v.at)}{v.by ? ' by ' + v.by : ''}</p>
        </div>
        {#if live?.number === v.number}<span class="tag ok">Live</span>
        {:else if asking !== v.number}<button
            disabled={busy || !canGoLive}
            aria-label={'Restore version ' + v.number}
            onclick={() => (asking = v.number)}
          >
            Restore
          </button>{/if}
        {#if asking === v.number}
          <div class="ask">
            <p>
              Visitors see version {v.number} right away{target ? ' at ' + target.domain : ''}. The other versions
              and your draft are kept.
            </p>
            {#if !target && status?.other !== null}<p>
                {status?.other || 'Another website'} is live here now and gets replaced.
              </p>{/if}
            <div class="buttons">
              <Button variant="primary" {busy} onclick={() => restore(v)}>Restore this version</Button>
              <Button variant="link" disabled={busy} onclick={() => (asking = 0)}>Cancel</Button>
            </div>
          </div>
        {/if}
      </div>
    {:else}
      <p class="row note">
        Nothing published yet. Each time you publish, a version is kept here so you can go back to it.
      </p>
    {/each}
  </section>
{/snippet}

{#snippet checked(ok: boolean, title: string, text: string)}
  <div class="row">
    <span class={ok ? 'good' : 'bad'}><Icon name={ok ? 'check-circle' : 'warning'} size={22} /></span>
    <div class="grow"><b>{title}</b><p class="note">{text}</p></div>
  </div>
{/snippet}

{#snippet problemRows()}
  {#each problems ?? [] as p (p.key)}
    <div class="row">
      <span class="bad"><Icon name="warning" size={22} /></span>
      <div class="grow">
        <div class="title"><b>{titleOf(p)}</b><span class="tag warn">Needs a fix</span></div>
        <p class="note">{reasonOf(p)}</p>
        <div class="buttons">
          {#if p.reason === 'private' && admin}<button disabled={busy} onclick={() => allow(p)}>
              {p.source === library ? 'Let visitors see pictures' : 'Let visitors read ' + p.source}
            </button>{/if}
          {#if p.source !== library}<Button variant="link" disabled={busy} onclick={() => drop(p)}>
              Remove the {p.places.length > 1 ? 'widgets' : 'widget'}
            </Button>{/if}
        </div>
        {#if p.reason === 'private'}
          <p class="note">
            {admin ? privacyOf(p) : 'An administrator can allow this on the Public role.'}
          </p>
        {/if}
      </div>
    </div>
  {/each}
  {#each fixes.filter((f) => !problems?.some((p) => p.key === f.key)) as f (f.key)}
    <div class="row">
      <span class="good"><Icon name="check-circle" size={22} /></span>
      <div class="grow">
        <b>{f.title}</b>
        <p class="note">{f.text}</p>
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

{#snippet whereCard()}
  <section class="panel" aria-label="Where it goes">
    <div class="title spread">
      <h2>Where it goes</h2>
      {#if canGoLive}<Button variant="link" disabled={busy} onclick={() => (choosing = 'place')}>Change</Button>{/if}
    </div>
    {#if canGoLive}
      <div class="spot">
        <Icon name="globe" size={24} />
        <div><b>{spot.label}</b><p class="note">{spot.address}</p></div>
      </div>
      {#if !target && status?.other !== null}
        <Alert tone="warn" flush>
          {status?.other || 'Another website'} is live here now. Publishing {name} replaces it. You can put it back
          from its own Publish page.
        </Alert>
      {/if}
      {#if lists && !target}
        <label class="choice">
          <input type="checkbox" bind:checked={keepLists} />
          <span>
            Keep article lists up to date
            <small>New articles appear within a minute, without publishing again.</small>
          </span>
        </label>
      {/if}
      {@render publishButton('Publish website')}
    {:else}
      {#if statusError}<Alert tone="warn" flush>{statusError}</Alert>
        <button disabled={busy} onclick={() => void refresh()}>Try again</button>
      {:else if !local}
        <p class="note">
          Websites go live from the computer that serves them, with the admin open at localhost:8081. Here you can
          approve the changes.
        </p>
      {:else if !id}<p class="note">Save the website first. Then choose where it goes.</p>
      {:else if user && !admin}<p class="note">
          You can approve the changes. An administrator then puts the website live.
        </p>
      {:else}<p class="note" role="status">Looking for the live website…</p>{/if}
      {#if local && id && !statusError && (admin || !user)}
        <!-- Nothing to press until the service has answered. -->
      {:else if !id}
        <Button variant="primary" {busy} onclick={() => run(async () => {
          await store();
          await refresh();
        })}>Save website</Button>
      {:else if waiting && loaded?.canPublish}
        <Button {busy} onclick={approveOnly}>Approve changes</Button>
      {:else if waiting}<p class="note">A publisher can approve this website.</p>
      {:else}<a class="button" href={'/sites/' + id} target="_blank" rel="noreferrer">
          <Icon name="external" size={18} />Public site
        </a>{/if}
    {/if}
  </section>
{/snippet}

{#snippet publishButton(label: string)}
  {@const count = problems?.length ?? 0}
  {#if count || checkError || !problems}
    <button class="primary wide" disabled>
      {count ? 'Fix ' + (count === 1 ? '1 item' : count + ' items') + ' to publish' : label}
    </button>
  {:else if waiting && !loaded?.canPublish}
    <button class="primary wide" disabled>{label}</button>
    <p class="note">A publisher must approve these changes first.</p>
  {:else}
    <button class="primary wide" disabled={busy} onclick={publish}>{label}</button>
  {/if}
{/snippet}

<div class="publish">
  <div class="inner">
    <div>
      <h1>{live ? name + ' is live' : 'Publish ' + name}</h1>
      <p class="lead">
        {#if mode === 'publishing'}This takes a few seconds.
        {:else if mode === 'live'}Visitors can see it now at {spot.address}.
        {:else if mode === 'changed'}Visitors see version {live?.number}. Your latest changes are not live yet.
        {:else if checkError}The website could not be checked.
        {:else if !problems}Checking what visitors can see…
        {:else if problems.length}{problems.length === 1 ? 'One thing' : problems.length + ' things'} to fix, then
          your website can go live.
        {:else}Everything is ready. Your website can go live.{/if}
      </p>
    </div>
    {#if error && !choosing}<Alert tone="danger" flush>{error}</Alert>{/if}
    {#if notice}<p class="done" role="status"><Icon name="check-circle" size={20} />{notice}</p>{/if}
    <div class="columns">
      <div class="column">
        <section class="panel preview" aria-label="Preview">
          <div class="title spread">
            <h2>{mode === 'live' ? 'What visitors see' : 'What visitors will see'}</h2>
            <div class="buttons tight">
              <select aria-label="Page to preview" bind:value={path}>
                {#each site.pages as p (p.id)}<option value={p.path}>{p.name}</option>{/each}
              </select>
              <div class="segments" role="group" aria-label="Screen size">
                <button aria-pressed={!phone} onclick={() => (phone = false)}>Computer</button>
                <button aria-pressed={phone} onclick={() => (phone = true)}>Phone</button>
              </div>
            </div>
          </div>
          <div class="frame">
            <div class="fit" style:max-width={phone ? '390px' : null} bind:clientWidth={space}>
              <div
                class="paper"
                style:width={width + 'px'}
                style:height={560 / scale + 'px'}
                style:transform={'scale(' + scale + ')'}
              >
                {#if build?.files[visible.path]}<iframe
                    sandbox=""
                    referrerpolicy="no-referrer"
                    title={visible.name + ' as visitors get it'}
                    srcdoc={framed(build, visible.path)}
                  ></iframe>
                {:else}<div class="canvas" inert>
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
          <p class="note">
            {#if problems?.length}Items that need a fix are missing or empty here.
            {:else if build}These are the pages visitors get. Animations and videos do not play in this preview.
            {:else}Preview of your draft.{/if}
          </p>
        </section>
        {#if mode === 'before' || mode === 'publishing'}{@render versionList()}{/if}
        {#if canGoLive}
          <section class="panel places" aria-label="Other places">
            <h2>Other places</h2>
            <div class="row">
              <div class="grow"><b>Your own web address</b><p class="note">Your own server or Cloudflare.</p></div>
              <button disabled={busy} onclick={() => (choosing = 'server')}>Connect</button>
            </div>
            <div class="row">
              <div class="grow">
                <b>Website files</b>
                <p class="note">
                  {rows.length
                    ? 'Version ' + rows[0].number + ' in one ZIP file.'
                    : 'One ZIP file. This saves version 1 without putting it live.'}
                </p>
              </div>
              <button disabled={busy || (!rows.length && !!problems?.length)} onclick={() => download()}>
                Download
              </button>
            </div>
          </section>
        {/if}
      </div>
      <div class="column">
        {#if mode === 'publishing'}
          <section class="panel first" aria-label="Publishing">
            <h2>Publishing {name}</h2>
            <p class="note">Visitors keep seeing the current website until the last step.</p>
            <progress max={steps.length} value={step} aria-label="Progress"></progress>
            <div class="steps" aria-live="polite">
              {#each steps as text, i (i)}
                <div class="row">
                  <span class={i < step ? 'good' : i === step ? 'now' : 'later'}>
                    <Icon name={i < step ? 'check-circle' : i === step ? 'loading' : 'clock'} size={22} />
                  </span>
                  <b class="grow">{text}</b>
                  <span class="note">{i < step ? 'Done' : i === step ? 'Working' : 'Next'}</span>
                </div>
              {/each}
            </div>
          </section>
        {:else}
          {#if mode === 'before'}
            <section class="panel first" aria-label="Checks">
              <div class="title spread">
                <h2>Before you publish</h2>
                {#if problems?.length}<span class="tag warn">{problems.length} to fix</span>
                {:else if problems && !checkError}<span class="tag ok">Ready</span>{/if}
              </div>
              {#if checkError}<Alert tone="danger" flush>{checkError}</Alert>
                <button disabled={busy} onclick={() => void check()}>Check again</button>{/if}
              {#if !problems && !checkError}<p class="row note" role="status">Checking as a visitor…</p>{/if}
              {@render problemRows()}
              {@render checked(pages.ok, 'Pages and links', pages.text)}
              {#if problems && !pictures}{@render checked(true, 'Pictures', 'All pictures are ready for visitors.')}{/if}
              <div class="row">
                <span class="later"><Icon name="globe" size={22} /></span>
                <div class="grow">
                  <div class="title"><b>Search and sharing</b><span class="tag">Optional</span></div>
                  <p class="note">
                    {site.seo?.url
                      ? 'Search engines and shared links use ' + site.seo.url + '.'
                      : 'Add a web address so search engines and shared links work.'}
                  </p>
                  {#if !site.seo?.url}<Button variant="link" onclick={openSearch}>Add web address</Button>{/if}
                </div>
              </div>
              {#if others}
                <div class="row">
                  <span class="later"><Icon name="info" size={22} /></span>
                  <div class="grow">
                    <div class="title">
                      <b>{others === 1 ? '1 suggestion' : others + ' suggestions'}</b><span class="tag">Optional</span>
                    </div>
                    <p class="note">Small things that make the website easier to read and use.</p>
                    <Button variant="link" onclick={openChecks}>Show suggestions</Button>
                  </div>
                </div>
              {/if}
            </section>
            {@render whereCard()}
          {:else}
            {#if mode === 'changed'}
              <section class="panel first" aria-label="Changes">
                <div class="title spread">
                  <h2>{diff.length === 1 ? '1 change' : diff.length + ' changes'} to publish</h2>
                  {#if problems?.length}<span class="tag warn">{problems.length} to fix</span>
                  {:else if problems && !checkError}<span class="tag ok">Checks passed</span>{/if}
                </div>
                {#if checkError}<Alert tone="danger" flush>{checkError}</Alert>
                  <button disabled={busy} onclick={() => void check()}>Check again</button>{/if}
                {@render problemRows()}
                {#each diff as c, i (i)}
                  <div class="row">
                    <div class="grow"><b>{c.title}</b><p class="note">{c.note}</p></div>
                    <span class="tag">{c.tag}</span>
                  </div>
                {/each}
                {@render publishButton('Publish changes')}
                <p class="note">
                  Goes to {spot.label === 'This computer' ? 'this computer' : spot.label}, {spot.address}. Visitors
                  see version {live?.number} until then.
                </p>
              </section>
            {/if}
            <section class="panel" class:first={mode === 'live'} aria-label="Live website">
              <div class="title spread"><h2>Live website</h2><span class="tag ok">Live</span></div>
              <div class="address">
                <span>{spot.address}</span>
                <Button variant="link" onclick={() => void copy()}>{copied ? 'Copied' : 'Copy link'}</Button>
              </div>
              <a
                class="button wide"
                class:primary={mode === 'live'}
                href={spot.url}
                target="_blank"
                rel="noreferrer"
              >
                <Icon name="external" size={18} />Open website
              </a>
              {#if lastEvent && lastEvent.state !== 'Verified'}
                <Alert tone="warn" flush>
                  {lastEvent.state === 'Upload failed'
                    ? 'The last upload failed. Visitors still get the version before it.'
                    : 'The website was sent, but ' + spot.address + ' does not show the new version yet.'}
                </Alert>
                {#if lastEvent.state !== 'Upload failed'}<button disabled={busy} onclick={recheck}>
                    Check the address again
                  </button>{/if}
              {/if}
              {#if live}
                {@render checked(
                  true,
                  live.pages === 1 ? '1 page is live' : live.pages + ' pages are live',
                  'Version ' + live.number + ', live since ' + when(live.at) + '.'
                )}
                {#if lists}
                  <div class="row">
                    <span class="later"><Icon name="clock" size={22} /></span>
                    <div class="grow">
                      <b>Article lists</b>
                      <p class="note">
                        {live.refresh
                          ? 'Refresh within a minute of publishing an article.'
                          : 'Stay as they are until you publish again.'}
                      </p>
                      {#if mode === 'live' && !live.refresh}<Button variant="link" disabled={busy} onclick={publish}>
                          Publish again
                        </Button>{/if}
                    </div>
                  </div>
                {/if}
              {/if}
              {#if !target}
                <div class="row">
                  <span class="later"><Icon name="globe" size={22} /></span>
                  <div class="grow">
                    <b>This computer only</b>
                    <p class="note">
                      Other people cannot open localhost. Connect your own web address to share it.
                    </p>
                  </div>
                </div>
              {/if}
              <Button variant="link" disabled={busy} onclick={() => (choosing = 'place')}>
                Change where it goes
              </Button>
            </section>
            {@render versionList()}
          {/if}
        {/if}
      </div>
    </div>
  </div>
</div>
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
    close={() => {
      choosing = null;
      error = '';
    }}
  />{/if}

<style>
  .publish {
    height: 100%;
    overflow: auto;
    background: var(--bg);
    container-type: inline-size;
    font-size: var(--text-md);
    --control-min: var(--hit-min);
    --button-radius: var(--radius-pill);
  }
  .inner {
    max-width: 1280px;
    margin: 0 auto;
    padding: 36px 44px 56px;
    display: flex;
    flex-direction: column;
    gap: 24px;
  }
  h1,
  h2,
  p {
    margin: 0;
  }
  h1 {
    font-size: var(--text-xl);
    overflow-wrap: anywhere;
  }
  h2 {
    font-size: var(--text-lg);
  }
  b {
    font-weight: var(--weight-medium);
  }
  .lead {
    margin-top: 8px;
    font-size: var(--text-body);
    color: var(--text-2);
  }
  .columns {
    display: grid;
    grid-template-columns: minmax(0, 1.25fr) minmax(0, 1fr);
    gap: var(--panel-gap);
    align-items: start;
  }
  .column {
    display: flex;
    flex-direction: column;
    gap: var(--panel-gap);
    min-width: 0;
  }
  .panel {
    background: var(--surface);
    border-radius: var(--radius-card);
    box-shadow: var(--shadow);
    padding: 24px;
    min-width: 0;
    display: flex;
    flex-direction: column;
    gap: 14px;
    align-items: stretch;
  }
  .panel > :global(button.link),
  .grow > :global(button.link) {
    align-self: flex-start;
    margin-left: calc(-1 * var(--space-3));
  }
  .row {
    display: flex;
    flex-wrap: wrap;
    align-items: flex-start;
    gap: 14px;
    padding-top: 16px;
    border-top: 1px solid var(--border-soft);
  }
  .row > :is(button, .tag) {
    align-self: center;
  }
  .grow {
    flex: 1 1 0;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .note,
  small {
    color: var(--text-muted);
    font-size: var(--text-sm);
  }
  small {
    display: block;
    font-weight: var(--weight-normal);
  }
  .title,
  .buttons {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 6px 10px;
  }
  .buttons {
    margin-top: 10px;
  }
  .buttons.tight {
    margin: 0;
  }
  .spread {
    justify-content: space-between;
  }
  .good {
    color: var(--ok-fg);
  }
  .bad {
    color: var(--warn-fg);
  }
  .now {
    color: var(--link);
  }
  .later {
    color: var(--text-muted);
  }
  .done {
    display: flex;
    align-items: center;
    gap: 8px;
    color: var(--ok-fg);
  }
  .segments {
    display: inline-flex;
    padding: 3px;
    border-radius: var(--radius-pill);
    background: var(--bg);
  }
  .segments button {
    min-height: 38px;
    border-color: transparent;
    background: transparent;
    padding: 0 14px;
  }
  .segments button[aria-pressed='true'] {
    background: var(--surface);
    box-shadow: 0 1px 4px rgb(0 0 0 / 0.14);
  }
  .frame {
    background: var(--bg);
    border-radius: var(--radius-2);
    padding: 16px;
  }
  .fit {
    margin: 0 auto;
    height: 560px;
    overflow: hidden;
    border-radius: 10px;
    box-shadow: 0 0 0 1px var(--border-soft);
  }
  .paper {
    transform-origin: 0 0;
    background: white;
    color: #172125;
    font: 16px system-ui;
    color-scheme: light;
  }
  iframe {
    display: block;
    border: 0;
    width: 100%;
    height: 100%;
  }
  .canvas {
    height: 100%;
    overflow: hidden;
  }
  .spot {
    display: flex;
    align-items: center;
    gap: 14px;
    color: var(--link);
  }
  .spot b {
    color: var(--text);
  }
  .steps {
    display: flex;
    flex-direction: column;
    gap: 14px;
  }
  .choice {
    display: flex;
    gap: 12px;
    font-size: var(--text-control);
    color: var(--text);
  }
  .choice input {
    width: 20px;
    height: 20px;
    flex: none;
  }
  .wide {
    width: 100%;
  }
  .address {
    display: flex;
    align-items: center;
    gap: 12px;
    background: var(--bg);
    border-radius: var(--radius-2);
    padding: 6px 6px 6px 16px;
  }
  .address span {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .ask {
    flex: 1 1 100%;
    background: var(--bg);
    border-radius: var(--radius-2);
    padding: 14px 16px;
  }
  progress {
    width: 100%;
    height: 8px;
    accent-color: var(--accent);
  }
  @container (max-width: 900px) {
    .inner {
      padding: 24px 16px 40px;
    }
    .columns {
      grid-template-columns: minmax(0, 1fr);
    }
    /* One list: what to do first, then the preview, then versions and other places. */
    .column {
      display: contents;
    }
    .panel {
      padding: 16px;
    }
    .preview {
      order: 1;
    }
    .versions {
      order: 2;
    }
    .places {
      order: 3;
    }
  }
</style>
