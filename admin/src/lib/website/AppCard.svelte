<!-- Whether visitors can install the website and use it offline: a card in the Publish view, and its settings. -->
<script lang="ts">
  import { api } from '../api';
  import { library } from '../studio/media';
  import Icon from '../components/Icon.svelte';
  import Button from '../components/kit/Button.svelte';
  import Dialog from '../components/kit/Dialog.svelte';
  import { appColors, appName, iconSize, longest, savable, siteName, type App } from './app';
  import { contrast } from './catalog';
  import { shown as themeShown } from './look';
  import type { Site } from './site';

  let { site, live, address, busy = false, chooseIcon, save }: {
    site: Site;
    /** The version that visitors get is an app. */
    live: boolean;
    /** Where the website is public, or nothing while only this computer has it. */
    address: string;
    busy?: boolean;
    chooseIcon: () => void;
    save: (app: App | undefined) => void;
  } = $props();

  let open = $state(false),
    leaving = $state(false),
    trying = $state(false);
  let on = $state(false),
    name = $state(''),
    color = $state(''),
    letter = $state(false),
    button = $state(true),
    pages = $state<string[]>([]);
  const app = $derived(site.app);
  const accent = $derived(themeShown(site.theme).accent);
  const colors = $derived([...new Set([accent, ...appColors, ...(app?.color ? [app.color] : [])])]);
  const names: Record<string, string> = { '#0b4f8a': 'Blue', '#1d1d1f': 'Black' };
  const colorName = (c: string) => (c === accent ? 'Color of the theme' : (names[c] ?? c));
  const usual = $derived(appName({ ...site, app: undefined }));
  const all = $derived(savable(site.pages));

  /** The icon of the website, with its smaller side in pixels. */
  let picture = $state.raw<{ id: string; src: string; size: number } | null>(null);
  const icon = $derived(site.seo?.icon);
  $effect(() => {
    const id = icon;
    if (!id) return;
    let gone = false;
    void (async () => {
      const src = String((await api.getItem(library, id)).picture);
      const image = new Image();
      image.src = src;
      await image.decode();
      if (!gone) picture = { id, src, size: Math.min(image.naturalWidth, image.naturalHeight) };
    })().catch(() => {});
    return () => (gone = true);
  });
  const shown = $derived(icon && picture?.id === icon ? picture : null);
  const small = $derived(!!app && !app.letter && !!shown && shown.size < iconSize);
  const attention = $derived((small ? 1 : 0) + (address ? 0 : 1));
  const chosen = $derived(all.filter((p) => app?.pages.includes(p.id)).map((p) => p.name));
  const listed = (names: string[]) => new Intl.ListFormat('en').format(names);

  function edit() {
    on = !!app;
    name = app?.name ?? usual;
    color = app?.color ?? accent;
    letter = !!app?.letter;
    button = !app?.quiet;
    pages = app?.pages ?? [site.pages[0].id];
    open = true;
  }
  function apply() {
    const own = name.trim();
    save(
      on
        ? {
            ...(own && own !== usual ? { name: own } : {}),
            ...(color !== accent ? { color } : {}),
            ...(letter && icon ? { letter: true as const } : {}),
            ...(button ? {} : { quiet: true as const }),
            pages: $state.snapshot(pages)
          }
        : undefined
    );
    open = leaving = false;
  }
  const count = $derived(all.filter((p) => pages.includes(p.id)).length);
  const note = $derived(
    on
      ? (count ? (count === 1 ? '1 page is' : count + ' pages are') + ' saved on the first visit. ' : 'No page is saved ahead. ') +
          'With a connection, visitors always get the newest version. Goes live when you publish.'
      : live
        ? 'The next publish turns the app off, and also removes the saved pages from the browsers of visitors.'
        : 'The website stays a normal website.'
  );
  const tooSmall = 'The icon is too small';
  const rowClass = 'flex flex-wrap items-start gap-3.5 border-t border-line-soft pt-4';
  const growClass = 'min-w-0 flex-[1_1_0] wrap-anywhere';
  const check = 'flex cursor-pointer gap-3 text-control text-fg';
  const small2 = 'block text-sm font-normal text-muted';
</script>

