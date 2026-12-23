<!-- Content setup: choose a starting point, shape the form, review it, create the collection. -->
<script lang="ts">
  import { displayNameOf } from '#lib/collection-name.ts';
  import { tick } from 'svelte';
  import { api, describeError, isConfirmationRequired, type PlanStep } from '#lib/api/index.ts';
  import Logo from '#lib/components/Logo.svelte';
  import PlanView from '#lib/components/PlanView.svelte';
  import ThemeToggle from '#lib/components/kit/ThemeToggle.svelte';
  import { HOME_PATH } from '#lib/nav.ts';
  import { applyLabel, requiresConfirmation } from '#lib/plan.ts';
  import { starters, type Starter } from '#lib/starters.ts';
  import { live } from '#lib/stores/live.svelte.ts';
  import EntryPreview from './EntryPreview.svelte';
  import Icon from '#lib/components/Icon.svelte';
  import RelationBoard from './RelationBoard.svelte';
  import {
    ANSWER_TYPES,
    SUGGESTIONS,
    aliasOf,
    buildRequest,
    checkDraft,
    firstProblem,
    newQuestion,
    pretty,
    storedOnOther,
    typeLabel,
    type Draft,
    type Link,
    type Question
  } from './draft.ts';

  const STEPS = ['Choose', 'Customize', 'Review'];
  const DONE = 3;

  let step = $state(0);
  /** The furthest step seen: the header goes back and forth between those. */
  let reached = $state(0);
  let view = $state<'form' | 'map'>('form');
  let query = $state('');
  let starter = $state<Starter>();
  let draft = $state<{ name: string; questions: Question[]; links: Link[]; drafts: boolean }>(empty());
  /** The draft differs from the starting point, so replacing it loses work. */
  let touched = $state(false);
  let attempted = $state(false);
  let busy = $state(false);
  let error = $state('');
  let plan = $state<PlanStep[]>([]);
  /** Connections the server refused after the collection was created. */
  let failed = $state<string[]>([]);
  let toast = $state<{ message: string; undo?: () => void } | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;
  let heading = $state<HTMLHeadingElement>();
  let root: HTMLDivElement;
  let dragged = $state<number | null>(null);
  let gripped = $state<number | null>(null);

  const id = $derived(aliasOf(draft.name));
  const title = $derived(draft.name.trim() || 'New collection');
  const collections = $derived(live.schema?.collections ?? []);
  const typed = $derived(collections.filter((c) => (c.mode ?? 'typed') === 'typed'));
  const found = $derived(checkDraft(draft, collections));
  const problems = $derived(attempted ? found : { labels: {}, aliases: {}, links: {}, name: undefined, fields: undefined });
  const required = $derived(draft.questions.filter((q) => q.required).length);
  const templates = $derived(
    starters.filter((t) => `${t.title} ${t.subtitle}`.toLowerCase().includes(query.trim().toLowerCase()))
  );
  const suggestions = $derived(
    SUGGESTIONS.filter((s) => !draft.questions.some((q) => q.label.trim().toLowerCase() === s.label.toLowerCase()))
  );
  const heads = $derived(
    step === 0
      ? ['Content setup', 'What do you want to manage?', 'Pick a starting point. You can change every question on the form.']
      : step === 2
        ? ['Review', `Ready to create “${title}”?`, 'Check the details. You can change everything later.']
        : view === 'form'
          ? ['Customize your form', 'What should each entry include?', 'Add the details your team fills in for every entry.']
          : ['Connect your content', 'How content connects', 'Drag a + from one card onto another, or tap two + buttons in turn.']
  );
  const plural = (n: number, word: string) => `${n} ${word}${n === 1 ? '' : 's'}`;

  function empty(): Draft & { questions: Question[]; links: Link[] } {
    return { name: '', questions: [], links: [], drafts: false };
  }

  function tell(message: string, undo?: () => void) {
    clearTimeout(timer);
    toast = { message, undo };
    timer = setTimeout(() => (toast = null), undo ? 8000 : 4500);
  }
  $effect(() => () => clearTimeout(timer));

  async function go(next: number, show: 'form' | 'map' = view) {
    step = next;
    view = show;
    if (next < DONE) reached = Math.max(reached, next);
    error = '';
    toast = null;
    window.scrollTo(0, 0);
    await tick();
    heading?.focus({ preventScroll: true });
  }

  /** Go to a step of the header. Review always checks the current form with the server first. */
  function visit(next: number) {
    if (next === 2) void review();
    else void go(next);
  }

  async function pick(template: Starter) {
    if (touched && !confirm('Replace the form you are working on?')) return;
    starter = template;
    draft = {
      ...empty(),
      questions: template.fields.map((f) =>
        newQuestion({ label: pretty(f.name), type: f.type, required: f.required === true, sample: f.sample })
      )
    };
    touched = attempted = false;
    reached = 1;
    await go(1, 'form');
    document.getElementById('setup-name')?.focus({ preventScroll: true });
  }

  function reset() {
    draft = empty();
    starter = undefined;
    query = '';
    plan = [];
    failed = [];
    touched = attempted = false;
    reached = 0;
    void go(0, 'form');
  }

  /* ---------------------------------------------------------- questions */

  const rowInput = (key: number, part: string) => root.querySelector<HTMLElement>(`[data-question="${key}"] ${part}`);

  async function addQuestion(partial: Partial<Question> = {}) {
    const q = newQuestion(partial);
    draft.questions.push(q);
    touched = true;
    await tick();
    if (!partial.label) rowInput(q.key, 'input')?.focus();
  }

  function setLabel(q: Question, label: string) {
    q.label = label;
    // The example no longer fits another question.
    q.sample = '';
    if (!q.custom) q.alias = aliasOf(label);
  }

  function setAlias(q: Question, alias: string) {
    q.custom = alias.trim() !== '';
    q.alias = q.custom ? aliasOf(alias) : aliasOf(q.label);
  }

  async function move(from: number, to: number, focus?: string) {
    if (to < 0 || to >= draft.questions.length || from === to) return;
    const [q] = draft.questions.splice(from, 1);
    draft.questions.splice(to, 0, q);
    touched = true;
    await tick();
    if (!focus) return;
    const button = rowInput(q.key, `[data-act=${focus}]`) as HTMLButtonElement | null;
    // At either end that button is off: the other one keeps the focus in the row.
    (button?.disabled ? rowInput(q.key, `[data-act=${focus === 'up' ? 'down' : 'up'}]`) : button)?.focus();
  }

  async function removeQuestion(index: number) {
    const [q] = draft.questions.splice(index, 1);
    touched = true;
    tell('Question removed.', () => draft.questions.splice(Math.min(index, draft.questions.length), 0, q));
    await tick();
    const next = draft.questions[Math.min(index, draft.questions.length - 1)];
    (next ? rowInput(next.key, '[data-act=remove]') : root.querySelector<HTMLElement>('.add'))?.focus();
  }

  /* -------------------------------------------------------- connections */

  function changeLink(key: number, patch: Partial<Link>) {
    const link = draft.links.find((l) => l.key === key);
    if (link) Object.assign(link, patch);
    touched = true;
  }

  function removeLink(key: number) {
    const index = draft.links.findIndex((l) => l.key === key);
    if (index < 0) return;
    const [link] = draft.links.splice(index, 1);
    touched = true;
    tell('Connection removed.', () => draft.links.splice(Math.min(index, draft.links.length), 0, link));
  }

  /* ------------------------------------------------------------- server */

  async function review() {
    if (busy) return;
    attempted = true;
    const problem = firstProblem(found);
    if (problem) {
      // Only a connection can be wrong on the map; everything else is on the form.
      const onForm = found.name || found.fields || Object.keys(found.labels).length || Object.keys(found.aliases).length;
      if (step !== 1 || (view === 'map') === !!onForm) await go(1, onForm ? 'form' : 'map');
      tell(problem);
      await tick();
      const bad = root.querySelector<HTMLElement>('[aria-invalid=true]') ?? root.querySelector<HTMLElement>('.add');
      bad?.focus();
      return;
    }
    busy = true;
    error = '';
    try {
      plan = (await api.createCollection(buildRequest(draft, collections).create, { dryRun: true })).plan;
      await go(2);
    } catch (e) {
      if (isConfirmationRequired(e)) {
        plan = e.plan;
        await go(2);
      } else error = describeError(e);
    } finally {
      busy = false;
    }
  }

  async function create() {
    if (busy) return;
    busy = true;
    error = '';
    const request = buildRequest(draft, collections);
    try {
      await api.createCollection(request.create, { confirm: requiresConfirmation(plan) });
    } catch (e) {
      if (isConfirmationRequired(e)) {
        plan = e.plan;
        error = 'The plan has changed and needs your confirmation. Check the technical details, then continue.';
      } else error = describeError(e);
      busy = false;
      return;
    }
    // The collection exists from here on: a refused connection is reported, not fatal.
    failed = [];
    for (const { collection, relation } of request.after) {
      try {
        await api.addRelation(collection, relation);
      } catch (e) {
        failed.push(`${displayNameOf(collection, collections)}: ${describeError(e)}`);
      }
    }
    busy = false;
    await go(DONE);
    void live.refresh();
  }

  const eyebrowClass = 'm-0 text-xs font-semibold tracking-[0.08em] text-link uppercase';
  const headingClass =
    'mx-0 mt-1.5 mb-2 font-display text-[length:clamp(28px,4vw,40px)] leading-[1.1] font-semibold tracking-[-0.02em] wrap-anywhere outline-none';
  const btnClass =
    'inline-flex h-11 items-center justify-center gap-2 rounded-pill border border-line bg-panel px-5 py-0 font-semibold whitespace-nowrap text-fg no-underline hover:not-disabled:bg-page [&_.icon]:size-4.5';
  const buttonClass =
    'h-8.5 rounded-[10px] border-0 bg-transparent px-4 py-0 font-semibold text-fg-2 aria-pressed:bg-panel aria-pressed:text-fg aria-pressed:shadow-[0_1px_3px_rgb(0_0_0_/_0.12)] max-[600px]:flex-1 max-[600px]:px-2 max-[600px]:py-0';
  const lnkClass =
    'rounded-[6px] border-0 bg-transparent p-0 font-semibold text-link no-underline hover:bg-transparent hover:underline';
  const splitClass =
    'grid grid-cols-[minmax(0,1.45fr)_minmax(0,1fr)] items-start gap-6 max-[900px]:grid-cols-1';
  const panelClass = 'min-w-0 rounded-lg border border-line-soft bg-panel p-6 max-[600px]:p-4.5';
  const ibClass =
    'grid size-9 place-items-center rounded-[10px] border-0 bg-transparent p-0 text-muted hover:not-disabled:bg-line-soft hover:not-disabled:text-fg disabled:opacity-35 min-[600px]:size-8';
  const boxClass =
    'grid grid-cols-[140px_1fr_auto] gap-3 border-t border-line-soft px-0 py-3.5 first:border-t-0 first:pt-0 max-[600px]:grid-cols-[1fr_auto]';
  const tagClass = 'ml-2 border-0 px-2 py-0 text-xs whitespace-normal';
  const lnkClass2 =
    'rounded-[6px] border-0 bg-transparent p-0 font-semibold text-link no-underline hover:bg-transparent hover:underline';
  const headCellClass = 'pt-0 pr-2 pb-2 pl-0 text-left text-xs font-semibold text-muted';
  const cellClass = 'border-t border-line-soft py-2.25 pr-2 pl-0 align-top wrap-anywhere';
  const btnClass2 =
    'inline-flex h-11 items-center justify-center gap-2 rounded-pill border border-accent bg-accent px-5 py-0 font-semibold whitespace-nowrap text-white no-underline hover:not-disabled:bg-accent-active [&_.icon]:size-4.5';
