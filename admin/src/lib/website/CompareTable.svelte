<script lang="ts">
  import type { Block } from './site';
  let { block }: { block: Block } = $props();
  const heads = $derived(block.settings?.heads ?? ['Option 1']);
  const box =
    'site:px-4 site:py-3.5 site:text-center site:align-middle site:border-b site:border-[var(--line,#80808055)] site:[overflow-wrap:normal] site:first:text-left site:first:pl-0 site:first:min-w-[130px] site:slim:px-1.5 site:slim:py-3 site:slim:first:pl-0 site:slim:first:min-w-22 ';
  const rows = $derived(
    (block.settings?.entries ?? []).map((e) => {
      const values = e.detail.split('\n');
      return { label: e.label, cells: Array.from(heads, (head, i) => (head ? (values[i] ?? '').trim() : '')) };
    })
  );
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex (keyboard users scroll wide tables) -->
<div class="scroll site:mt-7 site:overflow-x-auto" role="region" aria-label={block.heading} tabindex="0">
  <table class="site:w-full site:border-collapse">
    <thead>
      <tr>
        <td class={box}></td>
        {#each heads as head, i (i)}<th class={box + 'site:font-display site:font-title site:text-[1.15em]/[1.2]'} scope="col">{head}</th>{/each}
      </tr>
    </thead>
    <tbody>
      {#each rows as row, i (i)}<tr>
          <th class={box + 'site:font-[500] site:slim:text-[15px]'} scope="row">{row.label}</th>
          {#each row.cells as cell, k (k)}<td class={box + 'site:slim:text-[15px]'}>
              {#if /^(yes|✓)$/i.test(cell)}<svg class="site:inline-block site:align-middle" role="img" aria-label="Yes" viewBox="0 0 24 24" width="22" height="22">
                  <path d="M5 12.5l4.5 4.5L19 7.5" fill="none" stroke="currentColor" stroke-width="2.4" />
                </svg>{:else if !cell || /^(no|-|–)$/i.test(cell)}<svg
                  class="site:inline-block site:align-middle"
                  role="img"
                  aria-label={cell ? 'No' : 'Not stated'}
                  viewBox="0 0 24 24"
                  width="22"
                  height="22"
                >
                  <path d="M7 12h10" stroke="currentColor" stroke-width="2" opacity=".6" />
                </svg>{:else}{cell}{/if}
            </td>{/each}
        </tr>{/each}
    </tbody>
  </table>
</div>
