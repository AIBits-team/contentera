<script lang="ts">
  import Icon from '../components/Icon.svelte';
  import Dialog from '../components/kit/Dialog.svelte';
  import Orbit from '../components/Orbit.svelte';
  import { beforeNavigate } from '$app/navigation';
  import { onDestroy, onMount } from 'svelte';
  import { isMock } from '../api';
  import { availableModel } from '../agent/local';
  import { generatePage, planWebsite, skeleton, validatePlan, type Blueprint } from './generator';
  import type { Site } from './site';
  import ThemePanel from './ThemePanel.svelte';
  import { defaults } from './catalog';
  import Page from './Page.svelte';
  let { open }: { open: (site: Site, name: string) => void } = $props();
  let brief = $state(''),
    model = $state<string | null>(null),
    checking = $state(true);
  let plan = $state<Blueprint | null>(null),
    site = $state.raw<Site | null>(null);
  let busy = $state(false),
    error = $state(''),
    done = $state(0),
    preview = $state(0),
    active = $state(-1),
    phone = $state(false);
  const status = new AbortController();
  let request: AbortController | undefined;
  async function check() {
    checking = true;
    try {
      model = isMock ? null : await availableModel(status.signal);
    } catch {
      model = null;
    } finally {
      checking = false;
    }
  }
  onMount(() => {
    void check();
  });
  onDestroy(() => {
    status.abort();
    request?.abort();
  });
  beforeNavigate((n) => {
    if ((busy || done) && !window.confirm('Discard website generation and leave this page?')) n.cancel();
  });
  function removePage(index: number) {
    if (!plan) return;
    plan.pages.splice(index, 1);
    for (const p of plan.pages) {
      if (p.destination === index) p.destination = undefined;
      else if (p.destination !== undefined && p.destination > index) p.destination--;
    }
  }
  function stop() {
    request?.abort();
    busy = false;
    active = -1;
  }
  async function run(work: (signal: AbortSignal) => Promise<void>) {
    if (busy) return;
    error = '';
    busy = true;
    const controller = new AbortController();
    request = controller;
    try {
      await work(controller.signal);
    } catch (e) {
      if (!controller.signal.aborted) error = e instanceof Error ? e.message : 'Could not generate the site.';
    } finally {
      if (request === controller) {
        busy = false;
        active = -1;
      }
    }
  }
  function start() {
    void run(async (signal) => {
      const result = await planWebsite(brief, signal);
      if (!signal.aborted) plan = result;
    });
  }
  function build(replace = false) {
    const approved = plan;
    if (!approved) return;
    void run(async (signal) => {
      validatePlan(approved);
      site ??= skeleton(approved);
      do {
        const i = replace ? preview : done;
        active = i;
        const result = await generatePage(brief, approved, site, i, signal);
        if (signal.aborted) return;
        site = result;
        if (!done) preview = i;
        if (replace) break;
        done++;
      } while (done < approved.pages.length);
    });
  }
  function back() {
    if (done && !window.confirm('Discard generated pages and return to the plan?')) return;
    stop();
    site = null;
    done = preview = 0;
    phone = false;
    error = '';
  }
</script>

