<script lang="ts">
  import type { Theme } from './catalog';
  import type { Grid } from './grid';
  import type { Block } from './site';
  import { background, band, palette, spaces, tones, type Band, type Tone } from './look';
  let {
    grid,
    blocks,
    theme,
    save,
    image
  }: {
    grid: Grid;
    blocks: Block[];
    theme: Theme;
    save: (value?: Band) => void;
    image: () => void;
  } = $props();
  const style = $derived(band(grid, blocks));
  const names: Record<Tone, string> = {
    paper: 'Page',
    surface: 'Soft',
    accent: 'Accent',
    ink: 'Dark',
    custom: 'Custom'
  };
  const gaps = { none: 'None', small: 'Small', medium: 'Medium', large: 'Large' };
  function patch(delta: Band) {
    save({ ...grid.band, ...delta });
  }
  // Choosing a color replaces a picture or gradient that would cover it.
  function paint(tone: Tone) {
    const rest = { ...grid.band, tone };
    delete rest.image;
    delete rest.shade;
    delete rest.to;
    save(tone === 'custom' ? { ...rest, color: rest.color ?? theme.accent } : rest);
  }
</script>

<strong>Section</strong>
<small class="my-2 block">The full-width area behind the selected column.</small>
<div class="my-2.5 grid grid-cols-3 gap-1.5" role="group" aria-label="Section background">
  {#each tones as tone (tone)}
    {@const look = palette(theme, { tone, color: grid.band?.color ?? theme.accent })}
    <button class="grid justify-items-center gap-1 rounded-md px-0.5 py-1.25 text-xs aria-pressed:outline-2 aria-pressed:outline-accent" aria-pressed={!style.image && style.tone === tone} onclick={() => paint(tone)}>
      <span class="grid h-8 w-full place-items-center rounded-sm border border-line font-semibold" aria-hidden="true" style:background={background(look.grounds)} style:color={look.text}>Aa</span>{names[tone]}
    </button>
  {/each}
</div>
{#if style.tone === 'custom' && !style.image}
  <label class="mx-0 my-2 block">
    Section color<input
      type="color"
      value={style.color ?? theme.accent}
      onchange={(e) => patch({ color: e.currentTarget.value })}
    />
  </label>
{/if}
{#if !style.image}
  <label class="mx-0 my-2 flex items-center gap-2">
    <input class="m-0 w-auto"
      type="checkbox"
      checked={!!style.to}
      onchange={(e) => patch({ to: e.currentTarget.checked ? theme.ink : undefined })}
    />Gradient
  </label>
  {#if style.to}<label class="mx-0 my-2 block">
      Gradient end<input
        type="color"
        value={style.to}
        onchange={(e) => patch({ to: e.currentTarget.value })}
      />
    </label>{/if}
{/if}
<button onclick={image}>{style.image ? 'Change background image' : 'Choose background image'}</button>
{#if style.image}
  <button onclick={() => patch({ image: undefined, shade: undefined })}>Remove background image</button>
  <label class="mx-0 my-2 block">
    Image shade · {style.shade ?? 55}%<input
      type="range"
      min="55"
      max="95"
      value={style.shade ?? 55}
      onchange={(e) => patch({ shade: Number(e.currentTarget.value) })}
    />
  </label>
{/if}
<label class="mx-0 my-2 block">
  Section spacing<select
    value={style.space}
    onchange={(e) => patch({ space: e.currentTarget.value as Band['space'] })}
  >
    {#each spaces as space (space)}<option value={space}>{gaps[space]}</option>{/each}
  </select>
</label>
<label class="mx-0 my-2 flex items-center gap-2">
  <input class="m-0 w-auto"
    type="checkbox"
    checked={!!style.full}
    onchange={(e) => patch({ full: e.currentTarget.checked || undefined })}
  />Content touches both page edges
</label>
<label class="mx-0 my-2 flex items-center gap-2">
  <input class="m-0 w-auto"
    type="checkbox"
    checked={!!style.tall}
    onchange={(e) => patch({ tall: e.currentTarget.checked || undefined })}
  />Fill the screen height
</label>
{#if grid.band}<button onclick={() => save()}>Reset section style</button>{/if}
