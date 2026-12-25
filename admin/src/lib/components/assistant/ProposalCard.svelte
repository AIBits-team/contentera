<!--
  A change set the assistant sent in, inside the conversation. Everyday changes can be decided here by
  someone who may; changes that remove data, run code or touch access always open the review screen.
-->
<script lang="ts">
  import type { ChangeSet } from '#lib/api/index.ts';
  import type { WatchedSet } from '#lib/agent/chat.svelte.ts';
  import { summarizeSet } from '#lib/changesets/summary.ts';
  import { t } from '#lib/overview.ts';
  import { proposedSites } from '#lib/website/proposal.ts';
  import ClassBadge from '../ClassBadge.svelte';
  import StatusTag from '../StatusTag.svelte';

  interface Props {
    watched: WatchedSet | undefined;
    busy?: boolean;
    error?: string;
    onapprove: (set: ChangeSet) => void;
    /** The person wants something else. Missing when nobody waits for the answer. */
    onchange?: () => void;
    /** The person pointed at a part of a proposed website. Missing when nobody waits for the answer. */
    onpick?: (part: string) => void;
  }
  let { watched, busy = false, error = '', onapprove, onchange, onpick }: Props = $props();
  const uid = $props.id();
  const set = $derived(watched && 'set' in watched ? watched.set : null);
  const summaries = $derived(set ? summarizeSet(set) : []);
  const sites = $derived(set?.status === 'proposed' ? proposedSites(set.ops) : []);
  const open = $derived(set?.status === 'proposed');
  const allowed = $derived(open && set?.abilities?.approve.allowed === true);
  const here = $derived(allowed && (set?.risk === 'instant' || set?.risk === 'rewrite'));
  /** Where the changed content can be seen, once it is live. */
  const target = $derived.by(() => {
    const op = set?.status === 'applied' && !set.undo_of ? set.ops[0]?.payload : null;
    const name = op?.collection ?? (op?.action === 'create_collection' ? op.name : null);
    return typeof name === 'string' && op?.action !== 'drop_collection' ? name : null;
  });
</script>

<section class="card grid gap-3 max-sm:p-4" aria-labelledby={set ? `${uid}-t` : undefined} aria-label={set ? undefined : t('Proposed change')} data-testid="proposal">
  {#if !watched}
    <p class="m-0 text-muted">{t('Loading the change…')}</p>
  {:else if 'failed' in watched}
    <p class="m-0 text-warn-fg">{watched.failed}</p>
  {:else if set}
    <div class="flex flex-wrap items-center gap-x-3 gap-y-2">
      <h2 class="m-0 text-card wrap-anywhere" id="{uid}-t" data-testid="proposal-title">{set.title}</h2>
      <ClassBadge cls={set.risk} />
      <StatusTag {set} />
    </div>
    <ul class="m-0 list-none p-0 text-md leading-snug">
      {#each summaries as s, i (i)}
        <li class="border-t border-line-soft py-2.5 wrap-anywhere">
          {s.headline}
          {#each s.details as line, n (n)}<span class="block text-sm text-muted">{line}</span>{/each}
          {#each [...s.problems, ...s.warnings] as line, n (n)}<span class="block text-sm text-warn-fg">{line}</span>{/each}
        </li>
      {/each}
    </ul>
    {#each sites as site, i (i)}
      {#await import('#lib/website/WebsitePreview.svelte')}<p class="m-0 text-sm text-muted" role="status">{t('Loading the pages…')}</p>
      {:then { default: WebsitePreview }}<WebsitePreview {...site} onpick={busy ? undefined : onpick} />
      {:catch}<p class="m-0 text-sm text-warn-fg">{t('The pages did not load. Reload this page to see them.')}</p>{/await}
    {/each}
    {#if error}<p class="field-error" role="alert">{error}</p>{/if}
    <div class="flex flex-wrap items-center gap-2">
      {#if here}<button type="button" class="primary" disabled={busy} aria-busy={busy} onclick={() => onapprove(set)} data-testid="approve-here">{busy ? t('Approving…') : t('Approve')}</button>{/if}
      {#if target === 'studio_sites'}<a class="button" href="/website" data-testid="open-result">{t('Open Website Studio')}</a>
      {:else if target}<a class="button" href="/content/{target}" data-testid="open-result">{t('Open')} {target}</a>{/if}
      <a class={['button', allowed && !here && 'primary']} href="/change-sets/{set.id}" data-testid="review-link">{t('See every detail')}</a>
      {#if open && onchange}<button type="button" class="link" disabled={busy} onclick={onchange} data-testid="ask-changes">{t('Ask for changes')}</button>{/if}
    </div>
    {#if here && set.plan?.ops.every((o) => o.reversible)}<p class="m-0 text-sm text-muted">{t('You can undo this later from Reviews.')}</p>
    {:else if open && !allowed}<p class="m-0 text-sm text-muted">{t('Somebody else has to approve this. The conversation shows it here once they did.')}</p>{/if}
  {/if}
</section>
