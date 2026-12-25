<!-- A look from a brand: the colors of the logo, a feeling, and three directions from AI, tried on a page of this website. -->
<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import Icon from '../components/Icon.svelte';
  import Alert from '../components/kit/Alert.svelte';
  import Button from '../components/kit/Button.svelte';
  import Spinner from '../components/kit/Spinner.svelte';
  import { colorName, plainLooks, readLogo, suggestLooks, useBrand, type Direction } from './brand';
  import { aiFault, usualModel } from './coder';
  import { installDraft, removeDraft, startDraft, type Draft } from './drafts';
  import { loadSaved } from './fontfiles';
  import { fontStack } from './fontset';
  import type { Site } from './site';
  import ThemeStage from './ThemeStage.svelte';
  import { openTheme, type OpenTheme } from './themed.svelte';
  import type { ThemeCard, ThemePack } from './themes';

  let { site, name, opened, themes, admin, used, use, kept, close }: {
    site: Site;
    /** The name of the website. */
    name: string;
    opened: OpenTheme;
    /** Installed themes, the newest version of each. */
    themes: ThemeCard[];
    admin: boolean;
    /** The look that is in the draft of the website now. */
    used?: Site;
    use: (next: Site) => void;
    /** Tells that there is a new theme, or a draft of one. */
    kept: () => void;
    close: () => void;
  } = $props();
  const uid = $props.id();
  // The page as it was when this opened, so that one direction does not build on another.
  const start = untrack(() => site);
  let logo = $state.raw<{ src: string; colors: string[] }>(),
    feel = $state(''),
    looks = $state.raw<Direction[]>([]),
    chosen = $state(0),
    at = $state(0),
    fromAi = $state(false),
    trouble = $state(''),
    failed = $state(''),
    working = $state.raw<AbortController>(),
    saving = $state(false),
    note = $state(''),
    pack = $state.raw<ThemePack>(),
    picker = $state<HTMLInputElement>();
  let seen: string[] = [];
  let turn = 0;
  const words = (e: unknown) => (e instanceof Error ? e.message : String(e));
  const bases = $derived(themes.filter((t) => Object.keys(t.sections).length).map(({ id, name, description }) => ({ id, name, description })));
  const look = $derived(looks[chosen]);
  const base = $derived(themes.find((t) => t.id === look?.base));
  $effect(() => {
    const ref = base;
    pack = undefined;
    failed = '';
    if (!ref) return;
    let current = true;
    openTheme({ id: ref.id, version: ref.version }).then(
      (p) => current && (pack = p),
      (e) => current && (failed = words(e))
    );
    return () => (current = false);
  });
  const next = $derived(look && (!look.base || pack?.manifest.id === look.base) ? useBrand(start, name, look, look.base ? pack : undefined) : undefined);
  const shown = $derived(look ? next : site);
  // The draft may have more in it, such as an engine that the website had before.
  const mine = $derived(!!next && !!used?.theme && used.package?.id === next.package?.id && (['accent', 'paper', 'ink', 'font', 'body', 'radius', 'space', 'shadow'] as const).every((k) => used.theme![k] === next.theme![k]));
  $effect(() => void loadSaved(shown?.theme?.fonts, look ? pack : opened.pack));
  onDestroy(() => {
    working?.abort();
    void loadSaved(site.theme?.fonts, opened.pack);
  });

  async function choose(file: File) {
    trouble = '';
    try {
      logo = await readLogo(file);
      looks = [];
      seen = [];
      note = '';
    } catch (e) {
      trouble = words(e);
    }
  }
  async function suggest() {
    if (!logo || working) return;
    const now = (working = new AbortController());
    trouble = note = '';
    const { colors } = logo;
    try {
      looks = await suggestLooks(colors, feel, bases, seen, now.signal, await usualModel(now.signal));
      fromAi = true;
    } catch (e) {
      if (now.signal.aborted) return;
      // Something to look at is better than nothing, and it says where it comes from.
      trouble = aiFault(e) + ' These come from your colors alone.';
      looks = plainLooks(colors, bases, turn++);
      fromAi = false;
    } finally {
      if (working === now) working = undefined;
    }
    seen = [...seen, ...looks.map((l) => l.name)];
    chosen = 0;
  }
  async function save() {
    saving = true;
    note = failed = '';
    let made: Draft | undefined;
    try {
      const { name, description, colors, fonts, shapes } = look;
      const theme = base && { id: base.id, version: base.version };
      made = (await startDraft({ brand: { name, description, colors, fonts, shapes }, theme })).draft;
      if (admin) await installDraft(made);
      note = admin ? name + ' 1.0.0 is in your themes. Every website can use it.' : name + ' waits in the gallery as a draft. An administrator can install it.';
      kept();
    } catch (e) {
      if (made && admin) await removeDraft(made.id).catch(() => undefined);
      failed = words(e);
    } finally {
      saving = false;
    }
  }
  const capital = (text: string) => text[0].toUpperCase() + text.slice(1);
</script>

