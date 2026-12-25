<!-- The theme of the website, with its updates, and the dialogs around choosing another one. -->
<script lang="ts">
  import { api, describeError } from '../api';
  import Alert from '../components/kit/Alert.svelte';
  import Button from '../components/kit/Button.svelte';
  import Dialog from '../components/kit/Dialog.svelte';
  import InstallTheme from './InstallTheme.svelte';
  import DarkCheck from './DarkCheck.svelte';
  import { darkParts } from './darkcheck';
  import { modern, shown } from './look';
  import { delivery, local } from './publishing';
  import type { Site } from './site';
  import { listDrafts, type Draft } from './drafts';
  import ThemeBrand from './ThemeBrand.svelte';
  import ThemeDraft from './ThemeDraft.svelte';
  import ThemeFact from './ThemeFact.svelte';
  import ThemeGallery from './ThemeGallery.svelte';
  import ThemeScripts from './ThemeScripts.svelte';
  import ThemeSettings from './ThemeSettings.svelte';
  import ThemePreview from './ThemePreview.svelte';
  import ThemeStart from './ThemeStart.svelte';
  import ThemeUpdate from './ThemeUpdate.svelte';
  import ThemeWorkshop from './ThemeWorkshop.svelte';
  import { openTheme, type OpenTheme } from './themed.svelte';
  import { allowed, allowScripts, count, dayOf, listed, newer, onlyIn, useTheme, type SampleTheme, type ThemeCard } from './themes';

  let { site, id, name, opened, apply, visit }: {
    site: Site;
    /** The saved website, or nothing yet. */
    id: string;
    /** The name of the website. */
    name: string;
    opened: OpenTheme;
    /** Changes the draft, as one step to undo. */
    apply: (next: Site) => void;
    /** Shows an element on the canvas, or the library for its dark logo. */
    visit: (page: number, part: number, logo?: boolean) => void;
  } = $props();
  type Use = { id: string; name: string; live: boolean };
  let gallery = $state(false),
    settings = $state(false),
    scripts = $state(false),
    checking = $state(false),
    updating = $state(false),
    ask = $state<'' | 'install' | 'switch' | 'leave' | 'used'>(''),
    themes = $state.raw<ThemeCard[]>(),
    samples = $state.raw<SampleTheme[]>([]),
    admin = $state(false),
    picked = $state(''),
    next = $state.raw<Site>(),
    error = $state(''),
    busy = $state(false),
    used = $state.raw<{ card: ThemeCard; by: Use[] }>();
  let drafts = $state.raw<Draft[]>([]),
    /** The screen for making a theme that is open over the gallery. */
    making = $state<'' | 'start' | 'brand' | 'draft' | 'workshop' | 'try'>(''),
    draft = $state.raw<Draft>(),
    news = $state('');
  const now = $derived(site.package);
  const here = $derived(themes?.find((t) => t.id === now?.id && t.version === now?.version));
  /** The newest version, when the website uses an older one. */
  const update = $derived(now && themes?.find((t) => t.id === now.id && newer(t.version, now.version)));
  const previous = $derived(now?.from && themes?.some((t) => t.id === now.id && t.version === now.from!.version) ? now.from : undefined);
  /** Sections that nothing could draw after the change. */
  const lost = $derived(now && next && next.package?.id !== now.id ? onlyIn(site, now.id) : []);
  const lostPages = $derived([...new Set(lost.map((l) => l.page.name))]);
  /** The scripts that the theme brings, and the ones that may run. */
  const brought = $derived(opened.pack?.scripts ?? []);
  const running = $derived(allowed(now, brought));
  const them = $derived(brought.length === 1 ? 'it' : 'them');
  const first = $derived(shown(site.theme));
  const facts = $derived([
    ['Visitors see', { light: 'Light', dark: 'Dark', device: 'Light or dark', switch: 'Light, dark, switch' }[site.theme?.mode ?? 'light']],
    ...(site.theme?.mode ? [['Dark colors', site.theme.dark ? 'Chosen' : 'Made from the light ones']] : []),
    [
      'Buttons',
      [site.theme?.buttons?.style, site.theme?.buttons?.shape].filter((v) => v !== undefined).map((v) => v[0].toUpperCase() + v.slice(1)).join(', ') || 'As in the theme'
    ]
  ]);
  const message = (e: unknown) => (e instanceof Error ? e.message : describeError(e));

  async function load() {
    error = '';
    try {
      if (!local) throw Error('Contentera can only show themes at localhost:8081, on the computer that runs it.');
      ({ themes, samples } = await delivery<{ themes: ThemeCard[]; samples: SampleTheme[] }>('', 'themes'));
      if (gallery) drafts = await listDrafts();
    } catch (e) {
      error = message(e);
    }
  }
  // The card shows the picture of the theme, and whether there is a newer version.
  $effect(() => {
    if (site.package && !themes && local) void load();
  });
  const whoami = () => void api.me().then((me) => (admin = !!me.admin), () => undefined);
  $effect(() => {
    if (brought.length) whoami();
  });
  async function choose() {
    picked = now?.id ?? '';
    gallery = true;
    news = '';
    whoami();
    await load();
  }
  /** Asks first when the change means more than another look. */
  function use(chosen: Site) {
    next = chosen;
    if (next.engine !== site.engine) ask = 'switch';
    else if (lost.length) ask = 'leave';
    else finish();
  }
  function finish() {
    apply(next!);
    ask = '';
    updating = false;
    // A look from a brand can still be saved as a theme, or changed for another one.
    if (making !== 'brand') gallery = false;
  }
  function work(chosen: Draft, how: typeof making) {
    draft = chosen;
    making = how;
  }
  /** Back to the gallery, which shows the theme that is new there. */
  function added(card: ThemeCard) {
    making = '';
    picked = card.id;
    news = card.name + ' ' + card.version + ' is installed. Your websites did not change.';
    void load();
  }
  function back() {
    making = '';
    void load();
  }
  function showUpdate() {
    gallery = false;
    updating = true;
  }
  async function goBack() {
    busy = true;
    error = '';
    try {
      const pack = await openTheme({ id: now!.id, version: previous!.version });
      apply(useTheme(site, pack));
    } catch (e) {
      error = message(e);
    } finally {
      busy = false;
    }
  }
  async function remove(card: ThemeCard) {
    busy = true;
    error = '';
    try {
      const { id, version } = card;
      const { used: by } = await delivery<{ used: Use[] }>('', 'theme-remove', { options: { id, version } });
      if (by.length) {
        used = { card, by };
        ask = 'used';
      } else {
        await load();
        if (!themes?.some((t) => t.id === picked)) picked = now?.id ?? '';
      }
    } catch (e) {
      error = message(e);
    } finally {
      busy = false;
    }
  }
