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
      <caption class:visually-hidden={!showCaption}>{caption}</caption>
      <thead>
        <tr>
          {#each columns as col (col.key)}
            <th scope="col" class:end={col.align === 'end'}>
              {#if col.hideLabel}<span class="visually-hidden">{col.label}</span>{:else}{col.label}{/if}
            </th>
          {/each}
        </tr>
      </thead>
      <tbody>
        {#if loading && rows.length === 0}
          <tr><td colspan={columns.length} class="state"><Spinner label="Loading {caption}" /></td></tr>
        {:else if rows.length === 0}
          <tr><td colspan={columns.length} class="state muted">{emptyText}</td></tr>
        {:else}
          {#each rows as row (rowKey(row))}
            <tr>
              {#each columns as col (col.key)}
                <td class:end={col.align === 'end'}>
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

<style>
  caption {
    text-align: left;
    padding: var(--space-3);
    font-weight: var(--weight-strong);
  }
  .end {
    text-align: right;
  }
  .state {
    text-align: center;
    padding: var(--space-5);
  }
</style>
