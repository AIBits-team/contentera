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
  import './setup.css';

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
</script>

<svelte:head><title>Content setup · Contentera</title></svelte:head>

{#snippet preview()}
  <aside><EntryPreview {draft} {tell} /></aside>
{/snippet}

{#snippet stepLabel(label: string, i: number)}
  <span class="dot">{#if step > i}<Icon name="check" />{:else}{i + 1}{/if}</span><span class="st">{label}</span>
{/snippet}

<div id="setup" bind:this={root}>
  <header class="top">
    <div class="top-in">
      <a class="brand" href={HOME_PATH} aria-label="Contentera home"><Logo size={28} /><span class="nm">Contentera</span></a>
      <nav aria-label="Progress">
        <ol class="steps">
          {#each STEPS as label, i (label)}
            <li class:done={step > i} class:cur={step === i}>
              {#if step < DONE && i !== step && i <= reached}
                <button type="button" disabled={busy} aria-label={label} onclick={() => visit(i)}>{@render stepLabel(label, i)}</button>
              {:else}
                <span class="stp" aria-current={step === i ? 'step' : undefined}>{@render stepLabel(label, i)}</span>
              {/if}
            </li>
          {/each}
        </ol>
      </nav>
      <div class="tools"><a class="lnk" href="/">Data model</a><ThemeToggle /></div>
    </div>
  </header>

  <div class="page" inert={busy}>
    {#if step === DONE}
      <div class="fin" data-testid="applied">
        <div class="ok"><Icon name="check" /></div>
        <p class="eyebrow">All set</p>
        <h1 tabindex="-1" bind:this={heading}>{title} is ready</h1>
        <p class="sub">
          Your team can start adding entries.
          {#if draft.links.length - failed.length > 0}It connects to {plural(draft.links.length - failed.length, 'other collection')}.{/if}
        </p>
        {#if failed.length}
          <div class="warn" role="alert">
            <p>{plural(failed.length, 'connection')} could not be added. You can add {failed.length === 1 ? 'it' : 'them'} in Data model.</p>
            <ul>{#each failed as f (f)}<li>{f}</li>{/each}</ul>
          </div>
        {/if}
        <div class="row">
          <a class="btn pri" href="/content/{id}/new">Add the first entry</a>
          <button type="button" class="btn" onclick={reset}>Create another</button>
        </div>
      </div>
    {:else}
      <div class="head">
        <div>
          <p class="eyebrow">{heads[0]}</p>
          <h1 tabindex="-1" bind:this={heading}>{heads[1]}</h1>
          <p class="sub">{heads[2]}</p>
        </div>
        {#if step === 0}
          <label class="search"
            ><Icon name="search" /><span class="visually-hidden">Search templates</span><input
              type="search"
              placeholder="Search templates"
              bind:value={query}
            /></label
          >
        {:else if step === 1}
          <div class="seg" role="group" aria-label="View">
            <button type="button" aria-pressed={view === 'form'} onclick={() => go(1, 'form')}>Form builder</button>
            <button type="button" aria-pressed={view === 'map'} onclick={() => go(1, 'map')}>Relationship map</button>
          </div>
        {/if}
      </div>

      {#if step === 0}
        {#if templates.length}
          <div class="tpls">
            {#each templates as t (t.key)}
              <button type="button" class="tpl" style:--hue="var(--h-{t.hue})" onclick={() => pick(t)}>
                <span class="tile"><Icon name={t.icon} /></span>
                <b>{t.title}</b>
                <span class="go"><Icon name="chevron-right" /></span>
                <span class="d">{t.subtitle}</span>
              </button>
            {/each}
          </div>
        {:else}
          <div class="empty">
            <p>No template matches “{query.trim()}”.</p>
            <button type="button" class="btn" onclick={() => pick(starters[starters.length - 1])}>Start from scratch</button>
          </div>
        {/if}
        <p class="more">Need custom storage or field types? <a class="lnk" href="/collections/new?advanced=1">Advanced editor</a></p>
      {:else if step === 1 && view === 'form'}
        <div class="split">
          <section class="panel" aria-label="Form builder">
            <label class="lbl" for="setup-name">Collection name</label>
            <input
              class="in"
              id="setup-name"
              maxlength="100"
              autocomplete="off"
              placeholder="For example, {starter?.example ?? 'Recipes'}"
              bind:value={draft.name}
              oninput={() => (touched = true)}
              aria-invalid={problems.name ? 'true' : undefined}
              aria-describedby={problems.name ? 'setup-name-err' : undefined}
            />
            {#if problems.name}<p class="err" id="setup-name-err">{problems.name}</p>{/if}

            <div class="qh"><h2>Questions</h2><span class="muted small">{required} required</span></div>
            {#if draft.questions.length}
              <div class="qhead" aria-hidden="true">
                <span></span><span>Question</span><span>Alias</span><span>Type</span><span>Required</span><span></span>
              </div>
              <ul class="ql">
                {#each draft.questions as q, i (q.key)}
                  {@const problem = problems.labels[q.key] ?? problems.aliases[q.key]}
                  <li
                    class="q"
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
                    <span class="grip" role="presentation" title="Drag to reorder" onpointerdown={() => (gripped = i)} onpointerup={() => (gripped = null)}>
                      <svg viewBox="0 0 14 14" aria-hidden="true">
                        {#each [3, 7, 11] as y (y)}<circle cx="4" cy={y} r="1.3" /><circle cx="10" cy={y} r="1.3" />{/each}
                      </svg>
                    </span>
                    <input
                      class="in"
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
                      class="in mono"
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
                      class="in"
                      aria-label="Answer type for question {i + 1}"
                      bind:value={q.type}
                      onchange={() => {
                        q.sample = '';
                        touched = true;
                      }}
                    >
                      {#each ANSWER_TYPES as t (t.type)}<option value={t.type}>{t.label}</option>{/each}
                    </select>
                    <label class="sw"
                      ><input type="checkbox" role="switch" bind:checked={q.required} onchange={() => (touched = true)} /><span class="swt"
                        >Required</span
                      ></label
                    >
                    <span class="acts">
                      <button type="button" class="ib" data-act="up" aria-label="Move question {i + 1} up" disabled={i === 0} onclick={() => move(i, i - 1, 'up')}
                        ><Icon name="chevron-up" /></button
                      >
                      <button
                        type="button"
                        class="ib"
                        data-act="down"
                        aria-label="Move question {i + 1} down"
                        disabled={i === draft.questions.length - 1}
                        onclick={() => move(i, i + 1, 'down')}><Icon name="chevron-down" /></button
                      >
                      <button type="button" class="ib" data-act="remove" aria-label="Remove question {i + 1}" onclick={() => removeQuestion(i)}
                        ><Icon name="delete" /></button
                      >
                    </span>
                    {#if problem}<p class="err" id="q-err-{q.key}">{problem}</p>{/if}
                  </li>
                {/each}
              </ul>
            {:else}
              <div class="qe">Add a question for each detail you want to collect.</div>
            {/if}
            <button type="button" class="add" onclick={() => addQuestion()}><Icon name="add" /> Add question</button>
            {#if problems.fields}<p class="err">{problems.fields}</p>{/if}
            {#if draft.questions.length < 5 && suggestions.length}
              <div class="sug">
                <span class="muted small">Suggestions</span>
                {#each suggestions as s (s.label)}<button type="button" class="chip" onclick={() => addQuestion(s)}>{s.label}</button>{/each}
              </div>
            {/if}

            <div class="opts">
              <label class="chk"
                ><input type="checkbox" bind:checked={draft.drafts} onchange={() => (touched = true)} /><span
                  >Save drafts before publishing<small>Entries stay private until someone publishes them.</small></span
                ></label
              >
              <details>
                <summary>Advanced settings</summary>
                <label class="lbl" for="setup-id">API name</label>
                <input class="in mono" id="setup-id" value={id} placeholder="Follows the collection name" readonly />
                <p class="muted small">
                  Developers use this name and the aliases in the APIs. For custom storage, start in the
                  <a class="lnk" href="/collections/new?advanced=1">advanced editor</a>. This form does not carry over.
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
        <div class="split">
          <section class="panel" aria-label="Details" data-testid="plan-review">
            <dl class="kv">
              <div>
                <dt>Name</dt>
                <dd><b>{title}</b><span class="tag">{id}</span></dd>
                <dd><button type="button" class="lnk" aria-label="Edit name" onclick={() => go(1, 'form')}>Edit</button></dd>
              </div>
              <div class="wide">
                <dt>Questions</dt>
                <dd class="edit"><button type="button" class="lnk" aria-label="Edit questions" onclick={() => go(1, 'form')}>Edit</button></dd>
                <dd class="table-name">
                  <table class="qt">
                    <thead><tr><th scope="col">Question</th><th scope="col">Alias</th><th scope="col">Type</th><th scope="col">Required</th></tr></thead>
                    <tbody>
                      {#each draft.questions as q (q.key)}
                        <tr>
                          <td>{q.label.trim()}</td>
                          <td class="al">{q.alias}</td>
                          <td>{typeLabel(q.type)}</td>
                          <td class:muted={!q.required}>{q.required ? 'Yes' : 'No'}</td>
                        </tr>
                      {/each}
                    </tbody>
                  </table>
                </dd>
              </div>
              <div>
                <dt>Connections</dt>
                <dd>
                  {#if draft.links.length}
                    <ul>
                      {#each draft.links as l (l.key)}
                        <li>
                          {l.outgoing ? `${title} → ${displayNameOf(l.other, collections)}` : `${displayNameOf(l.other, collections)} → ${title}`}<span class="tag">{l.label.trim()}</span>
                          {#if storedOnOther(l)}<small class="muted">Adds a question to {displayNameOf(l.other, collections)}</small>{/if}
                        </li>
                      {/each}
                    </ul>
                  {:else}<span class="muted">None yet</span>{/if}
                </dd>
                <dd><button type="button" class="lnk" aria-label="Edit connections" onclick={() => go(1, 'map')}>Edit</button></dd>
              </div>
              <div>
                <dt>Drafts</dt>
                <dd>{draft.drafts ? 'Entries are saved as drafts first' : 'Entries are published when saved'}</dd>
                <dd><button type="button" class="lnk" aria-label="Edit drafts" onclick={() => go(1, 'form')}>Edit</button></dd>
              </div>
            </dl>
            <details class="plan" open={requiresConfirmation(plan)}>
              <summary>Technical details</summary>
              <PlanView {plan} />
            </details>
          </section>
          {@render preview()}
        </div>
      {/if}
    {/if}
  </div>

  {#if step === 1 || step === 2}
    <div class="bar">
      {#if error}<p class="bar-err" role="alert">{error}</p>{/if}
      <div class="bar-in">
        <button type="button" class="btn" disabled={busy} onclick={() => go(step - 1)}
          ><Icon name="chevron-left" /> {step === 1 ? 'Templates' : 'Edit form'}</button
        >
        {#if step === 1}
          <span class="st">{plural(draft.questions.length, 'question')} · {required} required · {plural(draft.links.length, 'connection')}</span>
          <button type="button" class="btn pri" disabled={busy} onclick={review}>{busy ? 'Checking…' : 'Review form'} <Icon name="chevron-right" /></button>
        {:else}
          <button type="button" class="btn pri" disabled={busy} onclick={create} data-testid="apply"
            >{busy ? 'Creating…' : requiresConfirmation(plan) ? applyLabel(plan) : 'Create collection'}</button
          >
        {/if}
      </div>
    </div>
  {/if}

  <div class="toast-at" role="status">
    {#if toast}
      <div class="toast">
        <span>{toast.message}</span>
        {#if toast.undo}
          <button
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
