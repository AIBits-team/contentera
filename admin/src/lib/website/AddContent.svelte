<script lang="ts">
  import Icon from '../components/Icon.svelte';
  import { tick } from 'svelte';
  let { add, templates }: { add: (widths?: number[]) => void; templates: () => void } = $props();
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
</script>

<div class="add" bind:this={box}>
  {#if open}
    <strong>Choose a layout for the new row</strong>
    <button
      class="freeform"
      onclick={() => {
        open = false;
        add();
      }}
    >
      <svg aria-hidden="true" width="120" height="61" viewBox="0 0 150 76">
        <g fill="currentColor" opacity=".38">
          <rect y="8" width="62" height="16" rx="4" /><rect y="30" width="48" height="9" rx="4" />
          <rect y="52" width="32" height="14" rx="7" /><rect x="74" width="76" height="48" rx="6" />
          <rect x="104" y="54" width="46" height="22" rx="5" />
        </g>
        <rect x="62" y="36" width="34" height="18" rx="9" fill="currentColor" />
      </svg>
      <b>Freeform<small>Drag elements anywhere and resize them. The row adapts to every screen.</small></b>
    </button>
    <div class="layouts">
      {#each layouts as [name, widths] (name)}<button
          onclick={() => {
            open = false;
            add(widths);
          }}
        >
          <span>{#each widths as width, i (i)}<i style:flex={width}></i>{/each}</span>{name}
        </button>{/each}
    </div>
    <div class="line">
      <button
        class="plain"
        onclick={() => {
          open = false;
          templates();
        }}
      >
        <Icon name="template" size={16} />Use a template
      </button>
      <button class="plain" onclick={() => (open = false)}>Cancel</button>
    </div>
  {:else}
    <button class="main" onclick={show}><Icon name="add" size={18} />Add content</button>
    <small>Add a new row to this page</small>
  {/if}
</div>

<style>
  .add {
    zoom: var(--inverse, 1);
    display: grid;
    justify-items: center;
    gap: 10px;
    margin: 20px;
    padding: 24px 16px;
    border: 1.5px dashed var(--border);
    border-radius: var(--radius-card);
    background: var(--surface);
    color: var(--text);
    font: var(--text-control) / 1.4 var(--font-sans);
    text-align: center;
    --brand: var(--editor-accent);
  }
  .add:hover {
    border-color: var(--editor-accent);
  }
  small {
    color: var(--text-muted);
    font-size: var(--text-sm);
  }
  button {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 8px;
    min-height: 44px;
    padding: 0 20px;
    border: 1px solid var(--border);
    border-radius: var(--radius-pill);
    background: var(--surface);
    color: var(--text);
    font: 500 var(--text-control) / 1.2 var(--font-sans);
    cursor: pointer;
  }
  .main {
    border-color: var(--editor-accent);
    background: var(--editor-accent);
    color: var(--accent-on);
  }
  .freeform {
    justify-content: flex-start;
    flex-wrap: wrap;
    gap: 12px 20px;
    width: min(100%, 520px);
    box-sizing: border-box;
    padding: 16px 20px;
    border-radius: var(--radius-2);
    text-align: left;
  }
  .freeform:hover {
    border-color: var(--editor-accent);
    background: var(--selected);
  }
  .freeform svg {
    color: var(--editor-accent);
  }
  .freeform b {
    flex: 1 1 200px;
    display: grid;
    gap: 4px;
    font-weight: var(--weight-strong);
  }
  .freeform small {
    font-weight: 400;
    line-height: 1.4;
  }
  .layouts {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(130px, 1fr));
    gap: 10px;
    width: min(100%, 520px);
  }
  .layouts button {
    display: grid;
    justify-items: center;
    gap: 10px;
    padding: 12px;
    border-radius: var(--radius-2);
    font-size: var(--text-sm);
  }
  .layouts button:hover {
    border-color: var(--editor-accent);
    background: var(--selected);
  }
  span {
    justify-self: stretch;
    display: flex;
    gap: 4px;
  }
  i {
    height: 30px;
    border-radius: 5px;
    background: color-mix(in srgb, var(--editor-accent) 35%, transparent);
  }
  .line {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: 8px;
  }
  .plain:hover {
    background: var(--surface-2);
  }
</style>