{#snippet sample(size: string, tone: string, first: boolean)}
  {#if shown && !first}<img class={['flex-none rounded-[22%] border border-line-soft object-cover', size]} src={shown.src} alt="" />
  {:else}<span
      class={['grid flex-none place-items-center rounded-[22%] font-semibold', size]}
      style:background={tone}
      style:color={contrast(tone, '#ffffff') >= 4.5 ? '#ffffff' : '#111111'}
      aria-hidden="true">{[...(name || siteName(site))][0]?.toUpperCase()}</span
    >{/if}
{/snippet}
{#snippet row(tone: 'ok' | 'warn', sign: 'check-circle' | 'warning', title: string, text: string)}
  <div class={rowClass}>
    <span class={tone === 'ok' ? 'text-ok-fg' : 'text-warn-fg'}><Icon name={sign} size={22} /></span>
    <div class={growClass}>
      <b class="font-label">{title}</b>
      <p class="m-0 text-sm text-muted">{text}</p>
      {#if title === tooSmall}
        <div class="mt-2.5 flex flex-wrap items-center gap-x-2.5 gap-y-1.5">
          <button disabled={busy} onclick={chooseIcon}>Choose another icon</button>
          <Button variant="link" disabled={busy} onclick={() => app && save({ ...app, letter: true })}>
            Use the letter {[...appName(site)][0]?.toUpperCase()}
          </Button>
        </div>
      {/if}
    </div>
  </div>
{/snippet}

<section class="flex min-w-0 flex-col items-stretch gap-3.5 rounded-lg bg-panel p-6 shadow-card @max-[900px]:order-3 @max-[900px]:p-4" aria-label="App and offline">
  <div class="flex items-center justify-between gap-3">
    <h2 class="m-0 text-lg">App and offline</h2>
    {#if !app}<span class="tag">Off</span>
    {:else if attention}<span class="tag warn">{attention} to check</span>
    {:else}<span class="tag ok">On</span>{/if}
  </div>
  {#if app}
    {@render row('ok', 'check-circle', 'Visitors can install ' + appName(site), 'On Android, iPhone, iPad and computers.')}
    {@render row('ok', 'check-circle', 'Works without a connection', 'Pages they opened before' + (chosen.length ? ', plus ' + listed(chosen) : '') + '.')}
    {#if small}{@render row('warn', 'warning', tooSmall, 'It has ' + shown?.size + ' pixels on its shorter side. Phones need at least ' + iconSize + ', or the icon looks blurred.')}{/if}
    {#if address}{@render row('ok', 'check-circle', 'Web address', address + ' is secure, so phones can install the website.')}
    {:else}{@render row('warn', 'warning', 'Only on this computer', 'Phones install a website only from a secure web address. Connect one under Where it goes. You can still publish.')}{/if}
  {:else}
    <p class="m-0 text-sm text-muted">Let visitors put the website on their phone or computer and read it without a connection.</p>
  {/if}
  <div class="flex flex-wrap items-center gap-x-2.5 gap-y-1.5">
    <button disabled={busy} onclick={edit}>{app ? 'Change' : 'Set up'}</button>
    {#if app && live && address}<Button variant="link" aria-expanded={trying} onclick={() => (trying = !trying)}>Try it on your phone</Button>{/if}
  </div>
  {#if trying && app && live && address}
    <p class="m-0 rounded-md bg-page px-4 py-3.5 text-sm text-fg-2">
      Open <b class="font-label wrap-anywhere">https://{address}</b> on your phone. {app.quiet
        ? 'Then choose Install app or Add to Home Screen in the menu of the browser.'
        : 'Then press Install app at the end of a page. On iPhone it shows the two steps.'}
    </p>
  {/if}
</section>

{#if open}
  <Dialog open title="App and offline" onclose={() => (open = false)}>
    <div class="flex flex-col gap-4">
      <label class="flex cursor-pointer items-center gap-4 text-control">
        <span class="flex-1">
          <b class="font-label">Visitors can install this website</b>
          <small class={small2}>It gets an icon on their phone or computer, opens in its own window and works without a connection.</small>
        </span>
        <input
          class="relative h-7.75 w-12.75 flex-none cursor-pointer appearance-none rounded-pill border-0 bg-[light-dark(#8e8e93,#6a6a70)] p-0 transition-[background] after:absolute after:top-0.5 after:left-0.5 after:size-6.75 after:rounded-full after:bg-white after:shadow-[0_1px_2px_rgb(0_0_0_/_0.3)] after:transition-transform checked:bg-accent checked:after:translate-x-5"
          type="checkbox"
          role="switch"
          bind:checked={on}
        />
      </label>
      <fieldset class="m-0 flex min-w-0 flex-col gap-4 border-0 border-t border-line-soft p-0 pt-4 disabled:opacity-60" disabled={!on}>
        <div class="flex items-center gap-4 rounded-lg bg-page p-4">
          {@render sample('size-16 text-[32px]', color, letter)}
          <div class="min-w-0 flex-1 wrap-anywhere">
            <b class="font-label">{name || usual}</b>
            <small class={small2}>How the app looks on a phone. {icon ? 'The icon comes from Search and sharing.' : 'Without an icon of your own, it is the first letter.'}</small>
          </div>
        </div>
        <div class="flex flex-wrap items-center gap-x-4 gap-y-2">
          <button type="button" onclick={() => { letter = false; chooseIcon(); }}>{icon ? 'Change icon' : 'Choose icon'}</button>
          {#if icon}<label class={check}><input class="size-5 flex-none" type="checkbox" bind:checked={letter} />Use the first letter</label>{/if}
        </div>
        <div class="grid grid-cols-[repeat(auto-fit,minmax(min(100%,200px),1fr))] gap-4">
          <label class="block font-label">
            Name under the icon
            <input class="mt-1.5 box-border block w-full" maxlength={longest} placeholder={usual} bind:value={name} />
            <small class={['mt-1', small2]}>{[...name].length} of {longest} letters</small>
          </label>
          <div role="radiogroup" aria-label="Color">
            <span class="text-control font-label">Color</span>
            <div class="mt-1.5 flex flex-wrap gap-3">
              {#each colors as c (c)}
                <input
                  class="m-0 size-11 cursor-pointer appearance-none rounded-full border-3 border-panel p-0 outline-2 outline-line checked:outline-3 checked:outline-accent"
                  style:background={c}
                  type="radio"
                  name="app-color"
                  aria-label={colorName(c)}
                  title={colorName(c)}
                  value={c}
                  bind:group={color}
                />
              {/each}
            </div>
          </div>
        </div>
        <label class={check}>
          <input class="size-5 flex-none" type="checkbox" bind:checked={button} />
          <span>Show an Install button at the end of each page
            <small class={small2}>On iPhone it shows the two steps in the browser, because Apple allows no direct install.</small></span>
        </label>
        <div class="flex flex-col gap-3.5 border-t border-line-soft pt-4" role="group" aria-label="Without a connection">
          <div>
            <b class="font-label">Without a connection</b>
            <small class={small2}>Pages that a visitor opened before work. These work too, even if they were never opened:</small>
          </div>
          <div class="flex max-h-60 flex-col gap-3 overflow-y-auto">
            {#each all as p (p.id)}
              <label class={check}>
                <input class="size-5 flex-none" type="checkbox" value={p.id} bind:group={pages} />
                <span>{p.name}<small class={small2}>{p.path}</small></span>
              </label>
            {/each}
          </div>
        </div>
      </fieldset>
      <div class="rounded-md bg-page px-4 py-3.5 text-sm text-fg-2" aria-live="polite">{note}</div>
    </div>
    {#snippet footer()}
      <Button variant="link" onclick={() => (open = false)}>Cancel</Button>
      <Button variant="primary" onclick={() => (!on && live && app ? (leaving = true) : apply())}>Save</Button>
    {/snippet}
  </Dialog>
{/if}
{#if leaving}
  <Dialog open title="Turn off the app?" onclose={() => (leaving = false)}>
    <p>
      With the next publish, {appName(site)} becomes a normal website again. When visitors open it, their browser
      deletes the saved pages.
    </p>
    <p>Icons that people added stay on their phones and open the website. Only they can remove those.</p>
    {#snippet footer()}
      <Button variant="link" onclick={() => (leaving = false)}>Cancel</Button>
      <Button variant="primary" onclick={apply}>Turn off</Button>
    {/snippet}
  </Dialog>
{/if}
