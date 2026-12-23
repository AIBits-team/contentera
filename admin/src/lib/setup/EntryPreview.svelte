<!-- The entry form the draft would give. What is typed here goes nowhere. -->
<script lang="ts">
  import { displayNameOf } from '#lib/collection-name.ts';
  import { live } from '#lib/stores/live.svelte.ts';
  import { choosesMany, storedOnOther, type Draft, type Question } from './draft.ts';

  let { draft, tell }: { draft: Draft; tell: (message: string) => void } = $props();

  const uid = $props.id();
  let blank = $state(false);
  const links = $derived(draft.links.filter((l) => !storedOnOther(l)));
  const label = (q: Question) => q.label.trim() || 'Untitled question';
  /** Writing Studio opens on these, so they come with formatting (ItemForm). */
  const rich = (q: Question) =>
    q.type === 'text' &&
    ['story', 'body', 'content'].includes(q.alias) &&
    draft.questions.some((x) => x.alias === 'title');

  function sample(q: Question): string {
    if (blank) return '';
    if (q.sample) return q.sample;
    switch (q.type) {
      case 'text':
        return 'A short example of what your team might write here.';
      case 'integer':
      case 'decimal':
        return '24';
      case 'timestamp':
        return '2027-06-12T10:00';
      case 'string':
        return 'Example ' + (q.label.trim() || 'answer').toLowerCase();
      default:
        return '';
    }
  }

  const lblClass = 'mx-0 mt-0 mb-1.5 block text-sm font-semibold wrap-anywhere text-fg';
  const labelClass = 'grid h-6.5 w-7 place-items-center rounded-[6px] bg-page text-xs font-bold text-muted';
  const inClass =
    'h-10 w-full rounded-[10px] px-3.5 py-0 text-control placeholder:text-muted placeholder:opacity-100';
  const btnClass =
    'inline-flex h-9.5 items-center justify-center gap-2 rounded-pill border border-accent bg-accent px-4 py-0 font-semibold whitespace-nowrap text-white no-underline hover:not-disabled:bg-accent-active [&_.icon]:size-4.5';
</script>

<section class="sticky top-21 max-h-[calc(100vh_-_180px)] min-w-0 overflow-auto rounded-lg border border-transparent bg-selected p-6 max-[900px]:static max-[900px]:max-h-none max-[600px]:p-4.5" aria-label="Entry preview">
  <div class="mb-4 flex items-center justify-between gap-3">
    <h2 class="m-0 font-display text-body font-semibold wrap-anywhere outline-none">Form preview</h2>
    <button type="button" class="rounded-[6px] border-0 bg-transparent p-0 font-semibold text-link no-underline hover:bg-transparent hover:underline" onclick={() => (blank = !blank)}>{blank ? 'Show sample answers' : 'Show blank form'}</button>
  </div>
  <form
    class="grid gap-3.5 rounded-[16px] bg-panel p-5.5 shadow-[0_1px_2px_rgb(0_0_0_/_0.06)]"
    novalidate
    onsubmit={(e) => {
      e.preventDefault();
      tell('Preview only. Nothing is saved.');
    }}
  >
    <div class="min-w-0">
      <h3 class="m-0 font-display text-[24px] leading-[1.15] font-semibold tracking-[-0.015em] wrap-anywhere [&.ph]:text-muted" class:ph={!draft.name.trim()}>{draft.name.trim() || 'New collection'}</h3>
      <p class="m-0 text-sm text-muted">New entry{draft.questions.some((q) => q.required) ? ' · * Required' : ''}</p>
    </div>
    {#each draft.questions as q (q.key)}
      {@const id = `${uid}-${q.key}`}
      {#if q.type === 'boolean'}
        <label class="inline-flex min-w-0 items-center gap-2 text-sm text-fg"><input class="relative h-5.5 w-9.5 flex-none cursor-pointer appearance-none rounded-pill bg-[light-dark(#8e8e93,#6a6a70)] transition-[background] ease-[ease] after:absolute after:top-0.5 after:left-0.5 after:size-4.5 after:rounded-[50%] after:bg-white after:shadow-[0_1px_2px_rgb(0_0_0_/_0.3)] after:transition-transform after:ease-[ease] checked:bg-accent checked:after:translate-x-4" type="checkbox" role="switch" /><span>{label(q)}{q.required ? ' *' : ''}</span></label>
      {:else}
        <div class="min-w-0">
          <label class={lblClass} for={id}>{label(q)}{#if q.required}&nbsp;<span class="text-danger" aria-hidden="true">*</span>{/if}</label>
          {#key `${blank} ${q.type}`}
            {#if q.type === 'text'}
              {#if rich(q)}<div class="mb-1.5 flex gap-0.5" aria-hidden="true"><span class={labelClass}>B</span><span class={labelClass}><i>I</i></span><span class={labelClass}>”</span><span class={labelClass}>↗</span></div>{/if}
              <textarea class="min-h-19 rounded-[10px] px-3.5 py-2.5 text-control" {id} rows="3" value={sample(q)}></textarea>
            {:else if q.type === 'timestamp'}
              <input class={inClass} {id} type="datetime-local" value={sample(q)} />
            {:else if q.type === 'integer' || q.type === 'decimal'}
              <input class={inClass} {id} type="number" step={q.type === 'decimal' ? 'any' : 1} value={sample(q)} />
            {:else}
              <input class={inClass} {id} type="text" value={sample(q)} />
            {/if}
          {/key}
        </div>
      {/if}
    {:else}
      {#if !links.length}<p class="m-0 min-w-0 text-muted">Questions you add appear here.</p>{/if}
    {/each}
    {#each links as l (l.key)}
      <div class="min-w-0">
        <label class={lblClass} for="{uid}-l{l.key}">{l.label.trim() || displayNameOf(l.other, live.schema?.collections)}</label>
        <select class="h-10 w-full rounded-[10px] py-0 pr-2 pl-3.5 text-control placeholder:text-muted placeholder:opacity-100" id="{uid}-l{l.key}">
          <option>Choose {choosesMany(l) ? 'any number' : 'one'} from {displayNameOf(l.other, live.schema?.collections)}</option>
        </select>
      </div>
    {/each}
    <div class="mt-1 flex min-w-0 flex-wrap gap-2">
      {#if draft.drafts}<button class="inline-flex h-9.5 items-center justify-center gap-2 rounded-pill border border-line bg-panel px-4 py-0 font-semibold whitespace-nowrap text-fg no-underline hover:not-disabled:bg-page [&_.icon]:size-4.5" type="submit">Save draft</button><button class={btnClass} type="submit">Publish</button>
      {:else}<button class={btnClass} type="submit">Save entry</button>{/if}
    </div>
  </form>
  <p class="mx-0.5 mt-3.5 mb-0 text-sm">Try typing here. Sample answers are never saved.</p>
</section>
