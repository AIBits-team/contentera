<script lang="ts">
  import { repaint, themes } from './visual';
  import { defaults, fonts, grows, ranges, contrast, type Theme } from './catalog';
  let {
    value,
    save,
    typefaces = true,
    palettes = true,
    own
  }: {
    value?: Theme;
    save: (v?: Theme) => void;
    /** Off where the Fonts panel is next to this one */
    typefaces?: boolean;
    /** Off where the gallery of themes has them. */
    palettes?: boolean;
    /** The colors of the theme that the website uses. */
    own?: { name: string; reset: () => void };
  } = $props();
  const t: Theme = $derived(value ?? defaults);
  const labels = {
    scale: 'Type scale (%)',
    space: 'Spacing',
    radius: 'Corner radius',
    width: 'Content width',
    shadow: 'Shadow'
  };
  const keys = Object.keys(ranges) as (keyof typeof ranges)[];
  const colors = ['accent', 'paper', 'ink'] as const;
</script>

<h3>Site theme</h3>
<p class="text-sm">Applies to all pages.</p>
{#if palettes}{#each Object.entries(themes) as [name, preset] (name)}<button
    style:background={preset.paper}
    style:color={preset.ink}
    style:border-color={preset.accent}
    onclick={() => save(repaint(value, preset))}
  >
    {name}
  </button>{/each}{/if}
{#each colors as key (key)}
  <label class="mx-0 my-4 block">
    {{ accent: 'Accent', paper: 'Background', ink: 'Text' }[key]}<input class="mt-1.5 block h-9 w-full"
      type="color"
      value={t[key]}
      onchange={(e) => save({ ...t, [key]: e.currentTarget.value })}
    />
  </label>
{/each}
{#if contrast(t.paper, t.ink) < 4.5}<p class="text-sm" role="alert">
    Low contrast. Choose more distinct text and background colors.
  </p>{/if}
{#if typefaces}<label class="mx-0 my-4 block">
  Heading font<select class="mt-1.5 block w-full" value={t.font} onchange={(e) => save({ ...t, font: e.currentTarget.value })}>
    {#each fonts as font (font)}<option>{font}</option>{/each}
  </select>
</label>{/if}
{#if typefaces && value?.look}<label class="mx-0 my-4 block">
    Body font<select class="mt-1.5 block w-full"
      value={t.body ?? 'system-ui'}
      onchange={(e) => save({ ...t, body: e.currentTarget.value })}
    >
      {#each fonts as font (font)}<option>{font}</option>{/each}
    </select>
  </label>{/if}
{#if value?.look}<label class="mx-0 my-4 block">
    Page width<select class="mt-1.5 block w-full"
      value={grows(t) ? 'grow' : 'fixed'}
      onchange={(e) => save({ ...t, grow: e.currentTarget.value === 'grow' })}
    >
      <option value="grow">Grows with the screen</option>
      <option value="fixed">Fixed at the content width</option>
    </select>
  </label>{/if}
{#each keys as key (key)}
  <label class="mx-0 my-4 block">
    {labels[key]} · {t[key]}<input class="mt-1.5 block w-full"
      type="range"
      min={ranges[key][0]}
      max={ranges[key][1]}
      value={t[key]}
      onchange={(e) => save({ ...t, [key]: Number(e.currentTarget.value) })}
    />
  </label>
{/each}
{#if own}<button onclick={own.reset}>Use the colors of {own.name}</button>
{:else}<button onclick={() => save(value?.look || value?.fonts ? { ...repaint(value, defaults), text: undefined } : undefined)}>Reset site theme</button>{/if}
