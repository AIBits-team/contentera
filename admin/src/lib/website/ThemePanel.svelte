<script lang="ts">
  import { themes } from './visual';
  import { defaults, fonts, ranges, contrast, type Theme } from './catalog';
  let { value, save }: { value?: Theme; save: (v?: Theme) => void } = $props();
  const t = $derived(value ?? defaults);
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
<p>Applies to all pages.</p>
{#each Object.entries(themes) as [name, preset] (name)}<button
    style:background={preset.paper}
    style:color={preset.ink}
    style:border-color={preset.accent}
    onclick={() => save({ ...preset })}
  >
    {name}
  </button>{/each}
{#each colors as key (key)}
  <label>
    {{ accent: 'Accent', paper: 'Background', ink: 'Text' }[key]}<input
      type="color"
      value={t[key]}
      onchange={(e) => save({ ...t, [key]: e.currentTarget.value })}
    />
  </label>
{/each}
{#if contrast(t.paper, t.ink) < 4.5}<p role="alert">
    Low contrast. Choose more distinct text and background colors.
  </p>{/if}
<label>
  Heading font<select value={t.font} onchange={(e) => save({ ...t, font: e.currentTarget.value })}>
    {#each fonts as font (font)}<option>{font}</option>{/each}
  </select>
</label>
{#each keys as key (key)}
  <label>
    {labels[key]} · {t[key]}<input
      type="range"
      min={ranges[key][0]}
      max={ranges[key][1]}
      value={t[key]}
      onchange={(e) => save({ ...t, [key]: Number(e.currentTarget.value) })}
    />
  </label>
{/each}
<button onclick={() => save()}>Reset site theme</button>

<style>
  label {
    display: block;
    margin: 16px 0;
  }
  input,
  select {
    display: block;
    width: 100%;
    margin-top: 6px;
  }
  input[type='color'] {
    height: 36px;
  }
  p {
    font-size: 13px;
  }
</style>
