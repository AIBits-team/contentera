<script lang="ts">
  import type { Block } from './site';
  import { forms } from './catalog';
  import { records, submitResponse } from './delivery';
  let { block, publicView }: { block: Block; publicView: boolean } = $props();
  const o = $derived(block.settings ?? {}),
    kind = $derived(block.kind),
    limit = $derived(o.limit ?? 6);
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
{#if block.text}<p>{block.text}</p>{/if}
{#if forms.includes(kind)}
  {#if !o.source}<p>
      {publicView ? 'This form is unavailable.' : 'Choose a response collection in Settings.'}
    </p>
  {:else}
    <form onsubmit={submit}>
      {#if kind === 'Contact' || kind === 'Registration'}<label>
          Name<input required maxlength="120" autocomplete="name" name="name" />
        </label>{/if}
      <label>Email<input required type="email" maxlength="254" autocomplete="email" name="email" /></label>
      {#if kind === 'Contact'}<label>
          Message<textarea required maxlength="4000" name="message"></textarea>
        </label>{/if}
      <label><input type="checkbox" required /> {o.consent || 'I agree to submit my information.'}</label>
      <button disabled={busy}>
        {busy ? 'Sending…' : kind === 'Signup' ? 'Subscribe' : kind === 'Registration' ? 'Register' : 'Send'}
      </button>
      <p role="status">{message}</p>
    </form>
  {/if}
{:else}
  {#if !['Article detail', 'Related posts'].includes(kind)}
    <form
      class="search"
      onsubmit={(e) => {
        e.preventDefault();
        query = search.trim();
        category = filter.trim();
        offset = 0;
      }}
    >
      <input aria-label="Search content" type="search" placeholder="Search…" bind:value={search} />
      {#if o.filterField}<input
          aria-label="Filter value"
          placeholder={o.filterField}
          bind:value={filter}
        />{/if}
      <button>Search</button>
    </form>
  {/if}
  {#await records(o, offset, query, category || o.match || '')}
    <p>Loading…</p>
  {:then result}
    {#each result.items as item, i (i)}
      {#if kind === 'Article detail'}<article>
          <h3>{item.title}</h3>
          <p>{item.body}</p>
        </article>
      {:else}<details>
          <summary>{item.title} {item.category}</summary>
          <p>{item.body}</p>
        </details>{/if}
    {:else}<p>No matching content.</p>{/each}
    {#if offset || result.more}
      <button disabled={!offset} onclick={() => (offset = Math.max(0, offset - limit))}>Previous</button>
      <span>Page {Math.floor(offset / limit) + 1}</span>
      <button disabled={!result.more} onclick={() => (offset += limit)}>Next</button>
    {/if}
  {:catch}<p>
      {publicView ? 'Content unavailable.' : 'Check the field names and public read permissions.'}
    </p>{/await}
{/if}

<style>
  form {
    display: grid;
    gap: 14px;
  }
  label {
    display: grid;
    gap: 6px;
  }
  label:has([type='checkbox']) {
    display: block;
  }
  .search {
    display: flex;
    flex-wrap: wrap;
  }
  .search input {
    flex: 1 1 120px;
  }
  input:not([type='checkbox']),
  textarea {
    width: 100%;
    min-width: 0;
    background: transparent;
    color: inherit;
    border: 1px solid currentColor;
    padding: 10px;
    border-radius: var(--round);
  }
  button {
    background: var(--brand);
    color: var(--onbrand);
    border: none;
    border-radius: var(--round);
    padding: 10px 16px;
    justify-self: start;
  }
  details {
    padding: 15px 0;
    border-bottom: 1px solid #80808055;
  }
  summary {
    cursor: pointer;
    font-weight: bold;
  }
  p {
    white-space: pre-wrap;
  }
  span {
    margin: 0 10px;
  }
</style>
