<script lang="ts">
  import { fonts, legacy } from './catalog';
  import type { Block } from './site';
  import type { Appearance } from './responsive';
  import type { Face } from './typography';
  let {
    inline = false,
    block,
    value,
    save,
    change
  }: {
    inline?: boolean;
    block: Block;
    value: Appearance;
    save: (a: Appearance) => void;
    change: (b: Block) => void;
  } = $props();
  let linked = $state(true),
    field = $state<'heading' | 'text'>('heading');
  const face = $derived(block.typography?.[field] ?? {});
  function format(patch: Face) {
    change({ ...block, typography: { ...block.typography, [field]: { ...face, ...patch } } });
  }
  function pad(i: number, n: number) {
    const padding = value.padding?.slice() ?? [0, 0, 0, 0];
    padding[i] = n;
    save({ padding: linked ? Array(4).fill(n) : padding });
  }
  function list() {
    const lines = block.text.split('\n');
    const remove = lines.every((s) => s.startsWith('• '));
    change({ ...block, text: lines.map((s) => (remove ? s.slice(2) : '• ' + s)).join('\n') });
  }
</script>

{#if !inline}<label>
    Width · {value.width ?? 100}%<input
      type="range"
      min="10"
      max="100"
      value={value.width ?? 100}
      onchange={(e) => save({ width: +e.currentTarget.value })}
    />
  </label>
  <label><input type="checkbox" bind:checked={linked} /> Link padding</label>
  <div class="pads">
    {#each ['Top', 'Right', 'Bottom', 'Left'] as side, i (side)}<label>
        {side}<input
          type="number"
          min="0"
          max="160"
          placeholder="Auto"
          value={value.padding?.[i] ?? ''}
          onchange={(e) => pad(i, +e.currentTarget.value)}
        />
      </label>{/each}
  </div>
  <small>Drag purple handles to resize. Hold Alt to skip snapping.</small>{/if}
{#if legacy.includes(block.kind) && !['Image', 'Button'].includes(block.kind)}
  <h4>Text · all devices</h4>
  <div class="line">
    <select aria-label="Format field" bind:value={field}>
      <option value="heading">Heading</option>{#if block.kind !== 'Heading'}<option value="text">
          Body
        </option>{/if}
    </select>
    <select
      aria-label="Typeface"
      value={face.font ?? ''}
      onchange={(e) => format({ font: e.currentTarget.value || undefined })}
    >
      <option value="">Theme</option>{#each fonts as f (f)}<option>{f}</option>{/each}
    </select>
    {#each ['bold', 'italic', 'underline'] as key, i (key)}<button
        aria-label={key}
        aria-pressed={!!face[key as keyof Face]}
        onclick={() => format({ [key]: !face[key as keyof Face] })}
      >
        {['𝐁', '𝐼', 'U̲'][i]}
      </button>{/each}
    <input
      type="color"
      aria-label="Field color"
      value={face.color ?? '#19372e'}
      onchange={(e) => format({ color: e.currentTarget.value })}
    />
    {#if field === 'text'}<button onclick={list}>• List</button>{/if}
  </div>
  <label>
    Link<input
      type="url"
      placeholder="https://"
      value={face.href ?? ''}
      onchange={(e) => format({ href: e.currentTarget.value || undefined })}
    />
  </label>
  <button onclick={() => change({ ...block, typography: { ...block.typography, [field]: undefined } })}>
    Clear formatting
  </button>
{/if}

<style>
  label {
    display: block;
    margin: 10px 0;
  }
  .pads {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 6px;
  }
  .pads label {
    margin: 2px 0;
    font-size: 12px;
  }
  input:not([type='checkbox']) {
    width: 100%;
    box-sizing: border-box;
  }
  .line {
    display: flex;
    flex-wrap: wrap;
    gap: 4px;
  }
  .line > * {
    flex: 1;
    width: auto;
    min-width: 36px;
    padding: 5px;
  }
  .line select {
    flex-basis: 44%;
  }
  .line button[aria-pressed='true'] {
    background: var(--accent);
    color: white;
  }
</style>
