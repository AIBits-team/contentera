<script lang="ts">
  import type { Block } from './site';
  import { forms } from './catalog';
  import { records, submitResponse } from './delivery';
  let { block, publicView }: { block: Block; publicView: boolean } = $props();
  const o = $derived(block.settings ?? {}),
    kind = $derived(block.kind),
    limit = $derived(o.limit ?? 6);
  const field = 'site:w-full site:min-w-0 site:p-2.5 site:border site:border-current site:rounded-theme site:bg-transparent site:text-inherit';
  const press = 'site:px-4 site:py-2.5 site:border-0 site:rounded-theme site:bg-brand site:text-on-brand site:justify-self-start';
  const words = 'site:whitespace-pre-wrap';
  const row = 'site:grid site:gap-1.5';
  let offset = $state(0),
    search = $state(''),
    query = $state(''),
    filter = $state(''),
    category = $state(''),
    busy = $state(false),
    message = $state('');
  async function submit(e: SubmitEvent & { currentTarget: HTMLFormElement }) {
    e.preventDefault();
    if (busy) return;
    if (!publicView) {
      message = 'Preview only. No response was sent.';
      return;
    }
    const form = e.currentTarget,
      values = Object.fromEntries(new FormData(form));
    busy = true;
    message = '';
    try {
      await submitResponse(o.source ?? '', { ...values, consent: true });
      form.reset();
      message = o.success || 'Thank you.';
    } catch {
      message = 'Could not send your response. Please try again later.';
    } finally {
      busy = false;
    }
  }
</script>

<h2>{block.heading}</h2>
{#if block.text}<p class={words}>{block.text}</p>{/if}
{#if forms.includes(kind)}
  {#if !o.source}<p class={words}>
      {publicView ? 'This form is unavailable.' : 'Choose a response collection in Settings.'}
    </p>
  {:else}
    <form class="site:grid site:gap-3.5" onsubmit={submit}>
      {#if kind === 'Contact' || kind === 'Registration'}<label class={row}>
          Name<input class={field} required maxlength="120" autocomplete="name" name="name" />
        </label>{/if}
      <label class={row}>Email<input class={field} required type="email" maxlength="254" autocomplete="email" name="email" /></label>
      {#if kind === 'Contact'}<label class={row}>
          Message<textarea class={field} required maxlength="4000" name="message"></textarea>
        </label>{/if}
      <label class="site:block"><input type="checkbox" required /> {o.consent || 'I agree to submit my information.'}</label>
      <button class={press} disabled={busy}>
        {busy ? 'Sending…' : kind === 'Signup' ? 'Subscribe' : kind === 'Registration' ? 'Register' : 'Send'}
      </button>
      <p class={words} role="status">{message}</p>
    </form>
  {/if}
{:else}
  {#if !['Article detail', 'Related posts'].includes(kind)}
    <form
      class="site:flex site:flex-wrap site:gap-3.5"
      onsubmit={(e) => {
        e.preventDefault();
        query = search.trim();
        category = filter.trim();
        offset = 0;
      }}
    >
      <input class={field + ' site:flex-[1_1_120px]'} aria-label="Search content" type="search" placeholder="Search…" bind:value={search} />
      {#if o.filterField}<input
          class={field + ' site:flex-[1_1_120px]'}
          aria-label="Filter value"
          placeholder={o.filterField}
          bind:value={filter}
        />{/if}
      <button class={press}>Search</button>
    </form>
  {/if}
  {#await records(o, offset, query, category || o.match || '')}
    <p class={words}>Loading…</p>
  {:then result}
    {#each result.items as item, i (i)}
      {#if kind === 'Article detail'}<article>
          <h3>{item.title}</h3>
          <p class={words}>{item.body}</p>
        </article>
      {:else}<details class="site:py-[15px] site:border-b site:border-[#80808055]">
          <summary class="site:cursor-pointer site:font-[700]">{item.title} {item.category}</summary>
          <p class={words}>{item.body}</p>
        </details>{/if}
    {:else}<p class={words}>No matching content.</p>{/each}
    {#if offset || result.more}
      <button class={press} disabled={!offset} onclick={() => (offset = Math.max(0, offset - limit))}>Previous</button>
      <span class="site:mx-2.5">Page {Math.floor(offset / limit) + 1}</span>
      <button class={press} disabled={!result.more} onclick={() => (offset += limit)}>Next</button>
    {/if}
  {:catch}<p class={words}>
      {publicView ? 'Content unavailable.' : 'Check the field names and public read permissions.'}
    </p>{/await}
{/if}
