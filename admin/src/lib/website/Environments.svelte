<!-- The private preview: the draft beside or over the editor, or as the HTML that visitors would get. -->
<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { api, REFRESH_KEY } from '../api';
  import { collection, parseSite, type Site } from './site';
  import Icon from '../components/Icon.svelte';
  import Page from './Page.svelte';
  import { delivery, framed, local, message, type Build } from './publishing';
  import type { Loaded } from './storage';
  let { site, loaded, index, close }: { site: Site; loaded: Loaded; index: number; close: () => void } = $props();
  let pos = $state(untrack(() => index)),
    device = $state('Fit'),
    pinned = $state(false),
    busy = $state(false),
    error = $state(''),
    owner = $state(''),
    checked = $state(false);
  let snapshot = $state.raw<Site | null>(null),
    build = $state.raw<Build | null>(null),
    route = $state('/');
  const current = $derived(snapshot ?? site),
    page = $derived(current.pages[pos] ?? current.pages[0]);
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
  async function render() {
    if (busy) return;
    busy = true;
    error = '';
    try {
      await verify();
      const path = page.path;
      const result = await delivery<{ html: string; assets?: Record<string, string> }>(
        loaded.id,
        'preview',
        { document: current, path },
        controller.signal
      );
      route = path;
      build = { files: { [path]: result.html }, assets: result.assets };
    } catch (e) {
      error = message(e);
    } finally {
      busy = false;
    }
  }
</script>

<div class="surface" class:pinned role="region" aria-label="Private preview">
  <header>
    <Icon name="lock" size={18} /><strong>Private preview</strong>
    <span></span>
    {#if !build}<button onclick={() => (pinned = !pinned)}>{pinned ? 'Expand' : 'Pin beside editor'}</button>{/if}
    <button aria-label="Close preview" onclick={close}>Close</button>
  </header>
  {#if busy}<p role="status">Building the page…</p>{/if}
  {#if error}<p role="alert">{error}</p>{/if}
  {#if checked}
    <div class="tools">
      {#if build}<button onclick={() => (build = null)}>Back</button>
      {:else}
        <select aria-label="Preview route" bind:value={pos}>
          {#each current.pages as p, i (p.id)}<option value={i}>{p.name}</option>{/each}
        </select>
        <button aria-pressed={!!snapshot} onclick={() => (snapshot = snapshot ? null : parseSite(site))}>
          {snapshot ? 'Resume live edits' : 'Freeze snapshot'}
        </button>
        {#if local}<button disabled={busy} onclick={render}>Render HTML</button>{/if}
      {/if}
      <select aria-label="Viewport" bind:value={device}>
        {#each ['Fit', 'Desktop', 'Tablet', 'Phone'] as d (d)}<option>{d}</option>{/each}
      </select>
    </div>
    <p>
      {build
        ? 'Only this tab can view this page. Scripts are disabled here.'
        : 'Private to this tab · Autosave paused until you enable it · ' +
          (snapshot ? 'Frozen copy' : 'Following canvas edits') +
          ' · Forms are disabled.'}
    </p>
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
              srcdoc={framed(build, route)}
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
