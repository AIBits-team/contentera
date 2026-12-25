<!-- What a newer version of the website's theme changes, page by page, before it goes into the draft. -->
<script lang="ts">
  import { onDestroy } from 'svelte';
  import Icon from '../components/Icon.svelte';
  import Alert from '../components/kit/Alert.svelte';
  import Button from '../components/kit/Button.svelte';
  import Dialog from '../components/kit/Dialog.svelte';
  import CodeLines from './CodeLines.svelte';
  import { loadSaved } from './fontfiles';
  import type { Site } from './site';
  import Segments from './Segments.svelte';
  import { compareCode } from './snippets';
  import ThemeFact from './ThemeFact.svelte';
  import ThemeStage from './ThemeStage.svelte';
  import { openTheme, type OpenTheme } from './themed.svelte';
  import { allowed, allowScripts, listed, lostIn, outdated, useTheme, type ThemePack } from './themes';
  import { changes, type Change } from './themeupdate';

  let { site, opened, admin, to, use, close }: {
    site: Site;
    opened: OpenTheme;
    admin: boolean;
    /** The newer version. */
    to: { id: string; version: string };
    use: (next: Site) => void;
    close: () => void;
  } = $props();
  let old = $state(false),
    at = $state(0),
    error = $state(''),
    pack = $state.raw<ThemePack>(),
    found = $state<Record<string, Change>>({}),
    left = false;
  const from = $derived(site.package!.version);
  const next = $derived(pack && useTheme(site, pack));
  /** Scripts that this website runs, and that are not the same in the new version. */
  const changed = $derived(pack ? outdated(site.package, pack.scripts) : []);
  const kept = $derived(next && pack ? allowed(next.package, pack.scripts) : []);
  let deciding = $state(false);
  const codeBefore = (file: string) => opened.pack?.scripts.find((s) => s.file === file)?.code;
  function amount(before: string, code: string) {
    const lines = compareCode(before, code);
    const [added, gone] = ['added', 'removed'].map((c) => lines.filter((l) => l.change === c).length);
    return [added && (added === 1 ? '1 line is new' : added + ' lines are new'), gone && (gone === 1 ? '1 is gone' : gone + ' are gone')].filter(Boolean).join(', ') || 'Its shared code changed';
  }
  const lost = $derived(pack && opened.pack ? lostIn(site, opened.pack.manifest, pack.manifest) : []);
  const shown = $derived(old ? site : next);

  async function start() {
    error = '';
    try {
      pack = await openTheme(to);
      // Without the version of today there is nothing to compare with. The newer one may still help.
      const now = await openTheme(site.package!).catch(() => undefined);
      if (!now) return;
      for await (const [id, change] of changes(now, pack, site)) {
        if (left) return;
        found[id] = change;
      }
    } catch (e) {
      if (!left) error = e instanceof Error ? e.message : String(e);
    }
  }
  void start();
  $effect(() => void loadSaved(shown?.theme?.fonts, old ? opened.pack : pack));
  onDestroy(() => {
    left = true;
    void loadSaved(site.theme?.fonts, opened.pack);
  });
  const says = (c?: Change) => (!c ? (error || !opened.pack ? '' : 'Comparing…') : c === 'same' ? 'Looks the same' : c === 'different' ? 'Has changes' : 'Cannot be drawn');
  const broken = $derived.by(() => {
    const c = found[site.pages[at].id];
    return typeof c === 'object' ? c.error : '';
  });
</script>

