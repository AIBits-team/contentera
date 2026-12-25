<!--
  A website that is not saved yet: its pages on a desktop and a phone screen, beside what is there now.
  With `onpick` a part can be chosen, by pointing at it or from a list, to say what should be different.
-->
<script lang="ts">
  import { untrack } from 'svelte';
  import { api } from '../api';
  import { t } from '../overview';
  import Page from './Page.svelte';
  import { partOf, partsOf } from './proposal';
  import { changes, readable, type Change } from './publishing';
  import Segments from './Segments.svelte';
  import { collection, editableSite, type Site } from './site';
  import WithTheme from './WithTheme.svelte';
  import './webfonts';

  interface Props {
    document: unknown;
    /** The website it replaces. */
    id?: string;
    onpick?: (part: string) => void;
  }
  let { document: proposed, id, onpick }: Props = $props();

  const sent = $derived(readable($state.snapshot(proposed)));
  // Every section needs its id, to know which one the person points at.
  const after = $derived(sent && editableSite(sent));
  let before = $state.raw<Site | null>(null);
  let missing = $state(false);
  let pageId = $state('');
  let old = $state(false);
  let phone = $state(innerWidth < 640);
  let picked = $state(-1);
  let stage = $state<HTMLElement>();

  const site = $derived(old && before ? before : after);
  const at = $derived(Math.max(0, site?.pages.findIndex((p) => p.id === pageId) ?? 0));
  const page = $derived(site?.pages[at]);
  const width = $derived(phone ? 390 : 1280);
  const list = $derived<Change[]>(before && sent ? changes(before, sent) : []);
  /** Whether a page is new or different, apart from its place on the storyboard. */
  function tagOf(id: string) {
    const [was, is] = [before, sent].map((s) => s?.pages.find((p) => p.id === id));
    if (!before || !is) return '';
    return !was ? 'new' : JSON.stringify({ ...was, x: 0, y: 0 }) === JSON.stringify({ ...is, x: 0, y: 0 }) ? '' : 'changed';
  }

  $effect(() => {
    const key = id;
    if (!key) return;
    let gone = false;
    // The saved draft when there is one: that is what the change was made from.
    void api
      .getItem(collection, key, 'draft')
      .catch(() => api.getItem(collection, key))
      .then((item) => {
        if (gone) return;
        before = readable(item.document);
        missing = !before;
        // Begin with what is different.
        if (!untrack(() => pageId)) pageId = after?.pages.find((p) => tagOf(p.id))?.id ?? '';
      })
      .catch(() => {
        if (!gone) missing = true;
      });
    return () => (gone = true);
  });

  function show(next: string) {
    pageId = next;
    picked = -1;
  }

  /** The page itself does not react, so its links and forms do nothing. This finds what is under the pointer. */
  function point(e: MouseEvent) {
    if (!onpick || old || !page || !stage) return;
    const inside = [...stage.querySelectorAll<HTMLElement>('[data-node]')].filter((node) => {
      const r = node.getBoundingClientRect();
      return e.clientX >= r.left && e.clientX <= r.right && e.clientY >= r.top && e.clientY <= r.bottom;
    });
    const node = inside.at(-1)?.dataset.node;
    const i = page.blocks.findIndex((b) => b.nodeId === node);
    if (i < 0) return;
    picked = i;
    onpick(partOf(page, i));
  }
</script>

{#if !after}
  <p class="m-0 text-sm text-warn-fg" data-testid="website-unreadable">{t('These pages cannot be shown here. Look at every detail before you approve.')}</p>
{:else if site && page}
  <div class="grid gap-3" data-testid="website-preview">
    {#if list.length}
      <ul class="m-0 grid list-none gap-1 p-0 text-sm" data-testid="website-changes">
        {#each list as c, i (i)}<li class="wrap-anywhere"><b class="font-label">{c.title}</b> <span class="text-muted">{c.note}</span></li>{/each}
      </ul>
    {/if}
    {#if missing}<p class="m-0 text-sm text-warn-fg">{t('The website as it is now cannot be read, so this shows only the proposal.')}</p>{/if}
    <div class="flex flex-wrap items-center gap-x-3 gap-y-2">
      {#if after.pages.length > 1}
        <select class="mr-auto min-w-0 max-w-full" aria-label={t('Page to show')} value={page.id} onchange={(e) => show(e.currentTarget.value)} data-testid="preview-page">
          {#each site.pages as p (p.id)}{@const tag = tagOf(p.id)}<option value={p.id}>{p.name}{tag ? ` (${t(tag)})` : ''}</option>{/each}
        </select>
      {/if}
      {#if before}<div class="w-44"><Segments label={t('Version to show')} options={[['new', t('Proposed')], ['old', t('Now')]]} value={old ? 'old' : 'new'} choose={(v) => ((old = v === 'old'), (picked = -1))} /></div>{/if}
      <div class="w-44"><Segments label={t('Screen size')} options={[['desktop', t('Desktop')], ['phone', t('Phone')]]} value={phone ? 'phone' : 'desktop'} choose={(v) => (phone = v === 'phone')} /></div>
    </div>
    {#if old && !before?.pages.some((p) => p.id === pageId) && pageId}<p class="m-0 text-sm text-muted">{t('This page does not exist yet, so you see the first one.')}</p>{/if}
    <!-- Pointing is a shortcut for the list below, which works with the keyboard. -->
    <!-- svelte-ignore a11y_no_noninteractive_tabindex, a11y_click_events_have_key_events, a11y_no_noninteractive_element_interactions -->
    <div
      bind:this={stage}
      class={['@container mx-auto max-h-[min(60dvh,620px)] w-full overflow-auto rounded-lg border border-line bg-panel', phone && 'max-w-97.5', onpick && !old && 'cursor-pointer']}
      tabindex="0"
      role="region"
      aria-label={t('Preview of the page')}
      onclick={point}
      data-testid="preview-stage"
    >
      <div inert class="mx-auto" style:width={width + 'px'} style:zoom={`min(1, calc(100cqw / ${width}px))`}>
        {#key `${old} ${page.id}`}<WithTheme {site}><Page theme={site.theme} {page} index={at} active={picked} device={phone ? 'Phone' : ''} /></WithTheme>{/key}
      </div>
    </div>
    {#if onpick && !old}
      <div class="flex flex-wrap items-center gap-2 text-sm">
        <span class="text-muted">{t('Select a part of the page to say what should be different.')}</span>
        <div class="ml-auto flex min-w-0 max-w-full flex-wrap gap-2">
          <select class="min-w-0 max-w-64" aria-label={t('Part of the page')} bind:value={picked} data-testid="preview-part">
            <option value={-1}>{t('Choose a part')}</option>
            {#each partsOf(page) as name, i (i)}<option value={i}>{name}</option>{/each}
          </select>
          <button type="button" disabled={picked < 0} onclick={() => onpick(partOf(page, picked))} data-testid="change-part">{t('Change this part')}</button>
        </div>
      </div>
    {/if}
  </div>
{/if}