<section class="wizard" class:planning={!!plan || busy} aria-label="AI website generator">
  {#if !plan && !busy}<div class="orbit"><Orbit /></div>{/if}
  <div class="banner">
    <strong>Website assistant</strong><small>
      {checking ? 'Checking local AI…' : model ? 'Local · ' + model : 'Local AI unavailable'}
    </small>
  </div>
  {#if !plan}
    <h2>Create with AI</h2>
    <label for="brief">Describe your business, audience, pages and style.</label>
    <textarea
      id="brief"
      rows="2"
      maxlength="3000"
      bind:value={brief}
      disabled={busy}
      placeholder="Create a site for a Kyoto walking tour studio. Include Home, Tours and About. Use warm ivory, forest green and elegant type."
    ></textarea>
    <div class="actions">
      {#if busy}<span role="status">Designing your site plan…</span><button onclick={stop}>Cancel</button>
      {:else if model}<button class="primary" disabled={!brief.trim()} onclick={start}>
          Create site plan
        </button>
      {:else if isMock}<small>
          Local generation is available in the connected app.
        </small>{:else if !checking}<small>
          Check your model connection and access, or start manually below.
        </small><button onclick={check}>Check again</button>{/if}
    </div>
  {:else if !site}
    <Dialog
      open
      size="lg"
      title="Review your site plan"
      onclose={() => {
        if (!busy) {
          plan = null;
          error = '';
        }
      }}
    >
      {#if error}<p role="alert">{error}</p>{/if}
      <label>Website name<input maxlength="64" bind:value={plan.name} /></label>
      <p>
        The first page is home. Choose where each page’s main button goes. The shared menu links all pages.
      </p>
      {#each plan.pages as p, i (i)}
        <div class="node">
          <span>{i + 1}</span>
          <label>Page name<input maxlength="60" bind:value={p.name} /></label>
          <label>Purpose<input maxlength="240" bind:value={p.goal} /></label>
          <label>
            Main button<select bind:value={p.destination}>
              <option value={undefined}>AI chooses</option>
              {#each plan.pages as target, j (j)}{#if i !== j}<option value={j}>
                    {target.name}
                  </option>{/if}{/each}
            </select>
          </label>
          <button
            aria-label={'Remove page ' + (i + 1)}
            disabled={i === 0 || plan.pages.length <= 2}
            onclick={() => removePage(i)}
          >
            <Icon name="close" size={16} />
          </button>
        </div>
      {/each}
      <button disabled={plan.pages.length >= 8} onclick={() => plan?.pages.push({ name: '', goal: '' })}>
        <Icon name="add" size={16} />Add page
      </button>
      <details>
        <summary>
          {#each [plan.theme.accent, plan.theme.paper, plan.theme.ink] as color, i (i)}<i
              style:background={color}
            ></i>{/each} Edit theme · {plan.theme.font}
        </summary>
        <ThemePanel
          value={plan.theme}
          save={(t) => {
            if (plan) plan.theme = t ?? { ...defaults };
          }}
        />
      </details>
      <div class="actions">
        <button
          onclick={() => {
            plan = null;
            error = '';
          }}
        >
          Edit brief
        </button><button class="primary" onclick={() => build()}>Generate website</button>
      </div>
    </Dialog>
  {:else}
    <h2>{plan.name}</h2>
    <div role="status">
      {busy && active >= 0
        ? 'Creating ' + plan.pages[active].name
        : done === plan.pages.length
          ? 'Website ready'
          : 'Generation paused'} · {done} of {plan.pages.length} pages
    </div>
    <progress aria-label="Pages completed" value={done} max={plan.pages.length}></progress>
    <div class="actions">
      {#each plan.pages as p, i (i)}<button
          aria-pressed={preview === i && i < done}
          disabled={i >= done}
          onclick={() => (preview = i)}
        >
          {#if i < done}<Icon name="check" size={16} />{/if}{p.name}
        </button>{/each}
    </div>
    {#if done}
      <div class="actions">
        <button onclick={() => (phone = !phone)}>{phone ? 'Desktop preview' : 'Phone preview'}</button><button
          disabled={busy}
          onclick={() => build(true)}
        >
          Regenerate this page
        </button>
      </div>
      <div class="preview">
        {#key site.pages[preview].id}<Page
            page={site.pages[preview]}
            index={preview}
            theme={site.theme}
            device={phone ? 'Phone' : ''}
            follow={(id) => {
              const i = site?.pages.findIndex((p) => p.id === id) ?? -1;
              if (i >= 0 && i < done) preview = i;
            }}
          />{/key}
      </div>
      <small>
        Illustrations are placeholders. Review copy and replace artwork in Studio. Only finished pages can be
        previewed.
      </small>
    {/if}
    <div class="actions">
      <button onclick={back}>Back to plan</button>
      <button
        onclick={() => {
          back();
          if (!site) plan = null;
        }}
      >
        Cancel generation
      </button>
      {#if busy}<button onclick={stop}>Pause</button>
      {:else if done < plan.pages.length}<button class="primary" onclick={() => build()}>
          Resume generation
        </button>
      {:else}<button
          class="primary"
          onclick={() => {
            if (site && plan) open(site, plan.name.trim());
          }}
        >
          Open in Studio
        </button>{/if}
    </div>
  {/if}
  {#if error && (!plan || site)}<p role="alert">{error}</p>{/if}
  <small>Nothing is saved or published automatically. Keep this tab open until you save your draft.</small>
</section>

<style>
  .wizard {
    border: 1px solid var(--border);
    border-radius: 18px;
    background: var(--surface);
    padding: clamp(16px, 4vw, 32px);
    margin: 0 0 24px;
  }
  .banner,
  .actions {
    display: flex;
    align-items: center;
    gap: 10px;
    flex-wrap: wrap;
    justify-content: space-between;
  }
  .banner strong {
    color: var(--link);
  }
  .actions {
    justify-content: flex-start;
    margin: 16px 0;
  }
  .actions .primary {
    margin-left: auto;
  }
  .actions button[aria-pressed='true'] {
    border-color: var(--accent);
    color: var(--link);
  }
  h2 {
    margin: 22px 0 10px;
  }
  small,
  label,
  p {
    color: var(--text-muted);
    font-size: 13px;
    overflow-wrap: anywhere;
  }
  textarea,
  select,
  input,
  progress {
    width: 100%;
    min-width: 0;
    margin-top: 6px;
  }
  textarea {
    resize: vertical;
    padding: 14px;
    line-height: 1.5;
  }
  progress {
    accent-color: var(--accent);
  }
  .node {
    display: grid;
    grid-template-columns: 24px 1fr 2fr 1fr auto;
    gap: 10px;
    align-items: center;
    margin: 12px 0;
  }
  .node label {
    min-width: 0;
  }
  .node span {
    color: var(--link);
    font-weight: bold;
  }
  details {
    border-block: 1px solid var(--border);
    margin: 18px 0;
    padding: 14px 0;
  }
  summary {
    cursor: pointer;
  }
  i {
    display: inline-block;
    width: 16px;
    height: 16px;
    border: 1px solid var(--border);
    border-radius: 50%;
    vertical-align: middle;
    margin-right: 5px;
  }
  .preview {
    max-height: 55vh;
    overflow: auto;
    border-radius: 12px;
    border: 1px solid var(--border);
    margin-bottom: 10px;
  }
  [role='alert'] {
    color: var(--danger-fg);
  }
  @media (max-width: 740px) {
    .node {
      grid-template-columns: 24px 1fr auto;
    }
    .node button {
      grid-row: 1;
      grid-column: 3;
    }
    .node label:nth-of-type(3) {
      grid-row: 3;
      grid-column: 2/-1;
    }
    .node label:nth-of-type(2) {
      grid-row: 2;
      grid-column: 2/-1;
    }
    .actions .primary {
      margin-left: 0;
    }
  }
  .orbit {
    position: absolute;
    right: 0;
    top: 0;
    width: 36%;
    height: 100%;
    pointer-events: none;
  }
  .wizard:not(.planning) {
    position: relative;
    overflow: hidden;
    background: linear-gradient(110deg, var(--surface) 40%, var(--selected));
    border: 1px solid var(--border-soft);
    box-shadow: var(--shadow);
  }
  .wizard:not(.planning) h2 {
    font-size: 28px;
    margin: 12px 0 6px;
  }
  .wizard:not(.planning) textarea {
    margin-top: 10px;
    background: var(--surface);
    padding: 15px;
    border-radius: 14px;
    resize: vertical;
  }
  @media (min-width: 760px) {
    .wizard:not(.planning) {
      padding-right: 38%;
    }
  }
  @media (max-width: 759px) {
    .orbit {
      display: none;
    }
  }
  .wizard:not(.planning) {
    background: var(--navy);
    color: white;
    border-radius: var(--radius-hero);
    padding-block: 28px;
  }
  .wizard:not(.planning) .banner {
    background: none;
    color: var(--navy-text);
    padding: 0;
  }
  .wizard:not(.planning) .banner strong {
    color: var(--navy-text);
  }
  .wizard:not(.planning) :is(small, label) {
    color: var(--navy-text);
  }
  .wizard:not(.planning) textarea {
    color: var(--text);
    border-radius: 16px;
  }
  .wizard:not(.planning) h2 {
    color: white;
    font-size: 32px;
  }
  .wizard:not(.planning) .orbit {
    transform: scale(1.32);
    pointer-events: none;
  }
</style>