<ThemeStage title={'Update ' + site.package!.name} site={shown} {at} busy={error ? '' : 'Loading the theme…'} onclose={close}>
  {#snippet bar()}
    <div class="w-60"><Segments label="Version" options={[['old', from + ', today'], ['new', to.version + ', new']]} value={old ? 'old' : 'new'} choose={(v) => (old = v === 'old')} /></div>
  {/snippet}
  {#snippet problem()}
    {#if broken}<Alert tone="warn" title={'Version ' + to.version + ' cannot draw this page'} flush>{broken}</Alert>{/if}
  {/snippet}
  {#snippet before()}
    <aside class="flex w-93 flex-none flex-col gap-4.5 overflow-auto border-r border-line-soft bg-panel p-5 max-lg:w-full max-lg:border-r-0 max-lg:border-b max-lg:p-4" aria-label="About this update">
      {#if error}<Alert tone="danger" flush>{error}{#snippet actions()}<Button size="sm" onclick={start}>Try again</Button>{/snippet}</Alert>{/if}
      {#if pack?.manifest.changes.length}<div class="flex flex-col gap-2 wrap-anywhere">
          <h3 class="m-0 text-md">New in {to.version}</h3>
          <ul class="m-0 pl-5 leading-normal text-fg-2">{#each pack.manifest.changes as c, i (i)}<li>{c}</li>{/each}</ul>
          <p class="m-0 text-sm text-muted">Written by {pack.manifest.author}, who made the theme.</p>
        </div>{/if}
      <div class="flex flex-col gap-1 not-first:border-t not-first:border-line-soft not-first:pt-4.5" role="group" aria-label="Your pages">
        <h3 class="m-0 mb-1.5 text-md">Your pages</h3>
        {#each site.pages as p, i (p.id)}<button
            type="button"
            class="flex min-h-12 items-center justify-between gap-3 rounded-md border-0 bg-transparent px-3.5 py-2 text-left text-md font-label whitespace-normal text-fg hover:not-disabled:bg-page aria-pressed:bg-selected aria-pressed:text-link"
            aria-pressed={at === i}
            onclick={() => (at = i)}
          >
            <span class="min-w-0 wrap-anywhere">{p.name}</span><span class="flex-none text-sm font-normal text-fg-2">{says(found[p.id])}</span>
          </button>{/each}
      </div>
      {#each lost as l ((l.section ?? '') + l.setting)}<div class="flex gap-3 rounded-md bg-warn-bg px-4 py-3.5 text-sm text-warn-fg">
          <span class="flex-none [--color-icon-accent:currentColor]"><Icon name="warning" size={20} /></span>
          <p class="m-0 min-w-0 wrap-anywhere">
            {#if l.setting}<b class="block">{l.section ?? 'Theme settings'} {l.section ? 'loses' : 'lose'} a setting</b>Version {to.version} does not use your choice for “{l.setting}”{l.pages.length ? ' on ' + listed(l.pages) : ''}. It is kept, in case you go back.
            {:else}<b class="block">{l.section} is gone</b>Version {to.version} cannot draw this section on {listed(l.pages)}. It stays in your draft, hidden from visitors.{/if}
          </p>
        </div>{/each}
      <div class="mt-auto flex flex-col gap-3 bg-panel pt-1 max-lg:fixed max-lg:inset-x-0 max-lg:bottom-0 max-lg:z-1 max-lg:border-t max-lg:border-line-soft max-lg:px-4 max-lg:py-3">
        <p class="m-0 text-sm text-muted">Your words, pictures, colors and settings stay. Visitors see the update when you publish.</p>
        <div class="flex flex-wrap justify-end gap-2">
          <Button variant="link" onclick={close}>Not now</Button>
          <Button variant="primary" disabled={!next} onclick={() => (changed.length ? (deciding = true) : use(next!))}>Use {to.version} in my draft</Button>
        </div>
      </div>
    </aside>
  {/snippet}
</ThemeStage>
{#if deciding && pack}
  <Dialog open title="Scripts in the update" onclose={() => (deciding = false)}>
    <p>
      Version {to.version} changes {changed.length === 1 ? 'a script' : changed.length + ' scripts'} that {admin ? 'you' : 'an administrator'} allowed. The changed {changed.length === 1 ? 'script stays' : 'scripts stay'} off until {admin ? 'you allow' : 'an administrator allows'} {changed.length === 1 ? 'it' : 'them'} again.
    </p>
    <ul class="m-0 list-none p-0">
      {#each kept as s (s.file)}<ThemeFact icon="check" tone="ok" title={s.label} text="The same as before. It stays allowed." />{/each}
      {#each changed as s (s.file)}
        {@const before = codeBefore(s.file)}
        <ThemeFact icon="warning" title={s.label} text={before === undefined ? 'Its code changed' : amount(before, s.code)} />
        <li class="mb-3"><CodeLines name={s.label} {before} code={s.code} /></li>
      {/each}
    </ul>
    {#snippet footer()}
      {#if admin}
        <Button variant="link" onclick={() => use(next!)}>Keep {changed.length === 1 ? 'it' : 'them'} off</Button>
        <Button variant="primary" onclick={() => use(allowScripts(next!, [...kept, ...changed]))}>Allow the new version</Button>
      {:else}<Button variant="primary" onclick={() => use(next!)}>Continue without {changed.length === 1 ? 'it' : 'them'}</Button>{/if}
    {/snippet}
  </Dialog>
{/if}
