<!-- Fonts of the whole website: ready pairs, one style for each kind of text, and the fonts the owner added. -->
<script lang="ts">
  import Icon from '../components/Icon.svelte';
  import Button from '../components/kit/Button.svelte';
  import Dialog from '../components/kit/Dialog.svelte';
  import Field from '../components/kit/Field.svelte';
  import { defaults, type Theme } from './catalog';
  import AddFont from './AddFont.svelte';
  import {
    available,
    fonts,
    fontStack,
    inUse,
    maxFonts,
    replaceFont,
    resolved,
    styleRanges,
    textStyles,
    weightNames,
    weightsOf,
    type SiteFont,
    type StyleName,
    type TextStyle
  } from './fontset';
  import type { Site } from './site';
  import { fromTheme } from './themes';

  let { site, change }: { site: Site; change: (edit: (s: Site) => void) => void } = $props();
  const pairs = [
    ['Playfair Display', 'Plus Jakarta Sans'],
    ['Lexend', 'Inter'],
    ['Lora', 'Montserrat']
  ];
  const names = Object.keys(textStyles) as StyleName[];
  const theme: Theme = $derived(site.theme ?? defaults);
  const own = $derived(theme.fonts ?? []);
  let editing = $state<StyleName | ''>('');
  let adding = $state(false);
  let removing = $state<SiteFont | null>(null);
  let instead = $state('');

  function edit(patch: (t: Theme) => void) {
    change((s) => {
      s.theme ??= { ...defaults };
      patch(s.theme);
    });
  }
  function pair(heading: string, body: string) {
    edit((t) => {
      t.font = heading;
      t.body = body;
      for (const style of Object.values(t.text ?? {})) {
        delete style.font;
        delete style.weight;
      }
    });
  }
  function restyle(key: StyleName, patch: TextStyle) {
    edit((t) => (t.text = { ...t.text, [key]: { ...t.text?.[key], ...patch } }));
  }
  function setFont(key: StyleName, name: string) {
    edit((t) => {
      const style = { ...t.text?.[key] };
      if (key === 'heading') t.font = name;
      else if (key === 'body') t.body = name;
      else style.font = name;
      // The browser would fake a thickness that the new font does not have.
      if (style.weight && !weightsOf(name, t.fonts).includes(style.weight)) delete style.weight;
      t.text = { ...t.text, [key]: style };
    });
  }
  /** What people type is kept within the limits, so a slip never undoes the edit. */
  function number(key: StyleName, field: 'size' | 'phone' | 'line' | 'spacing', input: HTMLInputElement, factor = 1) {
    const [min, max] = styleRanges[field];
    const value = Math.round(Number(input.value) * factor);
    if (input.value === '' || !Number.isFinite(value)) return;
    const kept = Math.min(max, Math.max(min, value));
    input.value = String(kept / factor);
    const now = resolved(theme, key);
    // Both sizes are saved together. One alone would leave the other to a guess.
    restyle(key, field === 'size' || field === 'phone' ? { size: now.size, phone: now.phone, [field]: kept } : { [field]: kept });
  }
  function reset(key: StyleName) {
    edit((t) => {
      const text = { ...t.text };
      delete text[key];
      t.text = text;
    });
  }
  function add(font: SiteFont) {
    edit((t) => (t.fonts = [...(t.fonts ?? []).filter((f) => f.name !== font.name), font]));
  }
  function remove() {
    const { name } = removing!;
    change((s) => replaceFont(s, name, instead));
    removing = null;
  }
  const thicknesses = (f: SiteFont) => {
    const n = weightsOf(f.name, own).length;
    return n === 1 ? '1 thickness' : n + ' thicknesses';
  };
  const row = 'flex w-full items-center gap-3 border-0 border-b border-line-soft bg-transparent px-0 py-2.5 text-left rounded-none';
  const heading = 'mt-5 mb-1 text-md font-semibold';
</script>

