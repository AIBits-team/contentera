<!--
  A data table: a caption for screen readers, header cells with scope, horizontal scroll on small
  screens, and loading and empty states. Cells show `row[key]` unless the `cell` snippet renders
  them.

    <DataTable caption="Users" {columns} rows={users} rowKey={(u) => u.id}>
      {#snippet cell(user, col)}{#if col.key === 'email'}<a href=...>{user.email}</a>{:else}...{/if}{/snippet}
    </DataTable>
-->
<script lang="ts" module>
  export interface Column {
    key: string;
    label: string;
    align?: 'start' | 'end';
    /** Visually hide the header text (for action columns); it stays for screen readers. */
    hideLabel?: boolean;
  }
</script>

<script lang="ts" generics="T extends object">
  import type { Snippet } from 'svelte';
  import Spinner from './Spinner.svelte';

  interface Props {
    caption: string;
    /** Show the caption on screen (default: screen readers only). */
    showCaption?: boolean;
    columns: Column[];
    rows: T[];
    rowKey: (row: T) => string | number;
    loading?: boolean;
    emptyText?: string;
    /** Replaces emptyText, e.g. an <EmptyState> with an action. */
    empty?: Snippet;
    cell?: Snippet<[T, Column]>;
    testid?: string;
  }

  let {
    caption,
    showCaption = false,
    columns,
    rows,
    rowKey,
    loading = false,
    emptyText = 'Nothing here yet.',
    empty,
    cell,
    testid
  }: Props = $props();

  function plain(row: T, key: string): string {
    const v = (row as Record<string, unknown>)[key];
    if (v === null || v === undefined) return '';
    return typeof v === 'object' ? JSON.stringify(v) : String(v);
  }
</script>

{#if !loading && rows.length === 0 && empty}
  {@render empty()}
{:else}
  <div class="table-wrap">
    <table class="data" data-testid={testid} aria-busy={loading || undefined}>
      <caption class={showCaption ? 'p-3 text-left font-semibold' : 'sr-only'}>{caption}</caption>
      <thead>
        <tr>
          {#each columns as col (col.key)}
            <th class="[&.end]:text-right" scope="col" class:end={col.align === 'end'}>
              {#if col.hideLabel}<span class="sr-only">{col.label}</span>{:else}{col.label}{/if}
            </th>
          {/each}
        </tr>
      </thead>
      <tbody>
        {#if loading && rows.length === 0}
          <tr><td colspan={columns.length} class="p-6 text-center"><Spinner label="Loading {caption}" /></td></tr>
        {:else if rows.length === 0}
          <tr><td colspan={columns.length} class="p-6 text-center text-muted">{emptyText}</td></tr>
        {:else}
          {#each rows as row (rowKey(row))}
            <tr>
              {#each columns as col (col.key)}
                <td class="[&.end]:text-right" class:end={col.align === 'end'}>
                  {#if cell}{@render cell(row, col)}{:else}{plain(row, col.key)}{/if}
                </td>
              {/each}
            </tr>
          {/each}
        {/if}
      </tbody>
    </table>
  </div>
{/if}
