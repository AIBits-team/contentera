<script lang="ts">
  import Icon from '../components/Icon.svelte';
  import { tick } from 'svelte';
  let { add, templates }: { add: (widths: number[]) => void; templates: () => void } = $props();
  let open = $state(false),
    box: HTMLElement;
  const layouts: [string, number[]][] = [
    ['One column', [12]],
    ['Two columns', [6, 6]],
    ['Three columns', [4, 4, 4]],
    ['Four columns', [3, 3, 3, 3]],
    ['Narrow and wide', [4, 8]],
    ['Wide and narrow', [8, 4]]
  ];
  async function show() {
    open = true;
    await tick();
    box.querySelector('button')?.focus({ preventScroll: true });
    box.scrollIntoView({ block: 'center' });
  }

  const plainClass =
    'inline-flex min-h-11 cursor-pointer items-center justify-center gap-2 rounded-pill border border-line bg-panel px-5 py-0 font-sans text-control leading-[1.2] font-medium text-fg hover:bg-page';
</script>

<div class="add m-5 grid [zoom:var(--inverse,1)] justify-items-center gap-2.5 rounded-lg border-[1.5px] border-dashed border-line bg-panel px-4 py-6 text-center font-sans text-control leading-[1.4] font-normal text-fg [--brand:var(--color-accent)] hover:border-accent" bind:this={box}>
  {#if open}
    <strong>Choose a layout for the new row</strong>
    <div class="grid w-[min(100%,520px)] grid-cols-[repeat(auto-fit,minmax(130px,1fr))] gap-2.5">
      {#each layouts as [name, widths] (name)}<button class="grid min-h-11 cursor-pointer place-items-center justify-center gap-2.5 rounded-md border border-line bg-panel p-3 font-sans text-sm leading-[1.2] font-medium text-fg hover:border-accent hover:bg-selected"
          onclick={() => {
            open = false;
            add(widths);
          }}
        >
          <span class="flex gap-1 justify-self-stretch">{#each widths as width, i (i)}<i class="h-7.5 rounded-xs bg-accent/35" style:flex={width}></i>{/each}</span>{name}
        </button>{/each}
    </div>
    <div class="flex flex-wrap justify-center gap-2">
      <button
        class={plainClass}
        onclick={() => {
          open = false;
          templates();
        }}
      >
        <Icon name="template" size={16} />Use a template
      </button>
      <button class={plainClass} onclick={() => (open = false)}>Cancel</button>
    </div>
  {:else}
    <button class="inline-flex min-h-11 cursor-pointer items-center justify-center gap-2 rounded-pill border border-accent bg-accent px-5 py-0 font-sans text-control leading-[1.2] font-medium text-on-accent hover:not-disabled:bg-line-soft" onclick={show}><Icon name="add" size={18} />Add content</button>
    <small class="text-sm text-muted">Add a new row to this page</small>
  {/if}
</div>