<ThemeStage title="A theme from your brand" site={shown} {at} busy={failed ? '' : 'Loading the theme…'} onclose={() => !saving && close()}>
  {#snippet bar()}
    {#if site.pages.length > 1}<select class="min-h-11 max-w-44" aria-label="Page" bind:value={at}>
        {#each site.pages as p, i (p.id)}<option value={i}>{p.name}</option>{/each}
      </select>{/if}
  {/snippet}
  {#snippet problem()}
    {#if failed}<Alert tone="danger" flush>{failed}</Alert>{/if}
    {#if look}<p class="m-0 flex items-center gap-2.5 text-control"><span class="text-ok-fg [--color-icon-accent:currentColor]"><Icon name="check" size={20} /></span>{look.care}</p>{/if}
  {/snippet}
  {#snippet before()}
    <aside class={['flex w-100 flex-none flex-col border-r border-line-soft bg-panel max-lg:w-full max-lg:border-r-0', looks.length ? 'max-lg:order-2 max-lg:border-t' : 'max-lg:border-b']} aria-label="Your brand">
      <div class="flex min-h-0 flex-1 flex-col gap-4.5 overflow-auto p-5 max-lg:flex-none max-lg:p-4">
        <div class="flex items-center gap-3.5">
          {#if logo}<img class="size-12 flex-none rounded-lg object-contain" src={logo.src} alt="Your logo" />
          {:else}<span class="grid size-12 flex-none place-items-center rounded-lg bg-page text-link"><Icon name="field-image" size={24} /></span>{/if}
          <div class="min-w-0 flex-1">
            <b class="text-md font-label">Your logo</b>
            {#if logo}<ul class="m-0 flex list-none flex-wrap gap-x-3.5 gap-y-1 p-0 text-sm text-muted">
                {#each logo.colors as c (c)}<li class="flex items-center gap-1.5"><svg class="size-4.5" viewBox="0 0 18 18" aria-hidden="true"><circle cx="9" cy="9" r="8.5" fill={c} stroke="currentColor" stroke-opacity=".3" /></svg>{capital(colorName(c))}</li>{/each}
              </ul>
            {:else}<span class="block text-sm text-muted">We read only its colors. The picture stays in your browser.</span>{/if}
          </div>
          <Button onclick={() => picker?.click()}>{logo ? 'Replace' : 'Choose'}</Button>
          <input
            bind:this={picker} class="hidden" type="file" accept="image/png,image/jpeg,image/webp,image/svg+xml" aria-label="Logo file"
            onchange={(e) => {
              const [file] = e.currentTarget.files ?? [];
              e.currentTarget.value = '';
              if (file) void choose(file);
            }}
          />
        </div>
        <div class="flex flex-col gap-1.5">
          <label class="text-control font-label" for="{uid}-feel">How should it feel?</label>
          <textarea class="w-full" id="{uid}-feel" rows="2" maxlength="400" placeholder="Calm and trustworthy, for families who travel with children" bind:value={feel}></textarea>
        </div>
        {#if trouble}<p class="m-0 text-sm text-danger-fg" role="alert">{trouble}</p>{/if}
        {#if working}<div class="flex items-center gap-2.5 text-sm" role="status"><Spinner />Looking for three directions...<Button variant="link" size="sm" onclick={() => working?.abort()}>Stop</Button></div>
        {:else if !looks.length}<Button disabled={!logo} onclick={suggest}>Suggest three directions</Button>{/if}
        {#if looks.length}
          <div class="flex flex-col gap-2.5" role="group" aria-labelledby="{uid}-looks">
            <div class="flex items-center justify-between"><h3 class="m-0 text-md" id="{uid}-looks">Three directions</h3><Button variant="link" class="px-1.5!" disabled={!!working} onclick={suggest}>Suggest others</Button></div>
            {#each looks as l, i (l.name + i)}<button
                type="button"
                class="flex items-center gap-3.5 rounded-lg border-2 border-line-soft bg-panel p-3 text-left whitespace-normal aria-pressed:border-accent"
                aria-pressed={chosen === i}
                onclick={() => {
                  chosen = i;
                  note = '';
                }}
              >
                <svg class="h-15.5 w-21 flex-none rounded-md border border-line-soft" viewBox="0 0 84 62" aria-hidden="true">
                  <rect width="84" height="62" fill={l.colors.paper} />
                  <rect width="84" height="13" fill={l.colors.main} />
                  <text x="9" y="45" font-size="21" font-weight="600" font-family={fontStack(l.fonts.headings ?? '', true)} fill={l.colors.main}>Aa</text>
                  <rect x="48" y="31" width="27" height="14" rx={Math.min(7, (l.shapes.corners ?? 0) / 3)} fill={l.colors.main} />
                </svg>
                <span class="min-w-0 text-sm font-normal text-muted wrap-anywhere"><b class="block text-md font-label text-fg">{l.name}</b>{l.about}</span>
              </button>{/each}
          </div>
        {/if}
      </div>
      <div class="flex flex-col gap-2.5 border-t border-line-soft bg-panel px-5 pt-3.5 pb-4.5 max-lg:fixed max-lg:inset-x-0 max-lg:bottom-0 max-lg:z-1 max-lg:px-4 max-lg:py-3">
        <p class="m-0 text-sm text-muted" role="status">
          {#if note}{note}{:else if mine}{look.name} is in your draft. Undo brings the old look back.
          {:else}Your words, pictures and pages stay.{looks.length && fromAi ? ' AI chose this. It can be wrong.' : ''}{/if}
        </p>
        <div class="flex justify-end gap-2">
          <Button variant="link" busy={saving} busyLabel="Saving" disabled={!next || !!working || !!note} onclick={save}>Save as a theme</Button>
          <Button variant="primary" disabled={!next || mine || saving || !!working} onclick={() => use(next!)}>Use in my draft</Button>
        </div>
      </div>
    </aside>
  {/snippet}
</ThemeStage>
