<script lang="ts">
  import Icon from '../components/Icon.svelte';
  import { onDestroy, onMount } from 'svelte';
  import { isMock } from '../api';
  import { availableModel } from '../agent/local';
  import { propose } from './assistant';
  import { parseSite, unreachable, summary, type Site } from './site';
  import Dialog from '../components/kit/Dialog.svelte';
  import { design } from './visual';
  import type { Device } from './responsive';
  let target = $state('Rewrite'),
    before = $state(false);
  import Page from './Page.svelte';
  let {
    site,
    device = 'Desktop',
    scope,
    apply,
    add
  }: {
    site: Site;
    device?: Device;
    scope: { page: string; index: number } | null;
    apply: (site: Site) => void;
    add: () => void;
  } = $props();
  let message = $state(''),
    error = $state(''),
    checking = $state(!isMock),
    model = $state<string | null>(null),
    busy = $state(false);
  let proposal = $state.raw<Site | null>(null),
    base = $state.raw<Site | null>(null),
    review = $state(false),
    preview = $state(0);
  let history = $state<string[]>([]),
    notes = $state('');
  const current = $derived(site.pages.find((p) => p.id === scope?.page));
  const controller = new AbortController();
  onMount(() => {
    if (isMock) return;
    availableModel(controller.signal)
      .then((name) => (model = name))
      .catch(() => (model = null))
      .finally(() => (checking = false));
  });
  onDestroy(() => controller.abort());
  async function send() {
    if (!message.trim() || busy || !model) return;
    busy = true;
    error = '';
    notes = '';
    base = site;
    try {
      before = false;
      const next =
        scope && target !== 'Rewrite'
          ? await design(site, message.trim(), scope, target, device, controller.signal)
          : await propose(site, message.trim(), scope, controller.signal);
      if (!summary(base, next).length) throw new Error('No changes proposed. Try a more specific request.');
      preview = next.pages.findIndex((p) => !base?.pages.some((v) => v.id === p.id));
      if (preview < 0)
        preview = next.pages.findIndex(
          (p) => JSON.stringify(base?.pages.find((v) => v.id === p.id)) !== JSON.stringify(p)
        );
      if (scope) preview = next.pages.findIndex((p) => p.id === scope.page);
      if (preview < 0) preview = 0;
      proposal = next;
      review = true;
    } catch (e) {
      error =
        e instanceof SyntaxError
          ? 'The model returned invalid JSON. Try a shorter request.'
          : e instanceof Error
            ? e.message
            : 'Request failed';
    } finally {
      busy = false;
    }
  }
  function accept() {
    if (base !== site || !proposal) return;
    apply(parseSite(proposal));
    history = [...history.slice(-4), message];
    message = '';
    review = false;
    proposal = null;
    notes = 'Applied to the canvas. Save when ready.';
  }
  function audit() {
    const missing = unreachable(site);
    notes = missing.length
      ? 'Unreachable from Home: ' + missing.map((p) => p.name).join(', ')
      : 'All pages are reachable. End of path: ' +
        (site.pages
          .filter((p) => !p.links.length)
          .map((p) => p.name)
          .join(', ') || 'none');
  }
</script>

