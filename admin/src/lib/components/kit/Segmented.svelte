<!--
  A small set of mutually exclusive tools in one pill. The group is named by `label`; each button
  exposes aria-pressed, and the selected one is a raised tab with link text, not colour alone.
-->
<script lang="ts" module>
  export interface SegmentedItem {
    id: string;
    label: string;
    icon?: IconName;
  }
</script>

<script lang="ts">
  import Icon from '../Icon.svelte';
  import type { IconName } from '../icons.ts';

  interface Props {
    items: SegmentedItem[];
    /** Id of the selected item; bindable. */
    value: string;
    /** Accessible name of the group. */
    label: string;
    onchange?: (id: string) => void;
    testid?: string;
  }

  let { items, value = $bindable(''), label, onchange, testid }: Props = $props();

  function select(id: string) {
    value = id;
    onchange?.(id);
  }
</script>

<div role="group" aria-label={label} data-testid={testid} class="inline-flex flex-wrap gap-1 rounded-md bg-page p-1">
  {#each items as item (item.id)}
    <button
      type="button"
      aria-pressed={item.id === value}
      class="inline-flex min-h-11 items-center gap-2 rounded-sm border-0 bg-transparent px-3.5 text-control font-medium text-fg hover:not-disabled:bg-line-soft aria-pressed:bg-panel aria-pressed:text-link aria-pressed:shadow-tab"
      onclick={() => select(item.id)}
    >
      {#if item.icon}<Icon name={item.icon} size={17} />{/if}
      {item.label}
    </button>
  {/each}
</div>
