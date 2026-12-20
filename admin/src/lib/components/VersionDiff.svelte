<script lang="ts">
  import Reading from '#lib/studio/Reading.svelte';
  import { isRich } from '#lib/studio/content.ts';
  import { t } from '#lib/overview.ts';
  import type { Item } from '#lib/api/types.ts';

  let { published, pending, fields }: {
    published: Item;
    pending: Item;
    fields: string[];
  } = $props();

  // The server filters changed_fields by read permission. Never infer fields from item keys.
  function value(item: Item, field: string) {
    if (!Object.hasOwn(item, field)) return t('Unavailable');
    const content = item[field];
    if (typeof content === 'string') return `"${content}"`;
    return JSON.stringify(content, null, 2);
  }
</script>

<div class="comparison" data-testid="version-diff">
  {#each fields as field (field)}
    <div class="field">
      <strong>{field}</strong>
      <dl>
        <div><dt>{t('Published')}</dt><dd>{#if isRich(published[field])}<Reading value={String(published[field])}/>{:else}{value(published, field)}{/if}</dd></div>
        <div class="pending"><dt>{t('Pending')}</dt><dd>{#if isRich(pending[field])}<Reading value={String(pending[field])}/>{:else}{value(pending, field)}{/if}</dd></div>
      </dl>
    </div>
  {:else}
    <p>{t('No changed fields are visible to you.')}</p>
  {/each}
</div>

<style>
  .comparison { container-type: inline-size; width: 100%; overflow-wrap: anywhere; }
  .field + .field { margin-top: var(--space-3); }
  dl {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    margin: var(--space-1) 0 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-2);
    overflow: hidden;
  }
  dl > div { padding: var(--space-3); }
  dt { font-size: var(--text-sm); color: var(--text-muted); }
  dd { margin: var(--space-1) 0 0; white-space: pre-wrap; }
  .pending { background: var(--ok-bg); border-inline-start: 3px solid var(--ok-fg); }
  @container (max-width: 30rem) {
    dl { grid-template-columns: minmax(0, 1fr); }
  }
</style>
