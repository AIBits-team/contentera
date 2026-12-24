<!-- The theme of the website, and the dialogs to choose another one, install one and remove one. -->
<script lang="ts">
  import { api, describeError } from '../api';
  import Alert from '../components/kit/Alert.svelte';
  import Button from '../components/kit/Button.svelte';
  import Dialog from '../components/kit/Dialog.svelte';
  import Icon from '../components/Icon.svelte';
  import InstallTheme from './InstallTheme.svelte';
  import { modern } from './look';
  import { delivery, local } from './publishing';
  import type { Site } from './site';
  import ThemeFact from './ThemeFact.svelte';
  import ThemePreview from './ThemePreview.svelte';
  import { openTheme, type OpenTheme } from './themed.svelte';
  import { count, listed, onlyIn, partsOf, useStandard, useTheme, type ThemeCard } from './themes';
  import { upgrade } from './upgrade';

  let { site, name, opened, apply }: {
    site: Site;
    /** The name of the website. */
    name: string;
    opened: OpenTheme;
    /** Changes the draft, as one step to undo. */
    apply: (next: Site) => void;
  } = $props();
  type Use = { id: string; name: string; live: boolean };
  let step = $state<'' | 'choose' | 'install' | 'switch' | 'leave' | 'used'>(''),
    themes = $state.raw<ThemeCard[]>(),
    sample = $state(false),
    admin = $state(false),
    picked = $state(''),
    error = $state(''),
    busy = $state(false),
    uses = $state.raw<Use[]>([]);
  const keyOf = (t?: { id: string; version: string }) => (t ? t.id + '@' + t.version : '');
  const now = $derived(keyOf(site.package));
  const card = $derived(themes?.find((t) => keyOf(t) === picked));
  const here = $derived(themes?.find((t) => keyOf(t) === now));
  const parts = $derived(card && partsOf(card));
  /** Sections that nothing could draw after the change. */
  const lost = $derived(site.package && site.package.id !== card?.id ? onlyIn(site, site.package.id) : []);
  const lostPages = $derived([...new Set(lost.map((l) => l.page.name))]);
  const message = (e: unknown) => (e instanceof Error ? e.message : describeError(e));

  async function load() {
    error = '';
    try {
      if (!local) throw Error('Contentera can only show themes at localhost:8081, on the computer that runs it.');
      ({ themes, sample } = await delivery<{ themes: ThemeCard[]; sample: boolean }>('', 'themes'));
    } catch (e) {
      error = message(e);
    }
  }
  // The card shows the picture of the theme.
  $effect(() => {
    if (site.package && !themes && local) void load();
  });
  async function choose() {
    picked = now;
    step = 'choose';
    void api.me().then((me) => (admin = !!me.admin), () => undefined);
    await load();
  }
  /** Asks first when the change means more than another look. */
  function next(from: 'choose' | 'switch' | 'leave') {
    if (from === 'choose' && card && site.engine !== 'astro') step = 'switch';
    else if (from !== 'leave' && lost.length) step = 'leave';
    else void use();
  }
  async function use() {
    busy = true;
    error = '';
    try {
      if (!card) apply(useStandard(site));
      else {
        const pack = await openTheme(card);
        apply(useTheme(modern(site.theme) ? site : upgrade(site, name), pack.manifest, pack.fonts));
      }
      step = '';
    } catch (e) {
      error = message(e);
      step = 'choose';
    } finally {
      busy = false;
    }
  }
  async function remove() {
    if (!card || !window.confirm('Remove ' + card.name + ' ' + card.version + ' from Contentera?')) return;
    busy = true;
    error = '';
    try {
      const { id, version } = card;
      uses = (await delivery<{ used: Use[] }>('', 'theme-remove', { options: { id, version } })).used;
      if (uses.length) step = 'used';
      else {
        picked = now;
        await load();
      }
    } catch (e) {
      error = message(e);
    } finally {
      busy = false;
    }
  }
  const design = (c: ThemeCard) => {
    const { drawn, extra } = partsOf(c);
    return [drawn.length && 'own design for ' + count(drawn.length, 'widget'), extra.length && count(extra.length, 'extra section')].filter(Boolean).join(', ');
  };
