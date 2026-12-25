<!-- The private preview: the draft beside or over the editor, or as the HTML that visitors would get. -->
<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { api, REFRESH_KEY } from '../api';
  import { collection, parseSite, type Site } from './site';
  import Icon from '../components/Icon.svelte';
  import Page from './Page.svelte';
  import WithTheme from './WithTheme.svelte';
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

<div class="fixed inset-0 z-1500 flex flex-col gap-3 overflow-auto bg-panel p-5 text-fg shadow-raised [&.pinned]:top-[12vh] [&.pinned]:right-0 [&.pinned]:bottom-0 [&.pinned]:left-auto [&.pinned]:w-[min(42rem,44vw)] [&.pinned]:resize-x [&.pinned]:rounded-tl-[14px] [&.pinned]:rounded-tr-none [&.pinned]:rounded-br-none [&.pinned]:rounded-bl-none max-md:[&.pinned]:w-[92vw]" class:pinned role="region" aria-label="Private preview">
  <header class="flex flex-wrap items-center gap-2 border-b border-line-soft pb-3">
    <Icon name="lock" size={18} /><strong>Private preview</strong>
    <span class="flex-1"></span>
    {#if !build}<button class="w-auto text-sm" onclick={() => (pinned = !pinned)}>{pinned ? 'Expand' : 'Pin beside editor'}</button>{/if}
    <button class="w-auto text-sm" aria-label="Close preview" onclick={close}>Close</button>
  </header>
  {#if busy}<p class="m-0 text-control" role="status">Building the page…</p>{/if}
  {#if error}<p class="m-0 text-control" role="alert">{error}</p>{/if}
  {#if checked}
    <div class="tools flex flex-wrap items-center gap-2">
      {#if build}<button class="w-auto text-sm" onclick={() => (build = null)}>Back</button>
      {:else}
        <select class="w-auto text-sm" aria-label="Preview route" bind:value={pos}>
          {#each current.pages as p, i (p.id)}<option value={i}>{p.name}</option>{/each}
        </select>
        <button class="w-auto text-sm aria-pressed:bg-accent aria-pressed:text-white" aria-pressed={!!snapshot} onclick={() => (snapshot = snapshot ? null : parseSite(site))}>
          {snapshot ? 'Resume live edits' : 'Freeze snapshot'}
        </button>
        {#if local}<button class="w-auto text-sm" disabled={busy} onclick={render}>Render HTML</button>{/if}
      {/if}
      <select class="w-auto text-sm" aria-label="Viewport" bind:value={device}>
        {#each ['Fit', 'Desktop', 'Tablet', 'Phone'] as d (d)}<option>{d}</option>{/each}
      </select>
    </div>
    <p class="m-0 text-control">
      {build
        ? 'Only this tab can view this page. Scripts are disabled here.'
        : 'Private to this tab · Autosave paused until you enable it · ' +
          (snapshot ? 'Frozen copy' : 'Following canvas edits') +
          ' · Forms are disabled.'}
    </p>
      <div class="min-h-80 flex-1 overflow-auto bg-page p-2.5">
        <div
          class="m-auto min-h-full bg-white [font-family:system-ui] text-field leading-[normal] font-normal text-[#172125]"
          style:width={device === 'Desktop'
            ? '1280px'
            : device === 'Tablet'
              ? '720px'
              : device === 'Phone'
                ? '390px'
                : '100%'}
        >
          {#if build}<iframe class="block h-[78vh] w-full border-0"
              sandbox=""
              referrerpolicy="no-referrer"
              title="Rendered website"
              srcdoc={framed(build, route)}
            ></iframe>
          {:else}{#key page.id}<WithTheme site={current}><Page
                theme={current.theme}
                {page}
                index={current.pages.indexOf(page)}
                play={{}}
                follow={(id) => (pos = current.pages.findIndex((p) => p.id === id))}
              /></WithTheme>{/key}{/if}
        </div>
      </div>
  {/if}
</div>
