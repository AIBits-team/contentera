<script lang="ts">
  import { pageWindow } from '#lib/items/list-state.ts';

  interface Props {
    page: number;
    pages: number;
    onpage: (page: number) => void;
  }
  let { page, pages, onpage }: Props = $props();

  const items = $derived(pageWindow(page, pages));
</script>

{#if pages > 1}
  <nav class="flex flex-wrap items-center gap-2" aria-label="Pagination">
    <button type="button" onclick={() => onpage(page - 1)} disabled={page <= 1}>Previous</button>
    <ul class="m-0 flex list-none gap-1 p-0">
      {#each items as it, i (i)}
        <li>
          {#if it === '…'}
            <span class="px-2 text-muted" aria-hidden="true">…</span>
          {:else}
            <button class="min-w-11 px-2 py-1 [&.current]:border-accent [&.current]:bg-accent [&.current]:font-semibold [&.current]:text-on-accent"
              type="button"
              class:current={it === page}
              aria-current={it === page ? 'page' : undefined}
              aria-label="Page {it}"
              onclick={() => onpage(it)}>{it}</button
            >
          {/if}
        </li>
      {/each}
    </ul>
    <button type="button" onclick={() => onpage(page + 1)} disabled={page >= pages}>Next</button>
  </nav>
{/if}
