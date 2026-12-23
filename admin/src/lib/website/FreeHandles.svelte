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
</script>

<!-- FreeTools.svelte listens on the row and reads data-edge. -->
{#each edges as edge (edge)}
  <button
    class={'edge ' + edge}
    tabindex="-1"
    data-edge={edge}
    aria-label={'Resize from the ' + names[edge]}
    title="Drag to resize. Hold Alt to skip lining up."
  >
    <i></i>
  </button>
{/each}

<style>
  .edge.edge {
    position: absolute;
    z-index: 6;
    display: grid;
    place-items: center;
    width: 28px;
    height: 28px;
    min-height: 0;
    padding: 0;
    border: 0;
    background: none;
    touch-action: none;
    translate: -50% -50%;
    zoom: var(--inverse, 1);
    left: 50%;
    top: 50%;
  }
  i {
    box-sizing: border-box;
    width: 12px;
    height: 12px;
    border: 2px solid var(--editor-accent);
    border-radius: 8px;
    background: white;
  }
  .edge.w,
  .edge.nw,
  .edge.sw {
    left: 0;
  }
  .edge.e,
  .edge.ne,
  .edge.se {
    left: 100%;
  }
  .edge.n,
  .edge.nw,
  .edge.ne {
    top: 0;
  }
  .edge.s,
  .edge.sw,
  .edge.se {
    top: 100%;
  }
  .w,
  .e {
    cursor: ew-resize;
  }
  .n,
  .s {
    cursor: ns-resize;
  }
  .nw,
  .se {
    cursor: nwse-resize;
  }
  .ne,
  .sw {
    cursor: nesw-resize;
  }
  .w i,
  .e i {
    width: 9px;
    height: 26px;
  }
  .n i,
  .s i {
    width: 26px;
    height: 9px;
  }
</style>