</script>

<svelte:head><title>Content setup · Contentera</title></svelte:head>

{#snippet preview()}
  <aside><EntryPreview {draft} {tell} /></aside>
{/snippet}

{#snippet stepLabel(label: string, i: number)}
  <span class="grid size-6.5 place-items-center rounded-full border border-line bg-page text-sm [&_.icon]:size-3.5 [&_.icon]:stroke-[2.6] [.steps_li:is(.cur,.done)_&]:border-accent [.steps_li:is(.cur,.done)_&]:bg-accent [.steps_li:is(.cur,.done)_&]:text-white">{#if step > i}<Icon name="check" />{:else}{i + 1}{/if}</span><span class="max-[600px]:[.steps_li:not(.cur)_&]:hidden">{label}</span>
{/snippet}

<div class="min-h-screen text-control leading-body [--hue:var(--color-accent)]" id="setup" bind:this={root}>
  <header class="sticky top-0 z-10 border-b border-line-soft bg-panel/94 [backdrop-filter:saturate(180%)_blur(20px)]">
    <div class="mx-auto grid h-15 max-w-setup grid-cols-[1fr_auto_1fr] items-center gap-4 px-5.5 max-[600px]:grid-cols-[auto_1fr_auto] max-[600px]:gap-2 max-[600px]:px-3.5 max-[600px]:py-0">
      <a class="flex items-center gap-2.5 justify-self-start font-display text-[18px] leading-[normal] font-bold tracking-[-0.02em] text-fg no-underline" href={HOME_PATH} aria-label="Contentera home"><Logo size={28} /><span class="max-[600px]:hidden">Contentera</span></a>
      <nav aria-label="Progress">
        <ol class="steps m-0 flex list-none items-center p-0 max-[600px]:justify-center">
          {#each STEPS as label, i (label)}
            <li class="flex items-center [.steps_li+&]:before:mx-3 [.steps_li+&]:before:my-0 [.steps_li+&]:before:h-0.5 [.steps_li+&]:before:w-11 [.steps_li+&]:before:rounded-[2px] [.steps_li+&]:before:bg-line-soft max-[600px]:[.steps_li+&]:before:mx-1 max-[600px]:[.steps_li+&]:before:my-0 max-[600px]:[.steps_li+&]:before:w-3 [.steps_li.done+&]:before:bg-accent" class:done={step > i} class:cur={step === i}>
              {#if step < DONE && i !== step && i <= reached}
                <button class="flex items-center gap-2 rounded-pill border-0 bg-transparent p-1 font-semibold text-muted [.steps_li:is(.cur,.done)_&]:text-fg" type="button" disabled={busy} aria-label={label} onclick={() => visit(i)}>{@render stepLabel(label, i)}</button>
              {:else}
                <span class="flex items-center gap-2 rounded-pill border-0 bg-transparent p-1 font-semibold text-muted [.steps_li:is(.cur,.done)_&]:text-fg" aria-current={step === i ? 'step' : undefined}>{@render stepLabel(label, i)}</span>
              {/if}
            </li>
          {/each}
        </ol>
      </nav>
      <div class="tools flex items-center justify-end gap-1.5"><a class="rounded-[6px] border-0 bg-transparent p-0 font-semibold text-link no-underline hover:bg-transparent hover:underline max-[600px]:hidden" href="/">Data model</a><ThemeToggle /></div>
    </div>
  </header>

  <div class="mx-auto max-w-setup px-5.5 pt-11 pb-32 max-[600px]:px-4 max-[600px]:pt-7 max-[600px]:pb-30" inert={busy}>
    {#if step === DONE}
      <div class="mx-auto mt-14 max-w-130 text-center" data-testid="applied">
        <div class="mx-auto mb-5 grid size-18 place-items-center rounded-full bg-accent text-white [&_.icon]:size-8.5 [&_.icon]:stroke-[2.4]"><Icon name="check" /></div>
        <p class={eyebrowClass}>All set</p>
        <h1 class={headingClass} tabindex="-1" bind:this={heading}>{title} is ready</h1>
        <p class="m-0 text-body text-muted">
          Your team can start adding entries.
          {#if draft.links.length - failed.length > 0}It connects to {plural(draft.links.length - failed.length, 'other collection')}.{/if}
        </p>
        {#if failed.length}
          <div class="mt-5 rounded-[14px] bg-warn-bg px-4.5 py-3.5 text-left wrap-anywhere text-warn-fg" role="alert">
            <p class="m-0">{plural(failed.length, 'connection')} could not be added. You can add {failed.length === 1 ? 'it' : 'them'} in Data model.</p>
            <ul class="mx-0 mt-1.5 mb-0 pl-4.5">{#each failed as f (f)}<li>{f}</li>{/each}</ul>
          </div>
        {/if}
        <div class="mt-6 flex flex-wrap justify-center gap-2.5">
          <a class="inline-flex h-11 items-center justify-center gap-2 rounded-pill border border-accent bg-accent px-5 py-0 font-semibold whitespace-nowrap text-white no-underline hover:not-disabled:bg-accent-active [&_.icon]:size-4.5" href="/content/{id}/new">Add the first entry</a>
          <button type="button" class={btnClass} onclick={reset}>Create another</button>
        </div>
      </div>
    {:else}
      <div class="mb-7 flex flex-wrap items-end justify-between gap-6">
        <div>
          <p class={eyebrowClass}>{heads[0]}</p>
          <h1 class={headingClass} tabindex="-1" bind:this={heading}>{heads[1]}</h1>
          <p class="m-0 text-body text-muted">{heads[2]}</p>
        </div>
        {#if step === 0}
          <label class="relative block w-65 max-w-full max-[600px]:w-full [&_.icon]:absolute [&_.icon]:top-3 [&_.icon]:left-3 [&_.icon]:size-4.5"
            ><Icon name="search" /><span class="sr-only">Search templates</span><input class="h-10.5 w-full rounded-md py-0 pr-3.5 pl-9.5 text-control placeholder:text-muted placeholder:opacity-100"
              type="search"
              placeholder="Search templates"
              bind:value={query}
            /></label
          >
        {:else if step === 1}
          <div class="inline-flex rounded-md bg-line-soft p-0.75 max-[600px]:w-full" role="group" aria-label="View">
            <button class={buttonClass} type="button" aria-pressed={view === 'form'} onclick={() => go(1, 'form')}>Form builder</button>
            <button class={buttonClass} type="button" aria-pressed={view === 'map'} onclick={() => go(1, 'map')}>Relationship map</button>
          </div>
        {/if}
      </div>

      {#if step === 0}
        {#if templates.length}
          <div class="grid grid-cols-[repeat(3,1fr)] gap-4 max-[900px]:grid-cols-[repeat(2,1fr)] max-[600px]:grid-cols-[1fr]">
            {#each templates as t (t.key)}
              <button type="button" class="tpl grid grid-cols-[auto_1fr_auto] items-center gap-x-4 gap-y-1 rounded-lg border border-line-soft bg-panel p-5 text-left transition-[box-shadow,border-color,transform] duration-220 ease-[ease] hover:-translate-y-0.25 hover:border-line hover:bg-panel hover:shadow-raised" style:--hue="var(--color-hue-{t.hue})" onclick={() => pick(t)}>
                <span class="row-span-2 grid size-13 place-items-center rounded-[14px] bg-[color-mix(in_oklab,var(--hue),transparent_86%)] text-(--hue) [&_.icon]:size-6.5"><Icon name={t.icon} /></span>
                <b class="self-end font-display text-body leading-[normal] font-semibold tracking-[-0.01em]">{t.title}</b>
                <span class="col-3 row-[1_/_span_2] grid text-muted [&_.icon]:size-4.5 [.tpl:hover_&]:text-link"><Icon name="chevron-right" /></span>
                <span class="col-2 self-start text-muted">{t.subtitle}</span>
              </button>
            {/each}
          </div>
        {:else}
          <div class="grid justify-items-center gap-4 py-12 text-muted">
            <p class="m-0">No template matches “{query.trim()}”.</p>
            <button type="button" class={btnClass} onclick={() => pick(starters[starters.length - 1])}>Start from scratch</button>
          </div>
        {/if}
        <p class="mx-0 mt-7 mb-0 text-muted">Need custom storage or field types? <a class={lnkClass} href="/collections/new?advanced=1">Advanced editor</a></p>
      {:else if step === 1 && view === 'form'}
        <div class={splitClass}>
          <section class={panelClass} aria-label="Form builder">
            <label class="mx-0 mt-0 mb-1.5 block text-sm font-semibold wrap-anywhere text-fg" for="setup-name">Collection name</label>
            <input
              class="h-11 w-full rounded-md px-3.5 py-0 text-control placeholder:text-muted placeholder:opacity-100"
              id="setup-name"
              maxlength="100"
              autocomplete="off"
              placeholder="For example, {starter?.example ?? 'Recipes'}"
              bind:value={draft.name}
              oninput={() => (touched = true)}
              aria-invalid={problems.name ? 'true' : undefined}
              aria-describedby={problems.name ? 'setup-name-err' : undefined}
            />
            {#if problems.name}<p class="mx-0 mt-1.5 mb-0 text-sm text-danger" id="setup-name-err">{problems.name}</p>{/if}

            <div class="mt-7 mb-3 flex items-baseline justify-between"><h2 class="m-0 font-display text-body font-semibold wrap-anywhere outline-none">Questions</h2><span class="text-sm text-muted">{required} required</span></div>
            {#if draft.questions.length}
              <div class="hidden min-[600px]:grid min-[600px]:grid-cols-[20px_minmax(0,1fr)_minmax(0,1fr)_122px_44px_auto] min-[600px]:items-center min-[600px]:gap-2 min-[600px]:px-2.75 min-[600px]:pt-0 min-[600px]:pb-1.5 min-[600px]:text-xs min-[600px]:font-semibold min-[600px]:text-muted" aria-hidden="true">
                <span class="min-[600px]:last:w-24 min-[600px]:nth-5:justify-self-center"></span><span class="min-[600px]:last:w-24 min-[600px]:nth-5:justify-self-center">Question</span><span class="min-[600px]:last:w-24 min-[600px]:nth-5:justify-self-center">Alias</span><span class="min-[600px]:last:w-24 min-[600px]:nth-5:justify-self-center">Type</span><span class="min-[600px]:last:w-24 min-[600px]:nth-5:justify-self-center">Required</span><span class="min-[600px]:last:w-24 min-[600px]:nth-5:justify-self-center"></span>
              </div>
              <ul class="m-0 grid list-none gap-2 p-0">
                {#each draft.questions as q, i (q.key)}
                  {@const problem = problems.labels[q.key] ?? problems.aliases[q.key]}
                  <li
                    class="q flex flex-wrap items-center gap-2 rounded-[14px] border border-line-soft bg-row p-2.5 min-[600px]:grid min-[600px]:grid-cols-[20px_minmax(0,1fr)_minmax(0,1fr)_122px_44px_auto] min-[600px]:items-center min-[600px]:gap-2 [&.drag]:opacity-50"
                    class:drag={dragged === i}
                    data-question={q.key}
                    draggable={gripped === i}
                    ondragstart={(e) => {
                      if (gripped !== i) return;
                      dragged = i;
                      e.dataTransfer?.setData('text/plain', q.label);
                      if (e.dataTransfer) e.dataTransfer.effectAllowed = 'move';
                    }}
                    ondragover={(e) => {
                      if (dragged !== null) e.preventDefault();
                    }}
                    ondrop={(e) => {
                      if (dragged === null) return;
                      e.preventDefault();
                      void move(dragged, i);
                    }}
                    ondragend={() => (dragged = gripped = null)}
                  >
                    <!-- The arrow buttons do the same from the keyboard. -->
                    <span class="grip grid h-9 w-5 cursor-grab touch-none place-items-center text-muted [&_svg]:size-3.5 [&_svg]:fill-current" role="presentation" title="Drag to reorder" onpointerdown={() => (gripped = i)} onpointerup={() => (gripped = null)}>
                      <svg viewBox="0 0 14 14" aria-hidden="true">
                        {#each [3, 7, 11] as y (y)}<circle cx="4" cy={y} r="1.3" /><circle cx="10" cy={y} r="1.3" />{/each}
                      </svg>
                    </span>
                    <input
                      class="h-10 w-full flex-[1_1_110px] rounded-md px-3.5 py-0 text-control placeholder:text-muted placeholder:opacity-100"
                      maxlength="200"
                      value={q.label}
                      placeholder="For example, Title"
                      aria-label="Question {i + 1}"
                      aria-invalid={problems.labels[q.key] ? 'true' : undefined}
                      aria-describedby={problem ? `q-err-${q.key}` : undefined}
                      oninput={(e) => {
                        setLabel(q, e.currentTarget.value);
                        touched = true;
                      }}
                    />
                    <input
                      class="h-10 w-full flex-[1_1_110px] rounded-md px-3.5 py-0 font-mono text-sm placeholder:text-muted placeholder:opacity-100"
                      maxlength="63"
                      value={q.alias}
                      placeholder="alias"
                      spellcheck="false"
                      autocapitalize="off"
                      autocomplete="off"
                      aria-label="Alias for question {i + 1}"
                      aria-invalid={problems.aliases[q.key] ? 'true' : undefined}
                      aria-describedby={problem ? `q-err-${q.key}` : undefined}
                      onchange={(e) => {
                        setAlias(q, e.currentTarget.value);
                        e.currentTarget.value = q.alias;
                        touched = true;
                      }}
                    />
                    <select
                      class="h-10 w-full flex-[0_0_140px] rounded-md py-0 pr-2 pl-3.5 text-control placeholder:text-muted placeholder:opacity-100 min-[600px]:py-0 min-[600px]:pr-1 min-[600px]:pl-2.5"
                      aria-label="Answer type for question {i + 1}"
                      bind:value={q.type}
                      onchange={() => {
                        q.sample = '';
                        touched = true;
                      }}
                    >
                      {#each ANSWER_TYPES as t (t.type)}<option value={t.type}>{t.label}</option>{/each}
                    </select>
                    <label class="inline-flex items-center gap-2 text-sm text-fg min-[600px]:justify-self-center"
                      ><input class="relative h-5.5 w-9.5 flex-none cursor-pointer appearance-none rounded-pill bg-[light-dark(#8e8e93,#6a6a70)] transition-[background] ease-[ease] after:absolute after:top-0.5 after:left-0.5 after:size-4.5 after:rounded-[50%] after:bg-white after:shadow-[0_1px_2px_rgb(0_0_0_/_0.3)] after:transition-transform after:ease-[ease] checked:bg-accent checked:after:translate-x-4" type="checkbox" role="switch" bind:checked={q.required} onchange={() => (touched = true)} /><span class="min-[600px]:absolute min-[600px]:size-px min-[600px]:overflow-hidden min-[600px]:[clip-path:inset(50%)]"
                        >Required</span
                      ></label
                    >
                    <span class="ml-auto flex">
                      <button type="button" class={ibClass} data-act="up" aria-label="Move question {i + 1} up" disabled={i === 0} onclick={() => move(i, i - 1, 'up')}
                        ><Icon name="chevron-up" /></button
                      >
                      <button
                        type="button"
                        class={ibClass}
                        data-act="down"
                        aria-label="Move question {i + 1} down"
                        disabled={i === draft.questions.length - 1}
                        onclick={() => move(i, i + 1, 'down')}><Icon name="chevron-down" /></button
                      >
                      <button type="button" class={ibClass} data-act="remove" aria-label="Remove question {i + 1}" onclick={() => removeQuestion(i)}
                        ><Icon name="delete" /></button
                      >
                    </span>
                    {#if problem}<p class="col-[2_/_-1] m-0 basis-full text-sm text-danger" id="q-err-{q.key}">{problem}</p>{/if}
                  </li>
                {/each}
              </ul>
            {:else}
              <div class="rounded-[14px] border border-dashed border-line p-5 text-center text-muted">Add a question for each detail you want to collect.</div>
            {/if}
            <button type="button" class="add mt-2.5 flex h-11.5 w-full items-center justify-center gap-2 rounded-[14px] border border-dashed border-accent bg-transparent font-semibold text-link hover:bg-selected" onclick={() => addQuestion()}><Icon name="add" /> Add question</button>
            {#if problems.fields}<p class="mx-0 mt-1.5 mb-0 text-sm text-danger">{problems.fields}</p>{/if}
            {#if draft.questions.length < 5 && suggestions.length}
              <div class="mt-3 flex flex-wrap items-center gap-2">
                <span class="text-sm text-muted">Suggestions</span>
                {#each suggestions as s (s.label)}<button type="button" class="h-7.5 rounded-pill px-3 py-0 text-sm hover:border-accent hover:text-link" onclick={() => addQuestion(s)}>{s.label}</button>{/each}
              </div>
            {/if}

            <div class="mt-6 grid gap-3.5 border-t border-line-soft pt-5">
              <label class="flex items-start gap-2.5 text-control font-semibold text-fg"
                ><input class="mt-0.5 size-4.5" type="checkbox" bind:checked={draft.drafts} onchange={() => (touched = true)} /><span
                  >Save drafts before publishing<small class="block text-sm font-normal text-muted">Entries stay private until someone publishes them.</small></span
                ></label
              >
              <details>
                <summary class="cursor-pointer px-0 py-1 font-semibold">Advanced settings</summary>
                <label class="mx-0 mt-3 mb-1.5 block text-sm font-semibold wrap-anywhere text-fg" for="setup-id">API name</label>
                <input class="h-11 w-full rounded-md px-3.5 py-0 font-mono text-sm placeholder:text-muted placeholder:opacity-100" id="setup-id" value={id} placeholder="Follows the collection name" readonly />
                <p class="mx-0 mt-2 mb-0 text-sm text-muted">
                  Developers use this name and the aliases in the APIs. For custom storage, start in the
                  <a class={lnkClass} href="/collections/new?advanced=1">advanced editor</a>. This form does not carry over.
                </p>
              </details>
            </div>
          </section>
          {@render preview()}
        </div>
      {:else if step === 1}
        <RelationBoard
          {draft}
          collections={typed}
          problems={problems.links}
          add={(link) => {
            draft.links.push(link);
            touched = true;
          }}
          change={changeLink}
          remove={removeLink}
          edit={() => go(1, 'form')}
          {tell}
        />
      {:else}
        <div class={splitClass}>
          <section class={panelClass} aria-label="Details" data-testid="plan-review">
            <dl class="m-0 grid">
              <div class={boxClass}>
                <dt class="text-muted max-[600px]:col-span-full">Name</dt>
                <dd class="m-0 min-w-0 wrap-anywhere"><b class="font-semibold">{title}</b><span class={['tag', tagClass]}>{id}</span></dd>
                <dd class="m-0 min-w-0 wrap-anywhere"><button type="button" class={lnkClass2} aria-label="Edit name" onclick={() => go(1, 'form')}>Edit</button></dd>
              </div>
              <div class="grid grid-cols-[1fr_auto] gap-3 border-t border-line-soft py-3.5 first:border-t-0 first:pt-0">
                <dt class="text-muted">Questions</dt>
                <dd class="edit m-0 min-w-0 wrap-anywhere"><button type="button" class={lnkClass2} aria-label="Edit questions" onclick={() => go(1, 'form')}>Edit</button></dd>
                <dd class="col-span-full m-0 min-w-0 wrap-anywhere">
                  <table class="w-full border-collapse">
                    <thead><tr><th class={headCellClass} scope="col">Question</th><th class={headCellClass} scope="col">Alias</th><th class={headCellClass} scope="col">Type</th><th class={headCellClass} scope="col">Required</th></tr></thead>
                    <tbody>
                      {#each draft.questions as q (q.key)}
                        <tr>
                          <td class={cellClass}>{q.label.trim()}</td>
                          <td class="border-t border-line-soft py-2.25 pr-2 pl-0 align-top font-mono text-sm wrap-anywhere">{q.alias}</td>
                          <td class={cellClass}>{typeLabel(q.type)}</td>
                          <td class={cellClass} class:text-muted={!q.required}>{q.required ? 'Yes' : 'No'}</td>
                        </tr>
                      {/each}
                    </tbody>
                  </table>
                </dd>
              </div>
              <div class={boxClass}>
                <dt class="text-muted max-[600px]:col-span-full">Connections</dt>
                <dd class="m-0 min-w-0 wrap-anywhere">
                  {#if draft.links.length}
                    <ul class="m-0 grid list-none gap-1.5 p-0">
                      {#each draft.links as l (l.key)}
                        <li>
                          {l.outgoing ? `${title} → ${displayNameOf(l.other, collections)}` : `${displayNameOf(l.other, collections)} → ${title}`}<span class={['tag', tagClass]}>{l.label.trim()}</span>
                          {#if storedOnOther(l)}<small class="block text-sm text-muted">Adds a question to {displayNameOf(l.other, collections)}</small>{/if}
                        </li>
                      {/each}
                    </ul>
                  {:else}<span class="text-muted">None yet</span>{/if}
                </dd>
                <dd class="m-0 min-w-0 wrap-anywhere"><button type="button" class={lnkClass2} aria-label="Edit connections" onclick={() => go(1, 'map')}>Edit</button></dd>
              </div>
              <div class={boxClass}>
                <dt class="text-muted max-[600px]:col-span-full">Drafts</dt>
                <dd class="m-0 min-w-0 wrap-anywhere">{draft.drafts ? 'Entries are saved as drafts first' : 'Entries are published when saved'}</dd>
                <dd class="m-0 min-w-0 wrap-anywhere"><button type="button" class={lnkClass2} aria-label="Edit drafts" onclick={() => go(1, 'form')}>Edit</button></dd>
              </div>
            </dl>
            <details class="border-t border-line-soft pt-3.5" open={requiresConfirmation(plan)}>
              <summary class="cursor-pointer px-0 py-1 font-semibold">Technical details</summary>
              <PlanView {plan} />
            </details>
          </section>
          {@render preview()}
        </div>
      {/if}
    {/if}
  </div>

  {#if step === 1 || step === 2}
    <div class="bar fixed inset-x-0 top-auto bottom-0 z-10 border-t border-line-soft bg-panel/94 [backdrop-filter:saturate(180%)_blur(20px)]">
      {#if error}<p class="mx-auto my-0 max-w-setup px-5.5 pt-3 pb-0 wrap-anywhere text-danger" role="alert">{error}</p>{/if}
      <div class="mx-auto flex max-w-setup items-center justify-between gap-4 px-5.5 py-3 max-[600px]:px-4 max-[600px]:py-2.5">
        <button type="button" class={btnClass} disabled={busy} onclick={() => go(step - 1)}
          ><Icon name="chevron-left" /> {step === 1 ? 'Templates' : 'Edit form'}</button
        >
        {#if step === 1}
          <span class="text-muted max-[600px]:hidden">{plural(draft.questions.length, 'question')} · {required} required · {plural(draft.links.length, 'connection')}</span>
          <button type="button" class={btnClass2} disabled={busy} onclick={review}>{busy ? 'Checking…' : 'Review form'} <Icon name="chevron-right" /></button>
        {:else}
          <button type="button" class={btnClass2} disabled={busy} onclick={create} data-testid="apply"
            >{busy ? 'Creating…' : requiresConfirmation(plan) ? applyLabel(plan) : 'Create collection'}</button
          >
        {/if}
      </div>
    </div>
  {/if}

  <div class="toast-at" role="status">
    {#if toast}
      <div class="fixed bottom-23 left-1/2 z-20 flex w-max max-w-[calc(100vw_-_32px)] -translate-x-1/2 items-center gap-3.5 rounded-[22px] bg-fg px-4.5 py-2.5 text-panel shadow-raised">
        <span>{toast.message}</span>
        {#if toast.undo}
          <button class="border-0 bg-transparent p-0 font-semibold text-[light-dark(#69b6ff,#0066cc)]"
            type="button"
            onclick={() => {
              toast?.undo?.();
              toast = null;
            }}>Undo</button
          >
        {/if}
      </div>
    {/if}
  </div>
</div>
