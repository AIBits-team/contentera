<script lang="ts">
  import type { Edge, Shape } from './free';
  let { shape, button }: { shape: Shape; button: boolean } = $props();
  const names: Record<Edge, string> = {
    w: 'left side',
    e: 'right side',
    n: 'top',
    s: 'bottom',
    nw: 'top left corner',
    ne: 'top right corner',
    sw: 'bottom left corner',
    se: 'bottom right corner'
  };
  const edges = $derived(
    (Object.keys(names) as Edge[]).filter((e) =>
      shape === 'fill' ? true : (shape === 'flow' || button) && (e === 'w' || e === 'e')
    )
  );
  const PLACE: Record<Edge, string> = {
    w: 'left-0 top-1/2 cursor-ew-resize',
    e: 'left-full top-1/2 cursor-ew-resize',
    n: 'left-1/2 top-0 cursor-ns-resize',
    s: 'left-1/2 top-full cursor-ns-resize',
    nw: 'left-0 top-0 cursor-nwse-resize',
    ne: 'left-full top-0 cursor-nesw-resize',
    sw: 'left-0 top-full cursor-nesw-resize',
    se: 'left-full top-full cursor-nwse-resize'
  };
  const size = (e: Edge) => (e.length > 1 ? 'size-3' : 'we'.includes(e) ? 'h-6.5 w-2.25' : 'h-2.25 w-6.5');
</script>

<!-- FreeTools.svelte listens on the row and reads data-edge. -->
{#each edges as edge (edge)}
  <button
    class={[
      'absolute z-6 grid size-7 min-h-0 [translate:-50%_-50%] touch-none place-items-center border-0 bg-transparent p-0 [zoom:var(--inverse,1)]',
      PLACE[edge]
    ]}
    tabindex="-1"
    data-edge={edge}
    aria-label={'Resize from the ' + names[edge]}
    title="Drag to resize. Hold Alt to skip lining up."
  >
    <i class={['box-border rounded-sm border-2 border-accent bg-white', size(edge)]}></i>
  </button>
{/each}
