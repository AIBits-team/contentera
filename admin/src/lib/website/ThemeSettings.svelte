<!-- Colors for light and dark, buttons, and what the theme lets the owner choose, tried on a page of the website. -->
<script lang="ts">
  import { untrack } from 'svelte';
  import Alert from '../components/kit/Alert.svelte';
  import Button from '../components/kit/Button.svelte';
  import { buttonShapes, buttonStyles, contrast, type Theme } from './catalog';
  import FieldList from './FieldList.svelte';
  import { darkColors, versions } from './look';
  import Segments from './Segments.svelte';
  import type { Site } from './site';
  import type { OpenTheme } from './themed.svelte';
  import { colorsFrom, valuesFor } from './themes';
  import ThemeStage from './ThemeStage.svelte';
  let { site, opened, use, close }: {
    site: Site;
    opened: OpenTheme;
    use: (next: Site) => void;
    close: () => void;
  } = $props();
  const uid = $props.id();
  let draft = $state.raw(untrack(() => site));
  let part = $state<'colors' | 'buttons' | 'theme'>('colors');
  let dark = $state(untrack(() => site.theme?.mode === 'dark'));
  let at = $state(0);
  const theme = $derived(draft.theme!);
  const pack = $derived(opened.pack?.manifest);
  const mode = $derived(theme.mode ?? 'light');
  const two = $derived(versions(theme).length > 1);
  const editsDark = $derived(dark && mode !== 'light');
  const now = $derived(editsDark ? (theme.dark ?? darkColors(theme)) : theme);
  const own = $derived(Object.keys(pack?.settings ?? {}).length > 0);
  /** The colors that the theme itself starts with, on the side that is open. */
  const usual = $derived(pack && (editsDark ? pack.colors.dark : pack.colors));
  const same = $derived(!!usual && (['accent', 'paper', 'ink'] as const).every((k) => colorsFrom(usual)[k].toLowerCase() === now[k].toLowerCase()));
  const change = (patch: Partial<Theme>) => (draft = { ...draft, theme: { ...theme, ...patch } });
  const who = [
    ['light', 'Always light', 'The same for everybody'],
    ['dark', 'Always dark', 'The same for everybody'],
    ['device', 'Follow the visitor’s device', 'Dark for people who use dark mode'],
    ['switch', 'Follow, with a switch in the header', 'Visitors can change it themselves']
  ] as const;
  const names = { accent: ['Main', 'Buttons and links'], paper: ['Paper', 'Behind everything'], ink: ['Text', 'Headings and words'] } as const;
  const word = (s: string) => s[0].toUpperCase() + s.slice(1);
  function paint(key: 'accent' | 'paper' | 'ink', color: string) {
    const { accent, paper, ink } = now;
    change(editsDark ? { dark: { accent, paper, ink, [key]: color } } : { [key]: color });
  }
  function look(next: 'light' | NonNullable<Theme['mode']>) {
    change({ mode: next === 'light' ? undefined : next });
    if (next === 'light' || next === 'dark') dark = next === 'dark';
  }
  const buttons = (patch: Theme['buttons']) => change({ buttons: { ...theme.buttons, ...patch } });
  const sides = [['light', 'Light'], ['dark', 'Dark']] as const;
</script>

