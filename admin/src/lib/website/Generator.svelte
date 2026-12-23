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

  const noteClass = 'text-sm wrap-anywhere text-muted [.wizard:not(.planning)_&]:text-navy-text';
  const headingClass =
    'mx-0 mt-5.5 mb-2.5 [.wizard:not(.planning)_&]:mx-0 [.wizard:not(.planning)_&]:mt-3 [.wizard:not(.planning)_&]:mb-1.5 [.wizard:not(.planning)_&]:text-[32px] [.wizard:not(.planning)_&]:text-white';
  const labelClass = 'text-sm wrap-anywhere text-muted [.wizard:not(.planning)_&]:text-navy-text';
  const actionsClass = 'mx-0 my-4 flex flex-wrap items-center justify-start gap-2.5';
  const labelClass2 =
    'min-w-0 text-sm wrap-anywhere text-muted max-[740px]:[&:nth-of-type(2)]:col-[2/-1] max-[740px]:[&:nth-of-type(2)]:row-2! max-[740px]:[&:nth-of-type(3)]:col-[2/-1] max-[740px]:[&:nth-of-type(3)]:row-3 [.wizard:not(.planning)_&]:text-navy-text';
</script>

<section class="wizard mb-6 rounded-lg border border-line bg-panel p-[clamp(16px,4vw,32px)] [&:not(.planning)]:relative [&:not(.planning)]:overflow-hidden [&:not(.planning)]:rounded-2xl [&:not(.planning)]:border [&:not(.planning)]:border-line-soft [&:not(.planning)]:bg-navy [&:not(.planning)]:py-7 [&:not(.planning)]:text-white [&:not(.planning)]:shadow-card min-[760px]:[&:not(.planning)]:pr-[38%]" class:planning={!!plan || busy} aria-label="AI website generator">
  {#if !plan && !busy}<div class="pointer-events-none absolute top-0 right-0 h-full w-[36%] max-[759px]:hidden [.wizard:not(.planning)_&]:pointer-events-none [.wizard:not(.planning)_&]:scale-[1.32]"><Orbit /></div>{/if}
  <div class="banner flex flex-wrap items-center justify-between gap-2.5 [.wizard:not(.planning)_&]:bg-transparent [.wizard:not(.planning)_&]:p-0 [.wizard:not(.planning)_&]:text-navy-text">
    <strong class="text-link [.wizard:not(.planning)_.banner_&]:text-navy-text">Website assistant</strong><small class={noteClass}>
      {checking ? 'Checking local AI…' : model ? 'Local · ' + model : 'Local AI unavailable'}
    </small>
  </div>
  {#if !plan}
    <h2 class={headingClass}>Create with AI</h2>
    <label class={labelClass} for="brief">Describe your business, audience, pages and style.</label>
    <textarea class="mt-1.5 w-full min-w-0 resize-y p-3.5 leading-[1.5] [.wizard:not(.planning)_&]:mt-2.5 [.wizard:not(.planning)_&]:resize-y [.wizard:not(.planning)_&]:rounded-[16px] [.wizard:not(.planning)_&]:bg-panel [.wizard:not(.planning)_&]:p-3.75 [.wizard:not(.planning)_&]:text-fg"
      id="brief"
      rows="2"
      maxlength="3000"
      bind:value={brief}
      disabled={busy}
      placeholder="Create a site for a Kyoto walking tour studio. Include Home, Tours and About. Use warm ivory, forest green and elegant type."
    ></textarea>
    <div class={['actions', actionsClass]}>
      {#if busy}<span role="status">Designing your site plan…</span><button onclick={stop}>Cancel</button>
      {:else if model}<button class="primary ml-auto max-[740px]:ml-0" disabled={!brief.trim()} onclick={start}>
          Create site plan
        </button>
      {:else if isMock}<small class={noteClass}>
          Local generation is available in the connected app.
        </small>{:else if !checking}<small class={noteClass}>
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
      {#if error}<p class="text-sm wrap-anywhere text-danger-fg" role="alert">{error}</p>{/if}
      <label class={labelClass}>Website name<input class="mt-1.5 w-full" maxlength="64" bind:value={plan.name} /></label>
      <p class="text-sm wrap-anywhere text-muted">
        The first page is home. Choose where each page’s main button goes. The shared menu links all pages.
      </p>
      {#each plan.pages as p, i (i)}
        <div class="node my-3 grid grid-cols-[24px_1fr_2fr_1fr_auto] items-center gap-2.5 max-[740px]:grid-cols-[24px_1fr_auto]">
          <span class="font-[700] text-link">{i + 1}</span>
          <label class={labelClass2}>Page name<input class="mt-1.5 w-full" maxlength="60" bind:value={p.name} /></label>
          <label class={labelClass2}>Purpose<input class="mt-1.5 w-full" maxlength="240" bind:value={p.goal} /></label>
          <label class={labelClass2}>
            Main button<select class="mt-1.5 w-full min-w-0" bind:value={p.destination}>
              <option value={undefined}>AI chooses</option>
              {#each plan.pages as target, j (j)}{#if i !== j}<option value={j}>
                    {target.name}
                  </option>{/if}{/each}
            </select>
          </label>
          <button class="max-[740px]:col-3 max-[740px]:row-1"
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
      <details class="mx-0 my-4.5 border-y border-line px-0 py-3.5">
        <summary class="cursor-pointer">
          {#each [plan.theme.accent, plan.theme.paper, plan.theme.ink] as color, i (i)}<i class="mr-1.25 inline-block size-4 rounded-full border border-line align-middle"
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
      <div class={['actions', actionsClass]}>
        <button
          onclick={() => {
            plan = null;
            error = '';
          }}
        >
          Edit brief
        </button><button class="primary ml-auto max-[740px]:ml-0" onclick={() => build()}>Generate website</button>
      </div>
    </Dialog>
  {:else}
    <h2 class={headingClass}>{plan.name}</h2>
    <div role="status">
      {busy && active >= 0
        ? 'Creating ' + plan.pages[active].name
        : done === plan.pages.length
          ? 'Website ready'
          : 'Generation paused'} · {done} of {plan.pages.length} pages
    </div>
    <progress class="mt-1.5 w-full min-w-0 accent-accent" aria-label="Pages completed" value={done} max={plan.pages.length}></progress>
    <div class={['actions', actionsClass]}>
      {#each plan.pages as p, i (i)}<button class="aria-pressed:border-accent aria-pressed:text-link"
          aria-pressed={preview === i && i < done}
          disabled={i >= done}
          onclick={() => (preview = i)}
        >
          {#if i < done}<Icon name="check" size={16} />{/if}{p.name}
        </button>{/each}
    </div>
    {#if done}
      <div class={['actions', actionsClass]}>
        <button onclick={() => (phone = !phone)}>{phone ? 'Desktop preview' : 'Phone preview'}</button><button
          disabled={busy}
          onclick={() => build(true)}
        >
          Regenerate this page
        </button>
      </div>
      <div class="preview mb-2.5 max-h-[55vh] overflow-auto rounded-md border border-line">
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
      <small class={noteClass}>
        Illustrations are placeholders. Review copy and replace artwork in Studio. Only finished pages can be
        previewed.
      </small>
    {/if}
    <div class={['actions', actionsClass]}>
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
      {:else if done < plan.pages.length}<button class="primary ml-auto max-[740px]:ml-0" onclick={() => build()}>
          Resume generation
        </button>
      {:else}<button
          class="primary ml-auto max-[740px]:ml-0"
          onclick={() => {
            if (site && plan) open(site, plan.name.trim());
          }}
        >
          Open in Studio
        </button>{/if}
    </div>
  {/if}
  {#if error && (!plan || site)}<p class="text-sm wrap-anywhere text-danger-fg" role="alert">{error}</p>{/if}
  <small class={noteClass}>Nothing is saved or published automatically. Keep this tab open until you save your draft.</small>
</section>
