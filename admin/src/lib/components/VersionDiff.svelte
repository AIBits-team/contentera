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

  const boxClass = 'rounded-[14px] border border-line bg-panel p-4.5';
  const valueClass =
    'mx-0 mt-3 mb-0 overflow-auto text-field leading-[1.7] [&_del]:bg-danger-bg [&_del]:text-danger-fg [&_ins]:bg-ok-bg [&_ins]:text-ok-fg [&_ins]:underline-offset-3 [&:not(.prose)]:whitespace-pre-wrap';
</script>

<div class="@container w-full wrap-anywhere" data-testid="version-diff">
  {#each fields as field (field)}
    {@const before = value(published, field)}
    {@const after = value(pending, field)}
    {@const pair = compareText(before, after)}
    <div class="field [.field+&]:mt-5.5">
      <strong class="mb-2 block text-field first-letter:uppercase">{field.replaceAll('_', ' ')}</strong>
      {#if pair.limited}<p>Long revision. Both versions are shown in full without highlights.</p>
      {:else if pair.sameText}<p>Check formatting and media. The wording is unchanged.</p>{/if}
      <dl class="m-0 grid grid-cols-2 gap-4 @max-[576px]:grid-cols-1 @max-[576px]:gap-2">
        <div class={boxClass}><dt class="text-sm font-bold text-muted">What readers see now</dt>
          <dd class={valueClass} class:prose={isRich(before)} use:render={pair.left}></dd>
        </div>
        <div class={boxClass}><dt class="text-sm font-bold text-link">Your update</dt>
          <dd class={valueClass} class:prose={isRich(after)} use:render={pair.right}></dd>
        </div>
      </dl>
    </div>
  {:else}
    <p>{t('No changed fields are visible to you.')}</p>
  {/each}
</div>