<ThemeStage title="Theme settings" site={draft} {at} {dark} onclose={close}>
  {#snippet bar()}
    {#if site.pages.length > 1}<select class="min-h-11 max-w-50 rounded-pill" aria-label="Page" value={at} onchange={(e) => (at = +e.currentTarget.value)}>
        {#each site.pages as p, i (p.id)}<option value={i}>{p.name}</option>{/each}
      </select>{/if}
    {#if two}<div class="w-37"><Segments label="Version" options={sides} value={dark ? 'dark' : 'light'} choose={(v) => (dark = v === 'dark')} /></div>{/if}
  {/snippet}
  {#snippet before()}
    <aside class="flex w-93 flex-none flex-col border-r border-line-soft bg-panel max-lg:w-full max-lg:border-r-0 max-lg:border-b" aria-label="Settings">
      <div class="flex min-h-0 flex-1 flex-col gap-5 overflow-auto p-5 max-lg:p-4">
        <Segments
          label="Part"
          options={[['colors', 'Colors'], ['buttons', 'Buttons'], ...(own ? [['theme', pack!.name] as const] : [])]}
          value={part}
          choose={(v) => (part = v)}
        />
        {#if part === 'colors'}
          <fieldset class="m-0 flex min-w-0 flex-col gap-3 border-0 p-0">
            <legend class="mb-3 p-0 text-md font-semibold">What visitors see</legend>
            {#each who as [key, title, help] (key)}<label class="m-0 flex gap-3 text-md">
                <input class="mt-0.5 size-5 flex-none" type="radio" name="{uid}-who" checked={mode === key} onchange={() => look(key)} />
                <span>{title}<span class="block text-sm text-muted">{help}</span></span>
              </label>{/each}
          </fieldset>
          <div class="flex flex-col gap-3.5 border-t border-line-soft pt-5" role="group" aria-label={editsDark ? 'Dark colors' : 'Light colors'}>
            <div class="flex items-center justify-between gap-3">
              <b class="text-md font-semibold">Colors</b>
              {#if mode !== 'light'}<div class="w-37"><Segments label="Colors for" options={sides} value={dark ? 'dark' : 'light'} choose={(v) => (dark = v === 'dark')} /></div>{/if}
            </div>
            {#each ['accent', 'paper', 'ink'] as const as key (key)}<label class="m-0 flex items-center gap-3 text-md">
                <input class="size-11 min-h-11 flex-none cursor-pointer rounded-md p-1" type="color" value={now[key]} onchange={(e) => paint(key, e.currentTarget.value)} />
                <span>{names[key][0]}<span class="block text-sm text-muted">{names[key][1]}</span></span>
                <span class="ml-auto text-sm text-muted">{now[key]}</span>
              </label>{/each}
            {#if contrast(now.paper, now.ink) < 4.5}<Alert tone="warn" flush>These words are hard to read. Choose a text color that differs more from the paper.</Alert>{/if}
            {#if editsDark}<p class="m-0 text-sm text-muted">
                {theme.dark ? (same ? 'These colors come with ' + pack!.name + '.' : 'These are your own dark colors.') : 'Made from your light colors. They follow when you change those, until you choose one here.'}
              </p>{/if}
            {#if usual && !same}<Button size="sm" onclick={() => change(editsDark ? { dark: colorsFrom(usual) } : colorsFrom(usual))}>Use the colors of {pack!.name}</Button>{/if}
            {#if editsDark && theme.dark}<Button size="sm" onclick={() => change({ dark: undefined })}>Make them from the light colors</Button>{/if}
          </div>
        {:else if part === 'buttons'}
          <div class="flex flex-col gap-1.5">
            <b class="text-md font-semibold">Style</b>
            <Segments label="Style" options={[['', 'As in the theme'], ...buttonStyles.map((s) => [s, word(s)] as const)]} value={theme.buttons?.style ?? ''} choose={(v) => buttons({ style: v || undefined })} />
          </div>
          <div class="flex flex-col gap-1.5">
            <b class="text-md font-semibold">Shape</b>
            <Segments label="Shape" options={[['', 'As in the theme'], ...(Object.keys(buttonShapes) as (keyof typeof buttonShapes)[]).map((s) => [s, word(s)] as const)]} value={theme.buttons?.shape ?? ''} choose={(v) => buttons({ shape: v || undefined })} />
          </div>
          <p class="m-0 text-sm text-muted">For the buttons of all pages.{pack ? ' Sections that ' + pack.name + ' draws follow this as far as the theme allows.' : ''}</p>
        {:else if pack}
          <FieldList
            fields={pack.settings}
            values={valuesFor({ fields: pack.settings }, draft.package?.settings)}
            set={(key, value) => (draft = { ...draft, package: { ...draft.package!, settings: { ...draft.package!.settings, [key]: value } } })}
          />
          <p class="m-0 text-sm text-muted">These settings come with the theme and count for all pages.</p>
        {/if}
      </div>
      <div class="flex flex-none flex-col gap-3 border-t border-line-soft bg-panel p-5 max-lg:fixed max-lg:inset-x-0 max-lg:bottom-0 max-lg:z-1 max-lg:px-4 max-lg:py-3">
        <p class="m-0 text-sm text-muted">Nothing changes until you use it.</p>
        <div class="flex flex-wrap justify-end gap-2">
          <Button variant="link" onclick={close}>Cancel</Button>
          <Button variant="primary" onclick={() => use(JSON.parse(JSON.stringify(draft)))}>Use in my draft</Button>
        </div>
      </div>
    </aside>
  {/snippet}
</ThemeStage>
