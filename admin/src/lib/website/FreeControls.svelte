<script lang="ts">
  import type { Free, Screen } from './free';
  let {
    free,
    gap,
    device,
    element,
    snap = $bindable(),
    columns = $bindable(),
    width,
    size,
    place,
    overlap,
    space,
    tidy,
    automatic
  }: {
    free: Free;
    gap: number;
    device: Screen;
    /** The selected element, if there is one. */
    element?: { index: number; name: string; words: boolean; hugs: boolean; size?: number };
    snap: boolean;
    columns: boolean;
    width: (percent: number) => void;
    size: (px: number) => void;
    /** 0 is left, 1 is right. */
    place: (at: number) => void;
    overlap: () => void;
    space: (px: number) => void;
    tidy: () => void;
    automatic: () => void;
  } = $props();
  const own = $derived(device !== 'Desktop' && !!free[device]);
  const rect = $derived(element && (free[device] ?? free.Desktop)[element.index]);
  const over = $derived(!!element && !!free.Desktop[element.index]?.over);
  const wide = $derived(rect ? Math.round(rect.w / 100) : 100);
</script>

{#snippet slider(name: string, unit: string, value: number | undefined, min: number, max: number, set: (n: number) => void, step = 1)}
  <label class="grid gap-1 text-sm">
    <span class="flex justify-between"><span>{name}</span><span>{value === undefined ? 'Automatic' : value + unit}</span></span>
    <input class="w-full" type="range" {min} {max} {step} value={value ?? 28} onchange={(e) => set(+e.currentTarget.value)} />
  </label>
{/snippet}
<div class="grid gap-4">
  {#if device !== 'Desktop'}
    <div class="grid justify-items-start gap-2">
      <strong>{own ? 'Your own arrangement for ' + device.toLowerCase() : 'Automatic on ' + device.toLowerCase()}</strong>
      <small class="block text-xs text-muted">
        {own
          ? 'Changes here stay on this screen size. Desktop keeps its arrangement.'
          : device === 'Phone'
            ? 'Elements stand one below the other, in the order of the layers. Move or resize one to arrange this screen yourself.'
            : 'The same arrangement as Desktop, only smaller. Move or resize an element to arrange this screen yourself.'}
      </small>
      {#if own}<button class="text-sm" onclick={automatic}>Back to automatic</button>{/if}
    </div>
  {/if}
  {#if element && rect}
    <strong>{element.name}</strong>
    {#if !element.hugs}{@render slider('Width', '%', wide, 10, 100, width)}{/if}
    {#if element.words}{@render slider('Text size', ' px', element.size, 12, 112, size)}{/if}
    <div class="grid gap-1.5" role="group" aria-label="Place in the row">
      <span class="text-sm">Place in the row</span>
      <div class="flex gap-1.5">
        {#each ['Left', 'Center', 'Right'] as name, i (name)}<button class="flex-1 text-sm" onclick={() => place(i / 2)}>
            {name}
          </button>{/each}
      </div>
    </div>
    <label class="flex items-center justify-between gap-3">
      Can overlap others<input type="checkbox" checked={over} onchange={overlap} />
    </label>
    <small class="block text-xs text-muted">
      {over
        ? 'It sits on top and stays attached to what is under it, on every screen.'
        : 'Other elements move out of its way. The arrow keys move it too, and with Shift they resize it.'}
    </small>
    <hr class="m-0 w-full border-x-0 border-t border-b-0 border-t-line" />
  {/if}
  <strong>Freeform row</strong>
  {@render slider('Space between elements', ' px', gap, 0, 64, space, 4)}
  <label class="flex items-center justify-between gap-3">
    Line up with others<input type="checkbox" bind:checked={snap} />
  </label>
  <small class="block text-xs text-muted">Elements catch on nearby edges and centers while you drag. Hold Alt to move freely.</small>
  <label class="flex items-center justify-between gap-3">
    Show column guides<input type="checkbox" bind:checked={columns} />
  </label>
  <div class="grid justify-items-start gap-2">
    <button class="text-sm" disabled={!free.Desktop.length} onclick={tidy}>Tidy up</button>
    <small class="block text-xs text-muted">Closes empty gaps between elements.</small>
  </div>
</div>