{#if editing}
  {@const key = editing}
  {@const now = resolved(theme, key)}
  <button class="link -ml-3 mb-1 inline-flex items-center gap-1" onclick={() => (editing = '')}>
    <Icon name="chevron-left" size={16} />All fonts
  </button>
  <h3 class="m-0">{textStyles[key]}</h3>
  <p class="mt-1 mb-3 text-sm text-muted">A change here updates every {textStyles[key].toLowerCase()} on the website.</p>
  <div
    class="mb-4 overflow-hidden rounded-md bg-line-soft p-4 text-[26px] leading-[1.3]"
    style:font-family={fontStack(now.font, true, own)}
    style:font-weight={now.weight}
    style:letter-spacing={now.spacing / 1000 + 'em'}
  >
    Phố cổ Hà Nội
  </div>
  <div class="grid gap-4">
    <Field label="Font">
      {#snippet control(a)}<select {...a} class="w-full" value={now.font} onchange={(e) => setFont(key, e.currentTarget.value)}>
          {#each available(own) as name (name)}<option>{name}</option>{/each}
        </select>{/snippet}
    </Field>
    <Field label="Thickness">
      {#snippet control(a)}<select
          {...a}
          class="w-full"
          value={now.weight}
          onchange={(e) => restyle(key, { weight: Number(e.currentTarget.value) })}
        >
          {#each [...new Set([...weightsOf(now.font, own), now.weight])].sort((x, y) => x - y) as w (w)}<option value={w}>{weightNames[w]}</option>{/each}
        </select>{/snippet}
    </Field>
    <div class="grid grid-cols-2 gap-3">
      <Field label="Size, desktop">
        {#snippet control(a)}<input {...a} class="w-full" type="number" min="10" max="200" value={now.size} onchange={(e) => number(key, 'size', e.currentTarget)} />{/snippet}
      </Field>
      <Field label="Size, phone">
        {#snippet control(a)}<input {...a} class="w-full" type="number" min="10" max="120" value={now.phone} onchange={(e) => number(key, 'phone', e.currentTarget)} />{/snippet}
      </Field>
      <Field label="Line height">
        {#snippet control(a)}<input {...a} class="w-full" type="number" min="0.8" max="2.4" step="0.05" value={now.line / 100} onchange={(e) => number(key, 'line', e.currentTarget, 100)} />{/snippet}
      </Field>
      <Field label="Letter spacing">
        {#snippet control(a)}<input {...a} class="w-full" type="number" min="-0.1" max="0.3" step="0.005" value={now.spacing / 1000} onchange={(e) => number(key, 'spacing', e.currentTarget, 1000)} />{/snippet}
      </Field>
    </div>
    <Button variant="link" disabled={!theme.text?.[key]} onclick={() => reset(key)}>Use the usual settings</Button>
  </div>
{:else}
  <h3 class="m-0">Fonts</h3>
  <p class="mt-1 text-sm text-muted">For every page of this website.</p>
  {#if site.theme?.look}
    <h4 class={heading}>Ready pairs</h4>
    <div class="grid gap-2">
      {#each pairs as [first, second] (first)}<button
          class="rounded-md px-3.5 py-2 text-left font-normal aria-pressed:border-accent aria-pressed:bg-selected"
          aria-pressed={theme.font === first && theme.body === second}
          onclick={() => pair(first, second)}
        >
          <span class="block text-[20px] leading-[1.35] font-semibold" style:font-family={fontStack(first, true)}>{first}</span>
          <span class="block text-sm text-muted" style:font-family={fontStack(second, true)}>with {second}</span>
        </button>{/each}
    </div>
    <h4 class={heading}>Text styles</h4>
    {#each names as key (key)}
      {@const now = resolved(theme, key)}
      <button class={row} onclick={() => (editing = key)}>
        <span class="min-w-0 flex-1">
          <span class="block font-medium">{textStyles[key]}</span>
          <span class="block truncate text-sm font-normal text-muted">{now.font}, {weightNames[now.weight].toLowerCase()}, {now.size} px</span>
        </span>
        <span class="text-[22px] leading-none" aria-hidden="true" style:font-family={fontStack(now.font, true, own)} style:font-weight={now.weight}>Aă</span>
        <Icon name="chevron-right" size={16} />
      </button>
    {/each}
  {:else}
    <label class="mx-0 my-4 block">
      Heading font<select class="mt-1.5 block w-full" value={theme.font} onchange={(e) => setFont('heading', e.currentTarget.value)}>
        {#each available(own) as name (name)}<option>{name}</option>{/each}
      </select>
    </label>
    <p class="text-sm text-muted">Text styles are part of the new design.</p>
  {/if}
  <div class="mt-5 mb-1 flex flex-wrap items-center gap-2">
    <h4 class="m-0 flex-1 text-md font-semibold">Your fonts</h4>
    <Button size="sm" disabled={own.length >= maxFonts} onclick={() => (adding = true)}>Add font</Button>
  </div>
  {#each own as font (font.name)}<div class={row}>
      <span class="min-w-0 flex-1">
        <span class="block truncate text-body" style:font-family={fontStack(font.name, true, own)}>{font.name}</span>
        <span class="block text-sm text-muted">{thicknesses(font)}{inUse(site, font.name) ? ', in use' : ''}{fromTheme(font) ? ', from the theme' : ''}</span>
      </span>
      {#if !fromTheme(font)}<button
        class="grid size-11 flex-none place-items-center rounded-full border-0 bg-transparent p-0"
        aria-label={'Remove ' + font.name}
        onclick={() => {
          removing = font;
          instead = font.kind === 'serif' ? 'Lora' : 'Inter';
        }}
      >
        <Icon name="delete" size={18} />
      </button>{/if}
    </div>
  {:else}<p class="text-sm text-muted">Add a free font from the library, or upload your own.</p>{/each}
{/if}

{#if adding}<AddFont {own} {add} close={() => (adding = false)} />{/if}
{#if removing}
  {@const used = inUse(site, removing.name)}
  <Dialog open size="sm" title={'Remove ' + removing.name + '?'} onclose={() => (removing = null)}>
    <p class="mt-0">
      {used
        ? 'Some text on this website uses this font.'
        : 'No text on this website uses this font.'} Its files stay on your server for your other websites.
    </p>
    {#if used}<Field label="Use this font instead" hint="The live website changes when you publish again.">
        {#snippet control(a)}<select {...a} class="w-full" bind:value={instead}>
            {#each [...own.filter((f) => f !== removing).map((f) => f.name), ...fonts] as name (name)}<option>{name}</option>{/each}
          </select>{/snippet}
      </Field>{/if}
    {#snippet footer()}
      <Button variant="link" onclick={() => (removing = null)}>Cancel</Button>
      <Button variant="primary" onclick={remove}>{used ? 'Replace and remove' : 'Remove font'}</Button>
    {/snippet}
  </Dialog>
{/if}
