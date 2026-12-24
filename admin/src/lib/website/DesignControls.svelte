<script lang="ts">
  import { legacy } from './catalog';
  import { available, type SiteFont } from './fontset';
  import type { Block } from './site';
  import type { Appearance } from './responsive';
  import type { Face } from './typography';
  let {
    inline = false,
    own,
    block,
    value,
    save,
    change
  }: {
    inline?: boolean;
    /** Fonts that the owner added to this website */
    own?: SiteFont[];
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

{#if !inline}<label class="mx-0 my-2.5 block">
    Width · {value.width ?? 100}%<input class="box-border w-full"
      type="range"
      min="10"
      max="100"
      value={value.width ?? 100}
      onchange={(e) => save({ width: +e.currentTarget.value })}
    />
  </label>
  <label class="mx-0 my-2.5 block"><input type="checkbox" bind:checked={linked} /> Link padding</label>
  <div class="grid grid-cols-2 gap-1.5">
    {#each ['Top', 'Right', 'Bottom', 'Left'] as side, i (side)}<label class="mx-0 my-0.5 block text-xs">
        {side}<input class="box-border w-full"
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
  <div class="flex flex-wrap gap-1">
    <select class="w-auto min-w-9 flex-[1_1_44%] p-1.25" aria-label="Format field" bind:value={field}>
      <option value="heading">Heading</option>{#if block.kind !== 'Heading'}<option value="text">
          Body
        </option>{/if}
    </select>
    <select class="w-auto min-w-9 flex-[1_1_44%] p-1.25"
      aria-label="Typeface"
      value={face.font ?? ''}
      onchange={(e) => format({ font: e.currentTarget.value || undefined })}
    >
      <option value="">Theme</option>{#each available(own) as f (f)}<option>{f}</option>{/each}
    </select>
    {#each ['bold', 'italic', 'underline'] as key, i (key)}<button class="w-auto min-w-9 flex-1 p-1.25 aria-pressed:bg-accent aria-pressed:text-white"
        aria-label={key}
        aria-pressed={!!face[key as keyof Face]}
        onclick={() => format({ [key]: !face[key as keyof Face] })}
      >
        {['𝐁', '𝐼', 'U̲'][i]}
      </button>{/each}
    <input class="box-border w-full flex-1"
      type="color"
      aria-label="Field color"
      value={face.color ?? '#19372e'}
      onchange={(e) => format({ color: e.currentTarget.value })}
    />
    {#if field === 'text'}<button class="w-auto min-w-9 flex-1 p-1.25" onclick={list}>• List</button>{/if}
  </div>
  <label class="mx-0 my-2.5 block">
    Link<input class="box-border w-full"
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