<div class:float={!scope} class="agent">
  {#if scope}
    <strong>Ask AI</strong>
    <label>
      Task<select bind:value={target} disabled={busy}>
        <option value="Rewrite">
          Rewrite text
        </option>{#each ['Widget', 'Section', 'Page', 'Website'] as t (t)}<option value={t}>
            Design · {t}
          </option>{/each}
      </select>
    </label>
    {#if target !== 'Rewrite'}<small>
        Try “Center headings with 32px padding”. Layout changes apply to {device}. Colors apply across
        devices.
      </small>{/if}
    <div class="history">
      {#each history as line, k (k)}<p class="bubble">{line}</p>
        <small>Applied to canvas</small>{/each}
      <p>Describe the changes you want. Review them before applying.</p>
    </div>
  {/if}
  {#if notes}<div role="status">{notes} <button onclick={() => (notes = '')}>Dismiss</button></div>{/if}
  {#if error}<p role="alert">{error}</p>{/if}
  {#if scope && current}<small>
      {current.name} / {current.blocks[scope.index]?.kind} · {current.blocks[scope.index]?.heading}
    </small>{/if}
  <form
    onsubmit={(e) => {
      e.preventDefault();
      void send();
    }}
  >
    <span><Icon name="spark" size={20} /></span>
    <input
      aria-label="Ask AI"
      disabled={busy}
      maxlength="1800"
      placeholder={scope ? 'Describe a section edit…' : 'Ask AI to create a page or change the site…'}
      bind:value={message}
    />
    <button class="primary" aria-label="Send request" disabled={busy || !message.trim() || !model}>
      {busy ? '…' : '↑'}
    </button>
  </form>
  {#if checking}<small>Checking local AI…</small>{:else if !model}<small>
      AI offline · Ask an administrator to enable the local model.
    </small>{:else}<small>
      Local AI · {model} · {scope ? 'Selected section' : 'Site content'} included
    </small>{/if}
  <div class="actions">
    {#if !scope}
      <button onclick={add}><Icon name="add" size={16} />Page</button>
      <button onclick={audit}>Check paths</button>
      {#if model}<button onclick={() => (message = 'Create an About page and link it from Home.')}>
          Suggest About page
        </button>{/if}
    {:else if model}
      <button onclick={() => (message = 'Write a shorter headline.')}>Shorten headline</button>
      <button onclick={() => (message = 'Rewrite in a warm, inviting tone. Keep the meaning.')}>
        Make warmer
      </button>
    {/if}
    {#if proposal}<button onclick={() => (review = true)}>Review proposal</button>{/if}
  </div>
</div>
{#if review && proposal}
  <Dialog open title="Review AI changes" size="lg" onclose={() => (review = false)}>
    {#if base !== site}<p role="alert">The site changed while this proposal was open. Ask again.</p>{/if}
    <ul>
      {#each summary(site, proposal) as change, k (k)}<li>{change}</li>{/each}
    </ul>
    <label>
      Preview page<select bind:value={preview}>
        {#each proposal.pages as p, i (i)}<option value={i}>{p.name}</option>{/each}
      </select>
    </label>
    <button aria-pressed={before} disabled={!base?.pages[preview]} onclick={() => (before = true)}>
      Before
    </button>
    <button aria-pressed={!before} onclick={() => (before = false)}>After</button>
    {#if before && base?.pages[preview]}<Page
        theme={base.theme}
        page={base.pages[preview]}
        index={preview}
        {device}
      />{:else}<Page theme={proposal.theme} page={proposal.pages[preview]} index={preview} {device} />{/if}
    {#snippet footer()}
      <button
        onclick={() => {
          proposal = null;
          review = false;
        }}
      >
        Discard
      </button>
      <button class="primary" disabled={base !== site} onclick={accept}>Apply to canvas</button>
    {/snippet}
  </Dialog>
{/if}

<style>
  .agent {
    display: flex;
    flex-direction: column;
    gap: 10px;
    min-height: 0;
    height: 100%;
    overflow-wrap: anywhere;
  }
  .float {
    position: absolute;
    bottom: 16px;
    left: 50%;
    transform: translateX(-50%);
    width: min(560px, 95%);
    background: var(--surface);
    padding: 12px 16px;
    border-radius: 19px;
    box-shadow: var(--shadow-raised);
    height: auto;
    max-height: 60%;
    overflow: auto;
    gap: 4px;
  }
  form,
  .actions {
    display: flex;
    gap: 7px;
    align-items: center;
  }
  .actions {
    flex-wrap: wrap;
  }
  .actions button,
  div[role='status'] button {
    font-size: 12px;
    padding: 5px 9px;
    border-radius: 18px;
  }
  form span {
    color: var(--link);
  }
  form input {
    border: 0;
    min-width: 0;
    flex: 1;
    padding: 7px;
    background: transparent;
  }
  .history {
    overflow: auto;
    flex: 1;
  }
  .bubble {
    padding: 12px;
    background: var(--surface-2);
    border-radius: 15px;
  }
  small {
    color: var(--text-muted);
    font-size: 12px;
  }
.agent form{border-radius:24px;padding:6px;background:var(--surface-2);border:1px solid var(--border-soft)}
.agent input{background:transparent;border:none;min-width:0}
.agent .primary{border-radius:24px}
</style>