</script>

<section class="mb-5" aria-label="Theme">
  <div class="overflow-hidden rounded-lg border border-line">
    <ThemePreview
      picture={site.package && here?.preview}
      paper={site.theme?.paper}
      ink={site.theme?.ink}
      accent={site.theme?.accent}
    />
    <div class="border-t border-line-soft px-4 pt-3 pb-3.5 text-sm text-muted">
      <b class="block text-md font-label text-fg">{site.package?.name ?? 'Standard'}</b>
      {#if site.package}Version {site.package.version}{here ? ', by ' + here.author : ''}{:else}Made by Contentera{/if}
    </div>
  </div>
  <button class="mt-2.5 w-full" onclick={choose}>Change theme</button>
  {#if site.package}<p class="mt-2.5 mb-0 text-sm text-muted">
      This website stays on version {site.package.version}, also when a newer one is installed.
    </p>{/if}
  {#if opened.error}<div class="mt-2.5"><Alert tone="warn" title="The theme cannot be shown" flush>
        {opened.error}
        {#snippet actions()}<Button size="sm" onclick={opened.retry}>Try again</Button>{/snippet}
      </Alert></div>{/if}
</section>

{#snippet tile(key: string, title: string, text: string, theme?: ThemeCard)}
  <button
    class="flex flex-col items-stretch overflow-hidden rounded-lg border-2 border-line bg-panel p-0 text-left whitespace-normal aria-pressed:border-accent"
    aria-pressed={picked === key}
    onclick={() => (picked = key)}
  >
    {#if theme}<ThemePreview picture={theme.preview} paper={theme.colors.paper} ink={theme.colors.text} accent={theme.colors.main} />{:else}<ThemePreview />{/if}
    <span class="block border-t border-line-soft px-4 pt-3 pb-3.5 text-sm font-normal text-muted">
      <b class="flex items-center gap-2 text-md font-label text-fg">{title}{#if now === key}<span class="rounded-pill bg-selected px-2 py-0.5 text-xs text-link">In use</span>{/if}</b>
      {text}
    </span>
  </button>
{/snippet}

{#if step === 'choose'}
  <Dialog open title="Themes" size="lg" onclose={() => !busy && (step = '')}>
    <div class="flex flex-col gap-4.5">
      {#if error}<Alert tone="danger" flush>{error}{#snippet actions()}{#if !themes}<Button size="sm" onclick={load}>Try again</Button>{/if}{/snippet}</Alert>{/if}
      {#if admin && themes}<div><Button onclick={() => (step = 'install')}><Icon name="add" size={18} /> Install a theme</Button></div>{/if}
      <div class="grid grid-cols-2 gap-4 max-[620px]:grid-cols-1">
        {@render tile('', 'Standard', 'Made by Contentera')}
        {#each themes ?? [] as t (keyOf(t))}{@render tile(keyOf(t), t.name, 'Version ' + t.version + ', ' + design(t) + '.', t)}{/each}
      </div>
      {#if !themes && !error}<p class="m-0 text-sm text-muted" role="status">Loading themes…</p>{/if}
      {#if themes && !themes.length}<p class="m-0 text-sm text-muted">
          {admin ? 'Install a theme to give this website another design.' : 'An administrator can install more themes.'}
        </p>{/if}
      {#if card && parts && picked !== now}<p class="m-0 rounded-md bg-page px-4 py-3.5 text-sm">
          <strong>Your words, pictures and pages stay.</strong>
          {#if parts.drawn.length}{listed(parts.drawn)} {parts.drawn.length === 1 ? 'gets' : 'get'} the theme’s design.{/if}
          Your other widgets keep the standard design in the theme’s colors and fonts.
          {#if !modern(site.theme)}The website also gets the new website design, with sections over the full width.{/if}
        </p>
      {:else if !card && picked !== now}<p class="m-0 rounded-md bg-page px-4 py-3.5 text-sm">
          <strong>Your words, pictures and pages stay.</strong> The colors and fonts from before the theme come back.
        </p>{/if}
      {#if admin && card && picked !== now}<div class="-my-2 -ml-3"><Button variant="link" disabled={busy} onclick={remove}>Remove {card.name} {card.version} from Contentera</Button></div>{/if}
      <p class="m-0 text-sm text-muted">Changes your draft. Visitors see it when you publish.</p>
    </div>
    {#snippet footer()}
      <Button variant="link" disabled={busy} onclick={() => (step = '')}>Cancel</Button>
      <Button variant="primary" {busy} busyLabel="Loading the theme" disabled={picked === now} onclick={() => next('choose')}>Use theme</Button>
    {/snippet}
  </Dialog>
{:else if step === 'install'}
  <InstallTheme
    {sample}
    installed={() => void load()}
    use={(t) => {
      themes = [t, ...(themes ?? []).filter((v) => keyOf(v) !== keyOf(t))];
      picked = keyOf(t);
      if (picked === now) step = '';
      else next('choose');
    }}
    close={() => (step = 'choose')}
  />
{:else if step === 'switch'}
  <Dialog open title="Switch to Astro for this theme?" onclose={() => !busy && (step = 'choose')}>
    <p>Themes with their own code need the Astro engine. This website uses Svelte.</p>
    <ul class="m-0 list-none p-0">
      <ThemeFact icon="check" tone="ok" title="Pages, words and pictures stay" text="Your draft keeps everything you made" />
      <ThemeFact icon="check" tone="ok" title="Widgets without theme design look the same" text="Both engines draw them alike" />
      <ThemeFact icon="check" tone="ok" title="You can go back" text="Undo, or choose Svelte again with the standard theme" />
    </ul>
    {#snippet footer()}
      <Button variant="link" disabled={busy} onclick={() => (step = 'choose')}>Cancel</Button>
      <Button variant="primary" {busy} busyLabel="Loading the theme" onclick={() => next('switch')}>Switch and use theme</Button>
    {/snippet}
  </Dialog>
{:else if step === 'leave'}
  <Dialog open title={'Use ' + (card?.name ?? 'Standard') + '?'} onclose={() => !busy && (step = 'choose')}>
    <p>
      Your {lostPages.length === 1 ? 'page' : 'pages'} {listed(lostPages)} {lostPages.length === 1 ? 'has' : 'have'}
      {count(lost.length, 'section')} that only {site.package?.name} can draw.
    </p>
    <ul class="m-0 list-none p-0">
      {#each lost as { block }, i (i)}<ThemeFact icon="collections" title={block.heading || block.own!.name} text="Kept in your draft, hidden from visitors" />{/each}
    </ul>
    <p class="mt-3 text-sm text-muted">They come back if you use {site.package?.name} again. You can also delete them in the editor.</p>
    {#snippet footer()}
      <Button variant="link" disabled={busy} onclick={() => (step = 'choose')}>Cancel</Button>
      <Button variant="primary" {busy} busyLabel="Loading the theme" onclick={() => next('leave')}>Use theme</Button>
    {/snippet}
  </Dialog>
{:else if step === 'used' && card}
  <Dialog open title={card.name + ' is in use'} onclose={() => (step = 'choose')} hideClose>
    <p>{uses.length === 1 ? '1 website uses' : uses.length + ' websites use'} {card.name} {card.version}. Choose another theme for {uses.length === 1 ? 'it' : 'them'} first.</p>
    <ul class="m-0 list-none p-0">
      {#each uses as u (u.id)}<ThemeFact icon="website-studio" title={u.name} text={'Version ' + card.version + ', ' + (u.live ? 'live' : 'draft')} />{/each}
    </ul>
    <p class="mt-3 text-sm text-muted">Only administrators can install and remove themes.</p>
    {#snippet footer()}<Button variant="primary" onclick={() => (step = 'choose')}>Close</Button>{/snippet}
  </Dialog>
{/if}
