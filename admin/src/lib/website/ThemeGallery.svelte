<!-- Every installed theme and the looks of the standard design, tried on a page of this website. -->
<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import Icon from '../components/Icon.svelte';
  import Alert from '../components/kit/Alert.svelte';
  import Button from '../components/kit/Button.svelte';
  import type { Draft } from './drafts';
  import { loadSaved } from './fontfiles';
  import { modern } from './look';
  import type { Site } from './site';
  import ThemePreview from './ThemePreview.svelte';
  import ThemeStage from './ThemeStage.svelte';
  import { openTheme, type OpenTheme } from './themed.svelte';
  import { borrowed, count, listed, newer, partsOf, useStandard, useTheme, type Keep, type ThemeCard, type ThemePack } from './themes';
  import { upgrade } from './upgrade';
  import { themes as looks } from './visual';

  let { site, name, opened, themes, drafts = [], admin, busy = false, error = '', news = '', picked = $bindable(), retry, use, update, install, make, draft, remove, close }: {
    site: Site;
    /** The name of the website. */
    name: string;
    opened: OpenTheme;
    themes?: ThemeCard[];
    /** Themes that somebody still works on. */
    drafts?: Draft[];
    admin: boolean;
    busy?: boolean;
    error?: string;
    /** What just happened. */
    news?: string;
    /** The ID of a theme, or '' for the standard design. */
    picked: string;
    retry: () => void;
    use: (next: Site) => void;
    /** Shows what a newer version of the website's theme changes. */
    update: (card: ThemeCard) => void;
    install: () => void;
    /** Starts a new theme. */
    make: () => void;
    draft: (d: Draft) => void;
    remove: (card: ThemeCard) => void;
    close: () => void;
  } = $props();
  let look = $state(''),
    at = $state(0),
    today = $state(false),
    keep = $state<Keep>({}),
    keeping = $state(false),
    failed = $state(''),
    pack = $state.raw<ThemePack>();
  /** Each theme once, in its newest version. */
  const newest = $derived((themes ?? []).filter((t, i, all) => all.findIndex((o) => o.id === t.id) === i));
  const card = $derived(newest.find((t) => t.id === picked));
  const versions = $derived((themes ?? []).filter((t) => t.id === picked));
  const parts = $derived(card && partsOf(card));
  const now = $derived(site.package?.id ?? '');
  const older = $derived(!!card && !!site.package && picked === now && newer(card.version, site.package.version));
  const stuck = $derived(borrowed(site.theme));

  function open(id = card?.id, version = card?.version) {
    pack = undefined;
    failed = '';
    if (!id || !version || id === now) return;
    openTheme({ id, version }).then(
      (p) => {
        if (picked === id) pack = p;
      },
      (e) => {
        if (picked === id) failed = e instanceof Error ? e.message : String(e);
      }
    );
  }
  $effect(() => {
    const [id, version] = [card?.id, card?.version];
    untrack(() => open(id, version));
  });
  const next = $derived.by(() => {
    if (picked === now && !(picked === '' && look)) return site;
    if (!picked) return useStandard(site, keep, looks[look]);
    if (pack?.manifest.id !== picked) return;
    return useTheme(modern(site.theme) ? site : upgrade(site, name), pack, keep);
  });
  const shown = $derived(today ? site : next);
  $effect(() => void loadSaved(shown?.theme?.fonts, shown === site ? opened.pack : pack));
  // The editor shows the fonts of the website again, also when a theme has others with the same name.
  onDestroy(() => void loadSaved(site.theme?.fonts, opened.pack));
  const same = $derived(!!next && JSON.stringify(next) === JSON.stringify(site));

  function pick(id: string, l = '') {
    picked = id;
    look = l;
    today = false;
  }
  const choices = $derived([
    { key: 'colors' as const, label: 'Colors', text: 'Main, paper and text' },
    { key: 'fonts' as const, label: 'Fonts', text: stuck ? 'They belong to ' + (site.package?.name ?? 'a theme') + ', so they leave with it' : 'Headings and text' },
    { key: 'shapes' as const, label: 'Shapes', text: 'Corners, spacing and shadows, where the theme allows it' }
  ]);
  const kept = $derived(choices.filter((c) => keep[c.key] && !(c.key === 'fonts' && stuck)).map((c) => c.label.toLowerCase()));
  const about = (t: ThemeCard) => (t.id === now ? 'In use on this website' : t.description || 'Version ' + t.version);
</script>

