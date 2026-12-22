<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { api, REFRESH_KEY } from '../api';
  import { collection, parseSite, type Site } from './site';
  import Hosting from './Hosting.svelte';
  import Page from './Page.svelte';
  import type { Loaded } from './storage';
  let {
    site,
    loaded,
    index,
    close,
    initial
  }: { site: Site; loaded: Loaded; index: number; close: () => void; initial: string } = $props();
  type History = {
    targets: {
      name: string;
      provider: string;
      domain: string;
      revision: string;
      events: { id: string; state: string; at: string; release: string }[];
    }[];
    active: string;
    history: { id: string; at: string }[];
  };
  type Build = {
    files: Record<string, string>;
    assets?: Record<string, string>; warnings: string[]; digest: string; active: string };
  let liveFeeds = $state(false);
  let mode = $state(untrack(() => initial)),
    pos = $state(untrack(() => index)),
    device = $state('Fit'),
    pinned = $state(false),
    busy = $state(false),
    error = $state(''),
    notice = $state(''),
    owner = $state(''),
    checked = $state(false);
  let snapshot = $state.raw<Site | null>(null),
    build = $state.raw<Build | null>(null),
    history = $state.raw<History | null>(null),
    chosen = $state(''),
    route = $state('/');
  const current = $derived(snapshot ?? site),
    page = $derived(current.pages[pos] ?? current.pages[0]);
  const local = ['localhost', '127.0.0.1'].includes(location.hostname) && location.port === '8081';
  const live = 'http://' + location.hostname + ':8082/';
  const controller = new AbortController();
  async function verify() {
    const user = await api.me();
    if (owner && owner !== user.id) throw Error('Session changed.');
    owner = user.id;
    const item = await api.getItem(collection, loaded.id);
    if (!item.document) throw Error('Website access required.');
    checked = true;
  }
  onMount(() => {
    const check = () =>
      verify().catch(() => {
        checked = false;
        error = 'Access expired. Close preview and sign in again.';
      });
    void check();
    const timer = setInterval(check, 15000);
    function storage(e: StorageEvent) {
      if (!e.key || (e.key === REFRESH_KEY && !e.newValue)) close();
    }
    window.addEventListener('storage', storage);
    function key(e: KeyboardEvent) {
      if (e.key === 'Escape') close();
    }
    window.addEventListener('keydown', key);
    return () => {
      clearInterval(timer);
      controller.abort();
      window.removeEventListener('storage', storage);
      window.removeEventListener('keydown', key);
    };
  });
  async function call<T>(action: string, body: object = {}): Promise<T> {
    await verify();
    if (!local || !api.tokens.access) throw Error('Local delivery requires localhost:8081.');
    const r = await fetch('http://' + location.hostname + ':8083/' + action, {
      method: 'POST',
      headers: { Authorization: 'Bearer ' + api.tokens.access, 'Content-Type': 'application/json' },
      body: JSON.stringify({ ...body, id: loaded.id }),
      credentials: 'omit',
      redirect: 'error',
      cache: 'no-store',
      signal: controller.signal
    });
    if (r.ok && action === 'export') return (await r.blob()) as T;
    const data = await r.json();
    if (!r.ok) throw Error(data.error || 'Delivery unavailable.');
    return data;
  }
  async function hosting(kind: string, release: string, options: object) {
    if (busy) return;
    busy = true;
    error = notice = '';
    try {
      if (kind === 'external') {
        history = await call<History>('external', { release, options });
        notice = 'Check the target history for verification status.';
      } else {
        const zip = await call<Blob>('export', {
          release,
          options,
          digest: build?.digest,
          active: build?.active
        });
        const a = document.createElement('a');
        a.href = URL.createObjectURL(zip);
        a.download = 'contentera-' + (release || build?.digest || 'site').slice(0, 12) + '.zip';
        a.click();
        setTimeout(() => URL.revokeObjectURL(a.href), 30000);
      }
    } catch (e) {
      error = e instanceof Error ? e.message : 'Hosting failed.';
      if (kind === 'external') history = await call<History>('history').catch(() => history);
    } finally {
      busy = false;
    }
  }
  async function act(action: string) {
    if (busy) return;
    busy = true;
    error = notice = '';
    try {
      if (action === 'review') {
        build = await call<Build>('review');
        route = '/';
        chosen = '';
      } else if (action === 'preview') {
        const result = await call<{ html: string; assets?: Record<string, string>; warnings: string[] }>('preview', {
          document: current,
          path: page.path
        });
        route = page.path;
        build = {
          files: { [route]: result.html },
          assets: result.assets,
          warnings: result.warnings,
          digest: '',
          active: ''
        };
      } else {
        history = await call<History>(action, {
          release: chosen,
          active: ['stage', 'deploy', 'deploy-live'].includes(action) ? build?.active : history?.active,
          digest: build?.digest
        });
        if (action !== 'history') {
          notice =
            action === 'stage'
              ? 'Release saved. Choose a destination under External hosting & export.'
              : 'Live release updated.';
          build = null;
          chosen = '';
        }
      }
    } catch (e) {
      error = e instanceof Error ? e.message : 'Delivery failed.';
    } finally {
      busy = false;
    }
  }
  // The sandboxed frame cannot request files, so its fonts and pictures travel inside the page.
  function embedded({ files, assets }: Build) {
    const types: Record<string, string> = { woff2: 'font/woff2', svg: 'image/svg+xml', jpg: 'image/jpeg' };
    return (files[route] ?? '')
      .replace(/ srcset="[^"]*"/g, '')
      .replace(/( src="|url\(')\/((?:font|img)-[a-f0-9]{16}\.(\w+))/g, (whole, start, name, ext) =>
        assets?.[name]
          ? start + 'data:' + (types[ext] ?? 'image/' + ext) + ';base64,' + assets[name]
          : whole
      );
  }
  function switchMode(next: string) {
    mode = next;
    pinned = false;
    build = null;
    notice = error = chosen = '';
    if (next === 'Live site') void act('history');
  }
  onMount(() => {
    if (initial === 'Live site') void act('history');
  });
</script>

<div class="surface" class:pinned role="region" aria-label="Site environments">
  <header>
    <strong>{mode === 'Preview' ? '🔒 Private preview' : 'Local delivery'}</strong>
    {#each ['Preview', 'Live site'] as tab (tab)}<button
        disabled={busy}
        aria-pressed={mode === tab}
        onclick={() => switchMode(tab)}
      >
        {tab}
      </button>{/each}
    <span></span>
    {#if mode === 'Preview' && !build}<button onclick={() => (pinned = !pinned)}>
        {pinned ? 'Expand' : 'Pin beside editor'}
      </button>{/if}
    <button aria-label="Close environments" onclick={close}>Close</button>
  </header>
  {#if busy}<p role="status">Checking release…</p>{/if}
  {#if error}<p role="alert">{error}</p>{/if}
  {#if notice}<p role="status">{notice}</p>{/if}
  {#if checked}
    <div class="tools">
      {#if mode === 'Preview' && !build}
        <select aria-label="Preview route" bind:value={pos}>
          {#each current.pages as p, i (p.id)}<option value={i}>{p.name}</option>{/each}
        </select>
        <button aria-pressed={!!snapshot} onclick={() => (snapshot = snapshot ? null : parseSite(site))}>
          {snapshot ? 'Resume live edits' : 'Freeze snapshot'}
        </button>
        {#if local}<button disabled={busy} onclick={() => act('preview')}>Render HTML</button>{/if}
      {:else if build}
        <select aria-label="Build route" bind:value={route}>
          {#each Object.keys(build.files) as path (path)}<option>{path}</option>{/each}
        </select>
        <button onclick={() => (build = null)}>Back</button>
        {#if build.digest}<button disabled={busy} onclick={() => act('stage')}>
            Save for external hosting
          </button><button
            class="primary"
            disabled={busy}
            onclick={() => act(liveFeeds ? 'deploy-live' : 'deploy')}
          >
            Replace local live site
          </button>{/if}
      {:else if local}
        <a href={live} target="_blank" rel="noreferrer">Open live site</a>
        {#if loaded.published}<button class="primary" disabled={busy} onclick={() => act('review')}>
            Review published build
          </button>{/if}
      {/if}
      {#if mode === 'Preview' || build}
        <select aria-label="Viewport" bind:value={device}>
          {#each ['Fit', 'Desktop', 'Tablet', 'Phone'] as d (d)}<option>{d}</option>{/each}
        </select>
      {/if}
    </div>
    {#if build}
      <p>
        {build.digest
          ? 'Production preview · Saving an external release leaves port 8082 unchanged.'
          : 'Private HTML · Only this tab can view this snapshot.'} Scripts are disabled here. Use the route selector
        to navigate.
      </p>
      {#if build.digest}<label>
          <input type="checkbox" bind:checked={liveFeeds} /> Refresh public CMS lists on port 8082 every minute
          on request. Exports stay frozen. Each binding includes up to 100 public records.
        </label><Hosting review {history} {busy} action={hosting} />{/if}
      {#if build.warnings.length}<details>
          <summary>
            {build.warnings.length} checks to review
          </summary>{#each build.warnings as warning, i (i)}<p>{warning}</p>{/each}
        </details>{/if}
    {:else if mode === 'Preview'}
      <p>
        Private to this tab · Autosave paused until you enable it · {snapshot
          ? 'Frozen copy'
          : 'Following canvas edits'} · Forms are disabled.
      </p>
    {:else}
      <p>
        One live site on port 8082. Only a published CMS revision can be deployed. Private changes stay in
        Studio.
      </p>
      {#if !loaded.published}<p>Save your draft and publish through Review first.</p>{/if}
      {#if history}
        <Hosting {history} {busy} action={hosting} />
        <h3>Active release · {history.active.slice(0, 8)}</h3>
        {#each history.history as item (item.id)}
          <div class="tools">
            {item.id.slice(0, 8)} · {new Date(item.at).toLocaleString()}
            {#if item.id === history.active}<strong>Live</strong>{:else if chosen === item.id}<button
                disabled={busy}
                onclick={() => act('rollback')}
              >
                Confirm rollback
              </button>{:else}<button onclick={() => (chosen = item.id)}>Restore release</button>{/if}
          </div>
        {:else}<p>No releases for this website yet.</p>{/each}
      {/if}
    {/if}
    {#if mode === 'Preview' || build}
      <div class="scroll">
        <div
          class="paper"
          style:width={device === 'Desktop'
            ? '1280px'
            : device === 'Tablet'
              ? '720px'
              : device === 'Phone'
                ? '390px'
                : '100%'}
        >
          {#if build}<iframe
              sandbox=""
              referrerpolicy="no-referrer"
              title="Rendered website"
              srcdoc={'<meta http-equiv="Content-Security-Policy" content="default-src &apos;none&apos;; style-src &apos;unsafe-inline&apos;; img-src data:; font-src data:; base-uri &apos;none&apos;; form-action &apos;none&apos;">' +
                embedded(build)}
            ></iframe>
          {:else}{#key page.id}<Page
                theme={current.theme}
                {page}
                index={current.pages.indexOf(page)}
                play={{}}
                follow={(id) => (pos = current.pages.findIndex((p) => p.id === id))}
              />{/key}{/if}
        </div>
      </div>
    {/if}
  {/if}
</div>

<style>
  .surface {
    position: fixed;
    inset: 0;
    z-index: 1500;
    background: var(--surface);
    color: var(--text);
    display: flex;
    flex-direction: column;
    overflow: auto;
    padding: 20px;
    gap: 12px;
    box-shadow: var(--shadow-raised);
  }
  .pinned {
    inset: 12vh 0 0 auto;
    width: min(42rem, 44vw);
    resize: horizontal;
    border-radius: 14px 0 0;
  }
  header,
  .tools {
    display: flex;
    align-items: center;
    flex-wrap: wrap;
    gap: 8px;
  }
  header {
    border-bottom: 1px solid var(--border-soft);
    padding-bottom: 12px;
  }
  span {
    flex: 1;
  }
  button,
  select {
    width: auto;
    font-size: 13px;
  }
  button[aria-pressed='true'] {
    color: white;
    background: var(--accent);
  }
  p {
    margin: 0;
    font-size: 14px;
  }
  .scroll {
    flex: 1;
    min-height: 320px;
    overflow: auto;
    background: var(--bg);
    padding: 10px;
  }
  .paper {
    margin: auto;
    background: white;
    color: #172125;
    min-height: 100%;
    font: 16px system-ui;
  }
  iframe {
    display: block;
    width: 100%;
    height: 78vh;
    border: 0;
  }
  @media (max-width: 800px) {
    .pinned {
      width: 92vw;
    }
  }
</style>