</script>

<section class="mb-5" aria-label="Theme">
  <div class="overflow-hidden rounded-lg border border-line">
    <ThemePreview
      picture={site.package && here?.preview}
      paper={first.paper}
      ink={first.ink}
      accent={first.accent}
    />
    <div class="border-t border-line-soft px-4 pt-3 pb-3.5 text-sm text-muted">
      <b class="block text-md font-label text-fg">{site.package?.name ?? 'Standard'}</b>
      {#if site.package}Version {site.package.version}{here ? ', by ' + here.author : ''}{:else}Made by Contentera{/if}
    </div>
  </div>
  {#if modern(site.theme)}<button class="mt-2.5 w-full" onclick={() => (settings = true)}>Theme settings</button>{/if}
  <button class="mt-2.5 w-full" onclick={choose}>Change theme</button>
  {#if update}<div class="mt-2.5"><Alert title={'Version ' + update.version + ' is ready'} flush>
        <span class="mb-2.5 block">Nothing changes until you try it.</span>
        <Button size="sm" onclick={showUpdate}>See what changes</Button>
      </Alert></div>
  {:else if now?.from}<p class="mt-2.5 mb-0 text-sm text-muted">You updated from {now.from.version} on {dayOf(now.from.on)}. Visitors see it after you publish.</p>
    {#if previous}<Button variant="link" class="px-0!" {busy} onclick={goBack}>Go back to {previous.version}</Button>{/if}{/if}
  {#if modern(site.theme)}<dl class="mt-4 mb-0 text-sm">
      {#each facts as [what, now] (what)}<div class="flex justify-between gap-3 border-t border-line-soft py-2.5"><dt class="text-muted">{what}</dt><dd class="m-0 text-right">{now}</dd></div>{/each}
    </dl>
    {#if site.theme?.mode && darkParts(site).length}<button class="w-full" onclick={() => (checking = true)}>Check the dark version</button>{/if}{/if}
  {#if brought.length}<div class="mt-4 flex flex-col gap-2 border-t border-line-soft pt-3" role="group" aria-label="Scripts of the theme">
      <div class="flex items-center justify-between gap-3"><b class="font-label">{count(brought.length, 'script')}</b><span class={['tag', running.length === brought.length && 'ok']}>{running.length === brought.length ? 'Allowed' : running.length ? running.length + ' of ' + brought.length + ' allowed' : 'Off'}</span></div>
      <p class="m-0 text-sm text-muted">
        {#if running.length === brought.length}Allowed for this website on {dayOf(now!.scripts![running[0].file].on)}.
        {:else if !admin}Only an administrator can allow scripts. You can try them.
        {:else if running.length}{listed(brought.filter((s) => !running.includes(s)).map((s) => s.label))} {brought.length - running.length === 1 ? 'stays' : 'stay'} off until you allow {brought.length - running.length === 1 ? 'it' : 'them'}.
        {:else}Pages work without {them}. What {them === 'it' ? 'it does' : 'they do'} is off: {listed(brought.map((s) => s.label))}.{/if}
      </p>
      <button class="w-full" onclick={() => (scripts = true)}>{admin ? 'Look at the script' + (brought.length === 1 ? '' : 's') : 'Try ' + them}</button>
      {#if admin && running.length}<Button variant="link" onclick={() => apply(allowScripts(site, []))}>Turn {them} off</Button>{/if}
    </div>{/if}
  {#if error && !gallery}<div class="mt-2.5"><Alert tone="danger" flush>{error}</Alert></div>{/if}
  {#if opened.error}<div class="mt-2.5"><Alert tone="warn" title="The theme cannot be shown" flush>
        <span class="mb-2.5 block">{opened.error}</span>
        <Button size="sm" onclick={opened.retry}>Try again</Button>
      </Alert></div>{/if}
</section>

{#if settings}
  <ThemeSettings
    {site}
    {opened}
    use={(chosen) => {
      const before = site.theme?.mode;
      apply(chosen);
      settings = false;
      checking = !before && !!chosen.theme?.mode && darkParts(chosen).length > 0;
    }}
    close={() => (settings = false)}
  />
{/if}
{#if scripts && opened.pack}
  <ThemeScripts {site} {id} {name} pack={opened.pack} {admin} {apply} close={() => (scripts = false)} />
{/if}
{#if checking}
  <DarkCheck
    {site}
    {apply}
    visit={(...at) => {
      checking = false;
      visit(...at);
    }}
    close={() => (checking = false)}
  />
{/if}
{#if gallery}
  <ThemeGallery {site} {name} {opened} {themes} {drafts} {admin} {busy} {error} {news} bind:picked retry={load} {use} update={showUpdate} install={() => (ask = 'install')} make={() => (making = 'start')} draft={(d) => work(d, 'draft')} {remove} close={() => (gallery = false)} />
{/if}
{#if making === 'start'}
  <ThemeStart themes={themes ?? []} {samples} {admin} brand={() => (making = 'brand')} started={(d) => work(d, 'workshop')} close={back} />
{:else if making === 'brand'}
  <ThemeBrand
    {site} {name} {opened} {admin} {use}
    themes={(themes ?? []).filter((t, i, all) => all.findIndex((o) => o.id === t.id) === i)}
    used={site}
    kept={() => void load()}
    close={back}
  />
{:else if making === 'draft' && draft}
  <ThemeDraft {draft} {admin} open={(code) => (making = code ? 'workshop' : 'try')} installed={added} removed={back} close={back} />
{:else if draft && making}
  <ThemeWorkshop {site} {name} id={draft.id} {admin} code={making === 'workshop'} installed={added} close={back} />
{/if}
{#if updating && update}
  <ThemeUpdate {site} {opened} {admin} to={update} {use} close={() => (updating = false)} />
{/if}
{#if ask === 'install'}
  <InstallTheme
    {samples}
    installed={() => void load()}
    use={(t) => {
      picked = t.id;
      ask = '';
    }}
    close={() => (ask = '')}
  />
{:else if ask === 'switch'}
  <Dialog open title="Switch to Astro for this theme?" onclose={() => (ask = '')}>
    <p>Themes with their own code need the Astro engine. This website uses Svelte.</p>
    <ul class="m-0 list-none p-0">
      <ThemeFact icon="check" tone="ok" title="Pages, words and pictures stay" text="Your draft keeps everything you made" />
      <ThemeFact icon="check" tone="ok" title="Widgets without theme design look the same" text="Both engines draw them alike" />
      <ThemeFact icon="check" tone="ok" title="You can go back" text="Undo, or choose Svelte again with the standard theme" />
    </ul>
    {#snippet footer()}
      <Button variant="link" onclick={() => (ask = '')}>Cancel</Button>
      <Button variant="primary" onclick={() => (lost.length ? (ask = 'leave') : finish())}>Switch and use theme</Button>
    {/snippet}
  </Dialog>
{:else if ask === 'leave'}
  <Dialog open title={'Use ' + (next?.package?.name ?? 'Standard') + '?'} onclose={() => (ask = '')}>
    <p>
      Your {lostPages.length === 1 ? 'page' : 'pages'} {listed(lostPages)} {lostPages.length === 1 ? 'has' : 'have'}
      {count(lost.length, 'section')} that only {site.package?.name} can draw.
    </p>
    <ul class="m-0 list-none p-0">
      {#each lost as { block }, i (i)}<ThemeFact icon="collections" title={block.heading || block.own!.name} text="Kept in your draft, hidden from visitors" />{/each}
    </ul>
    <p class="mt-3 text-sm text-muted">They come back if you use {site.package?.name} again. You can also delete them in the editor.</p>
    {#snippet footer()}
      <Button variant="link" onclick={() => (ask = '')}>Cancel</Button>
      <Button variant="primary" onclick={finish}>Use theme</Button>
    {/snippet}
  </Dialog>
{:else if ask === 'used' && used}
  {@const { card, by } = used}
  <Dialog open title={card.name + ' is in use'} onclose={() => (ask = '')} hideClose>
    <p>{by.length === 1 ? '1 website uses' : by.length + ' websites use'} {card.name} {card.version}. Choose another theme or version for {by.length === 1 ? 'it' : 'them'} first.</p>
    <ul class="m-0 list-none p-0">
      {#each by as u (u.id)}<ThemeFact icon="website-studio" title={u.name} text={'Version ' + card.version + ', ' + (u.live ? 'live' : 'draft')} />{/each}
    </ul>
    <p class="mt-3 text-sm text-muted">Only administrators can install and remove themes.</p>
    {#snippet footer()}<Button variant="primary" onclick={() => (ask = '')}>Close</Button>{/snippet}
  </Dialog>
{/if}
