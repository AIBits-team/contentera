<script lang="ts">
  import type { Block } from './site';
  let { block }: { block: Block } = $props();
  const heads = $derived(block.settings?.heads ?? ['Option 1']);
  const rows = $derived(
    (block.settings?.entries ?? []).map((e) => {
      const values = e.detail.split('\n');
      return { label: e.label, cells: Array.from(heads, (head, i) => (head ? (values[i] ?? '').trim() : '')) };
    })
  );
</script>

<!-- svelte-ignore a11y_no_noninteractive_tabindex (keyboard users scroll wide tables) -->
<div class="scroll" role="region" aria-label={block.heading} tabindex="0">
  <table>
    <thead>
      <tr>
        <td></td>
        {#each heads as head, i (i)}<th scope="col">{head}</th>{/each}
      </tr>
    </thead>
    <tbody>
      {#each rows as row, i (i)}<tr>
          <th scope="row">{row.label}</th>
          {#each row.cells as cell, k (k)}<td>
              {#if /^(yes|✓)$/i.test(cell)}<svg role="img" aria-label="Yes" viewBox="0 0 24 24" width="22" height="22">
                  <path d="M5 12.5l4.5 4.5L19 7.5" fill="none" stroke="currentColor" stroke-width="2.4" />
                </svg>{:else if !cell || /^(no|-|–)$/i.test(cell)}<svg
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

<style>
  .scroll {
    margin-top: 28px;
    overflow-x: auto;
  }
  table {
    width: 100%;
    border-collapse: collapse;
  }
  th,
  td {
    padding: 14px 16px;
    text-align: center;
    vertical-align: middle;
    border-bottom: 1px solid var(--line, #80808055);
    overflow-wrap: normal;
  }
  :is(th, td):first-child {
    text-align: left;
    padding-left: 0;
    min-width: 130px;
  }
  thead th {
    font: var(--weight) 1.15em/1.2 var(--display);
  }
  tbody th {
    font-weight: 500;
  }
  /* Three columns fit on a phone. More of them scroll. */
  @container (max-width: 520px) {
    th,
    td {
      padding: 12px 6px;
      font-size: 15px;
    }
    :is(th, td):first-child {
      min-width: 88px;
    }
  }
  svg {
    display: inline-block;
    vertical-align: middle;
  }
</style>
