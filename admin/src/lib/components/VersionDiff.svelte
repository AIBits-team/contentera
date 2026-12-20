<script lang="ts">
  import { compareText } from './comparison';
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
    if (typeof content === 'string') {
      if (isRich(content) || (content && !['null','true','false'].includes(content) && isNaN(Number(content)))) return content;
      return JSON.stringify(content);
    }
    return JSON.stringify(content, null, 2);
  }
  function render(node: HTMLElement, root: Element) {
    function update(next: Element) {
      node.replaceChildren(...next.cloneNode(true).childNodes);
    }
    update(root);
    return { update };
  }
</script>

<div class="comparison" data-testid="version-diff">
  {#each fields as field (field)}
    {@const before = value(published, field)}
    {@const after = value(pending, field)}
    {@const pair = compareText(before, after)}
    <div class="field">
      <strong>{field.replaceAll('_', ' ')}</strong>
      {#if pair.limited}<p>Long revision. Both versions are shown in full without highlights.</p>
      {:else if pair.sameText}<p>Check formatting and media. The wording is unchanged.</p>{/if}
      <dl>
        <div><dt>What readers see now</dt>
          <dd class:prose={isRich(before)} use:render={pair.left}></dd>
        </div>
        <div class="pending"><dt>Your update</dt>
          <dd class:prose={isRich(after)} use:render={pair.right}></dd>
        </div>
      </dl>
    </div>
  {:else}
    <p>{t('No changed fields are visible to you.')}</p>
  {/each}
</div>

<style>
  .comparison { container-type:inline-size; width:100%; overflow-wrap:anywhere }
  .field + .field { margin-top:22px }
  strong { display:block; margin-bottom:8px; font-size:1rem }
  strong::first-letter { text-transform:uppercase }
  dl { display:grid; grid-template-columns:repeat(2,minmax(0,1fr)); gap:16px; margin:0 }
  dl > div { padding:18px; border:1px solid var(--border); border-radius:14px; background:var(--surface) }
  dt { font-size:var(--text-sm); font-weight:650; color:var(--text-muted) }
  .pending dt { color:var(--accent) }
  dd { margin:12px 0 0; line-height:1.7; font-size:1rem; overflow:auto }
  dd:not(.prose) { white-space:pre-wrap }
  dd :global(del) { color:var(--danger-fg); background:var(--danger-bg) }
  dd :global(ins) { color:var(--ok-fg); background:var(--ok-bg); text-underline-offset:3px }
  @container (max-width: 36rem) {
    dl { grid-template-columns:minmax(0,1fr); gap:8px }
  }
</style>
