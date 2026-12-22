<script lang="ts">
  import type { Theme } from './catalog';
  import type { Grid } from './grid';
  import type { Block } from './site';
  import { band, palette, spaces, tones, type Band, type Tone } from './look';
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
<small>The full-width area behind the selected column.</small>
<div class="swatches" role="group" aria-label="Section background">
  {#each tones as tone (tone)}
    {@const look = palette(theme, { tone, color: grid.band?.color ?? theme.accent })}
    <button aria-pressed={!style.image && style.tone === tone} onclick={() => paint(tone)}>
      <span aria-hidden="true" style:background={look.bg} style:color={look.text}>Aa</span>{names[tone]}
    </button>
  {/each}
</div>
{#if style.tone === 'custom' && !style.image}
  <label>
    Section color<input
      type="color"
      value={style.color ?? theme.accent}
      onchange={(e) => patch({ color: e.currentTarget.value })}
    />
  </label>
{/if}
{#if !style.image}
  <label class="check">
    <input
      type="checkbox"
      checked={!!style.to}
      onchange={(e) => patch({ to: e.currentTarget.checked ? theme.ink : undefined })}
    />Gradient
  </label>
  {#if style.to}<label>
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
  <label>
    Image shade · {style.shade ?? 55}%<input
      type="range"
      min="55"
      max="95"
      value={style.shade ?? 55}
      onchange={(e) => patch({ shade: Number(e.currentTarget.value) })}
    />
  </label>
{/if}
<label>
  Section spacing<select
    value={style.space}
    onchange={(e) => patch({ space: e.currentTarget.value as Band['space'] })}
  >
    {#each spaces as space (space)}<option value={space}>{gaps[space]}</option>{/each}
  </select>
</label>
<label class="check">
  <input
    type="checkbox"
    checked={!!style.full}
    onchange={(e) => patch({ full: e.currentTarget.checked || undefined })}
  />Content touches both page edges
</label>
<label class="check">
  <input
    type="checkbox"
    checked={!!style.tall}
    onchange={(e) => patch({ tall: e.currentTarget.checked || undefined })}
  />Fill the screen height
</label>
{#if grid.band}<button onclick={() => save()}>Reset section style</button>{/if}

<style>
  .swatches {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 6px;
    margin: 10px 0;
  }
  .swatches button {
    display: grid;
    gap: 4px;
    justify-items: center;
    padding: 5px 2px;
    font-size: 12px;
    border-radius: var(--radius-2);
  }
  .swatches button[aria-pressed='true'] {
    outline: 2px solid var(--accent);
  }
  .swatches span {
    display: grid;
    place-items: center;
    width: 100%;
    height: 32px;
    border: 1px solid var(--border);
    border-radius: var(--radius-1);
    font-weight: 600;
  }
  small,
  label {
    display: block;
    margin: 8px 0;
  }
  .check {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .check input {
    width: auto;
    margin: 0;
  }
</style>
