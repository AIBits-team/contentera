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
</script>

<section class="panel pv" aria-label="Entry preview">
  <div class="pv-h">
    <h2>Form preview</h2>
    <button type="button" class="lnk" onclick={() => (blank = !blank)}>{blank ? 'Show sample answers' : 'Show blank form'}</button>
  </div>
  <form
    class="pv-card"
    novalidate
    onsubmit={(e) => {
      e.preventDefault();
      tell('Preview only. Nothing is saved.');
    }}
  >
    <div>
      <h3 class:ph={!draft.name.trim()}>{draft.name.trim() || 'New collection'}</h3>
      <p class="muted small">New entry{draft.questions.some((q) => q.required) ? ' · * Required' : ''}</p>
    </div>
    {#each draft.questions as q (q.key)}
      {@const id = `${uid}-${q.key}`}
      {#if q.type === 'boolean'}
        <label class="sw"><input type="checkbox" role="switch" /><span>{label(q)}{q.required ? ' *' : ''}</span></label>
      {:else}
        <div>
          <label class="lbl" for={id}>{label(q)}{#if q.required}&nbsp;<span class="req" aria-hidden="true">*</span>{/if}</label>
          {#key `${blank} ${q.type}`}
            {#if q.type === 'text'}
              {#if rich(q)}<div class="rt" aria-hidden="true"><span>B</span><span><i>I</i></span><span>”</span><span>↗</span></div>{/if}
              <textarea {id} rows="3" value={sample(q)}></textarea>
            {:else if q.type === 'timestamp'}
              <input class="in" {id} type="datetime-local" value={sample(q)} />
            {:else if q.type === 'integer' || q.type === 'decimal'}
              <input class="in" {id} type="number" step={q.type === 'decimal' ? 'any' : 1} value={sample(q)} />
            {:else}
              <input class="in" {id} type="text" value={sample(q)} />
            {/if}
          {/key}
        </div>
      {/if}
    {:else}
      {#if !links.length}<p class="muted">Questions you add appear here.</p>{/if}
    {/each}
    {#each links as l (l.key)}
      <div>
        <label class="lbl" for="{uid}-l{l.key}">{l.label.trim() || displayNameOf(l.other, live.schema?.collections)}</label>
        <select class="in" id="{uid}-l{l.key}">
          <option>Choose {choosesMany(l) ? 'any number' : 'one'} from {displayNameOf(l.other, live.schema?.collections)}</option>
        </select>
      </div>
    {/each}
    <div class="pv-acts">
      {#if draft.drafts}<button class="btn" type="submit">Save draft</button><button class="btn pri" type="submit">Publish</button>
      {:else}<button class="btn pri" type="submit">Save entry</button>{/if}
    </div>
  </form>
  <p class="pv-note">Try typing here. Sample answers are never saved.</p>
</section>