{#snippet tile(id: string, title: string, text: string, theme?: ThemeCard)}
  <button
    type="button"
    class="flex flex-none flex-col items-stretch overflow-hidden rounded-lg border-2 border-line bg-panel p-0 text-left whitespace-normal aria-pressed:border-accent max-lg:w-44"
    aria-pressed={picked === id}
    onclick={() => pick(id)}
  >
    <span class="block max-h-28 overflow-hidden">
      {#if theme}<ThemePreview picture={theme.preview} paper={theme.colors.paper} ink={theme.colors.text} accent={theme.colors.main} />{:else}<ThemePreview />{/if}
    </span>
    <span class="block border-t border-line-soft px-3.5 pt-2.5 pb-3 text-sm font-normal text-muted"><b class="block text-md font-label text-fg">{title}</b>{text}</span>
  </button>
{/snippet}
{#snippet swatch(key: string, title: string, paper: string, accent: string)}
  <button
    type="button"
    class="flex min-h-13 flex-col items-center justify-center gap-1 rounded-md border-2 border-line-soft bg-panel px-0.5 py-1.5 text-sm font-normal text-fg aria-pressed:border-accent max-lg:w-22 max-lg:flex-none"
    aria-pressed={look === key}
    onclick={() => pick('', key)}
  >
    <svg class="h-4 w-9.5 rounded-pill border border-line" viewBox="0 0 38 16" preserveAspectRatio="none" aria-hidden="true"><rect width="19" height="16" fill={paper} /><rect x="19" width="19" height="16" fill={accent} /></svg>
    {title}
  </button>
{/snippet}

<ThemeStage title="Themes" site={shown} {at} busy={failed ? '' : 'Loading the theme…'} onclose={() => !busy && close()}>
  {#snippet bar()}
    <select class="min-h-11 max-w-44" aria-label="Page" bind:value={at}>
      {#each site.pages as p, i (p.id)}<option value={i}>{p.name}</option>{/each}
    </select>
    <div class="flex gap-0.5 rounded-pill bg-page p-1" role="group" aria-label="Compare">
      {#each [true, false] as old (old)}<button
          type="button"
          class="min-h-9 rounded-pill border-0 bg-transparent px-3.5 text-sm font-label text-fg-2 aria-pressed:bg-panel aria-pressed:text-link"
          aria-pressed={today === old}
          onclick={() => (today = old)}>{old ? 'Today' : 'With theme'}</button>{/each}
    </div>
  {/snippet}
  {#snippet problem()}
    {#if news}<Alert tone="ok" flush>{news}</Alert>{/if}
    {#if failed || error}<Alert tone="danger" flush>{failed || error}{#snippet actions()}{#if failed || !themes}<Button size="sm" onclick={() => (failed ? open() : retry())}>Try again</Button>{/if}{/snippet}</Alert>{/if}
  {/snippet}
  {#snippet before()}
    <nav class="flex w-73 flex-none flex-col gap-3.5 overflow-auto border-r border-line-soft bg-panel p-5 max-lg:w-full max-lg:flex-row lg:scroll-pb-36 max-lg:border-r-0 max-lg:border-b max-lg:p-3.5" aria-label="Themes">
      {#if drafts.length}<div class="flex flex-col gap-1.5 max-lg:w-60 max-lg:flex-none" role="group" aria-label="Drafts of themes">
          <h3 class="m-0 text-sm text-muted">Drafts</h3>
          {#each drafts as d (d.id)}<button type="button" class="flex min-h-13 items-center justify-between gap-2 rounded-md border border-line bg-panel px-3 py-2 text-left whitespace-normal" onclick={() => draft(d)}>
              <span class="min-w-0 text-sm font-normal text-muted wrap-anywhere"><b class="block text-control font-label text-fg">{d.name} {d.version}</b>By {d.agent?.name ?? d.by}</span>
              {#if d.ready}<span class="tag ok flex-none">Ready</span>{/if}
            </button>{/each}
        </div>{/if}
      {#each newest as t (t.id)}{@render tile(t.id, t.name, about(t), t)}{/each}
      {@render tile('', 'Standard', now ? 'Made by Contentera' : 'In use on this website')}
      {#if !picked}<div class="grid grid-cols-3 gap-1.5 max-lg:flex max-lg:items-center" role="group" aria-label="Looks of the standard design">
          {@render swatch('', 'Yours', (site.package?.before ?? site.theme)?.paper ?? '#ffffff', (site.package?.before ?? site.theme)?.accent ?? '#1a5a48')}
          {#each Object.entries(looks) as [key, t] (key)}{@render swatch(key, key, t.paper, t.accent)}{/each}
        </div>{/if}
      {#if !themes && !error}<p class="m-0 text-sm text-muted" role="status">Loading themes…</p>{/if}
      {#if themes}<div class="flex flex-none flex-col gap-2 border-line-soft bg-panel max-lg:justify-center lg:sticky lg:-bottom-5 lg:-mx-5 lg:mt-auto lg:-mb-5 lg:border-t lg:px-5 lg:py-3.5">
          <Button class="flex items-center justify-center gap-2" onclick={make}><Icon name="spark" size={18} /> Make a theme</Button>
          {#if admin}<Button class="flex items-center justify-center gap-2" onclick={install}><Icon name="add" size={18} /> Install a theme</Button>
          {:else if !themes.length}<p class="m-0 text-sm text-muted">An administrator can install more themes.</p>{/if}
        </div>{/if}
    </nav>
  {/snippet}
  {#snippet after()}
    <aside class="flex w-75 flex-none flex-col gap-4.5 overflow-auto border-l border-line-soft bg-panel p-5 max-lg:w-full max-lg:border-t max-lg:border-l-0 max-lg:p-4" aria-label="About this theme">
      <div class="wrap-anywhere">
        <h3 class="m-0">{card ? card.name : look ? 'Standard, ' + look : 'Standard'}</h3>
        <span class="mt-1 block text-sm text-muted">{card ? 'Version ' + (picked === now ? site.package!.version : card.version) + ', by ' + card.author : 'Made by Contentera'}</span>
      </div>
      {#if older && card}
        <Alert title={'Version ' + card.version + ' is ready'} flush>Nothing changes until you try it.</Alert>
      {:else if next !== site}
        <button type="button" class="link hidden px-0! text-left max-lg:block" aria-expanded={keeping} onclick={() => (keeping = !keeping)}>
          {kept.length ? 'Keep your ' + listed(kept) : 'Keep colors, fonts or shapes'}
        </button>
        <fieldset class={['m-0 flex min-w-0 flex-col gap-3.5 border-0 border-t border-line-soft p-0 pt-4.5', !keeping && 'max-lg:hidden']}>
          <legend class="float-left p-0 text-md font-semibold">Keep from your website</legend>
          {#each choices as c (c.key)}<label class="flex cursor-pointer gap-3 text-md">
              <input
                type="checkbox"
                class="mt-0.5 size-5 flex-none"
                disabled={c.key === 'fonts' && stuck}
                checked={!!keep[c.key]}
                onchange={(e) => {
                  keep = { ...keep, [c.key]: e.currentTarget.checked };
                  today = false;
                }}
              />
              <span>{c.label}<span class="block text-sm font-normal text-muted">{c.text}</span></span>
            </label>{/each}
        </fieldset>
        <div class="flex flex-col gap-2 border-t border-line-soft pt-4.5 text-sm">
          <h3 class="m-0 text-md">What changes</h3>
          {#if parts}
            <p class="m-0">
              {#if parts.drawn.length}{listed(parts.drawn)} {parts.drawn.length === 1 ? 'gets' : 'get'} a new design.{/if}
              {#if parts.extra.length}{count(parts.extra.length, 'extra section')} {parts.extra.length === 1 ? 'joins' : 'join'} your library.{/if}
            </p>
            {#if !modern(site.theme)}<p class="m-0">The website also gets the new website design, with sections over the full width.</p>{/if}
          {:else}<p class="m-0">{look ? 'Only colors, fonts and shapes change.' : 'The colors and fonts from before the theme come back.'}</p>{/if}
          <p class="m-0">Your words, pictures and pages stay.</p>
        </div>
      {/if}
      {#if admin && versions.length}
        <div class="border-t border-line-soft pt-4.5">
          <h3 class="m-0 text-md">Installed</h3>
          <ul class="m-0 list-none p-0">
            {#each versions as v (v.version)}<li class="flex min-h-11 items-center justify-between gap-2 text-sm">
                Version {v.version}
                <Button variant="link" size="sm" disabled={busy} aria-label={'Remove ' + v.name + ' ' + v.version} onclick={() => remove(v)}>Remove</Button>
              </li>{/each}
          </ul>
        </div>
      {/if}
      <div class="mt-auto flex flex-col gap-2.5 bg-panel max-lg:fixed max-lg:inset-x-0 max-lg:bottom-0 max-lg:z-1 max-lg:border-t max-lg:border-line-soft max-lg:px-4 max-lg:py-3">
        <p class="m-0 text-sm text-muted">{same ? 'This is the look of your draft now.' : 'Changes your draft. Visitors see it when you publish.'}</p>
        {#if older && card}<Button variant="primary" onclick={() => update(card)}>See what changes</Button>
        {:else}<Button variant="primary" {busy} disabled={!next || same || !!failed} onclick={() => use(next!)}>Use theme</Button>{/if}
      </div>
    </aside>
  {/snippet}
</ThemeStage>
