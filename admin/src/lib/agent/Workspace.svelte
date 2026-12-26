<script lang="ts">
  import WidgetReview from './WidgetReview.svelte';
  import { onMount, tick } from 'svelte';
  import type { Focus } from './workspace';
  let {
    targets,
    advanced,
    current = () => 0,
    canvas = false,
    checks = []
  }: {
    targets: () => Focus[];
    advanced?: () => void;
    current?: () => number;
    canvas?: boolean;
    checks?: string[];
  } = $props();
  type Entry = {
    target: Focus;
    request: string;
    value: string;
    state: 'Waiting' | 'Applied' | 'Declined' | 'Undone';
    undo?: () => void;
  };
  let heard = $state(''),
    applied = $state<Entry[]>([]);
  let chat = $state(false),
    listen = $state(false),
    inline = $state(false),
    activity = $state(false);
  let focus = $state.raw<Focus>(),
    jobs = $state.raw<Focus[]>([]),
    history = $state<Entry[]>([]);
  let pending = $derived(history.filter((e) => e.state === 'Waiting'));
  let request = $state(''),
    partial = $state(''),
    message = $state(''),
    choices = $state<string[]>([]);
  let controller = $state.raw<AbortController>(),
    box = $state<HTMLElement>(),
    input = $state<HTMLTextAreaElement>();
  let top = $state(0),
    left = $state(0),
    timer: ReturnType<typeof setTimeout>;
  function anchor() {
    if (!focus) return;
    const r = focus.element.getBoundingClientRect();
    left = Math.max(10, Math.min(innerWidth - 374, r.left));
    const h = box?.offsetHeight || 240;
    top = Math.max(
      10,
      Math.min(innerHeight - h - 10, r.bottom + h + 12 < innerHeight ? r.bottom + 8 : r.top - h - 8)
    );
  }
  function pick(t?: Focus) {
    if (controller) return;
    focus = t;
    choices = [];
    message = '';
    activity = false;
    if (!chat) inline = !!t;
    void tick().then(anchor);
    anchor();
  }
  export function open() {
    clearTimeout(timer);
    if (!controller && !pending.length && !request && !inline) focus = targets()[current()] ?? targets()[0];
    chat = true;
    inline = false;
    activity = false;
    void tick().then(() => input?.focus());
  }
  function track(e: Event) {
    clearTimeout(timer);
    heard = '';
    if (!listen || controller || chat || request || pending.length || box?.contains(document.activeElement))
      return;
    const node = e.target;
    if (!(node instanceof Element) || node.closest('.aw')) return;
    heard = targets().find((t) => t.element.contains(node))?.label ?? '';
    timer = setTimeout(() => {
      if (listen && !controller && !chat) {
        heard = '';
        pick(targets().find((t) => t.element.contains(node)));
      }
    }, 450);
  }
  function toggle() {
    heard = '';
    listen = !listen;
    clearTimeout(timer);
    heard = '';
    if (!listen && !controller) inline = false;
  }
  function stop() {
    controller?.abort();
    controller = undefined;
    partial = '';
    message = 'Paused. Edit your request or resume.';
  }
  async function run(prompt = request, resume = false) {
    if (controller || !prompt.trim()) return;
    clearTimeout(timer);
    if (!resume)
      jobs = choices.length ? targets().filter((t) => choices.includes(t.key)) : focus ? [focus] : [];
    if (!jobs.length) return;
    if (jobs.some((t) => pending.some((e) => e.target.key === t.key))) {
      message = 'Review the waiting suggestion for this target first.';
      return;
    }
    const work = new AbortController();
    controller = work;
    message = '';
    request = prompt;
    try {
      while (jobs.length) {
        const target = jobs[0];
        focus = target;
        partial = '';
        const value = await target.generate(prompt, work.signal, (d) => {
          if (!work.signal.aborted) partial += d;
        });
        if (work.signal.aborted) return;
        history.unshift({ target, request: prompt, value, state: 'Waiting' });
        jobs = jobs.slice(1);
      }
      request = '';
      choices = [];
    } catch (e) {
      if (!work.signal.aborted) message = String(e);
    } finally {
      if (controller === work) {
        controller = undefined;
        partial = '';
      }
    }
  }
  function decide(e: Entry, accept: boolean) {
    message = '';
    try {
      if (accept) {
        e.undo = e.target.apply(e.value);
        e.state = 'Applied';
        applied.push(e);
      } else e.state = 'Declined';
      if (focus?.key === e.target.key) focus = targets().find((t) => t.key === e.target.key) ?? targets()[0];
      if (!pending.length && !chat) inline = false;
    } catch (err) {
      message = String(err);
    }
  }
  function undo() {
    const e = applied.at(-1);
    if (!e) return;
    try {
      e.undo?.();
      e.state = 'Undone';
      applied.pop();
      focus = targets().find((t) => t.key === e.target.key);
      message = 'Change undone.';
    } catch (err) {
      message = String(err);
      inline = !chat;
    }
  }
  function key(e: KeyboardEvent) {
    if (document.querySelector('dialog[open]')) return;
    const mod = e.metaKey || e.ctrlKey,
      k = e.key.toLowerCase();
    if (mod && k === 'j') toggle();
    else if (mod && k === 'enter' && e.shiftKey && pending[0] && !controller) decide(pending[0], true);
    else if (mod && k === 'enter' && !e.shiftKey) {
      if (!chat && !inline)
        pick(targets().find((t) => t.element.contains(document.activeElement)) ?? targets()[current()]);
      else if (request.trim()) void run();
      void tick().then(() => input?.focus());
    } else if (mod && k === 'k' && (chat || inline)) input?.focus();
    else if (
      mod &&
      k === 'z' &&
      !e.shiftKey &&
      history.some((x) => x.state === 'Applied') &&
      !(e.target as Element)?.closest('input,textarea,[contenteditable]')
    )
      undo();
    else if (k === 'escape') {
      if (inline) inline = false;
      else if (chat) chat = false;
      else if (controller) stop();
      else if (listen) toggle();
      else return;
    } else return;
    e.preventDefault();
    e.stopImmediatePropagation();
  }
  onMount(() => {
    window.addEventListener('keydown', key, true);
    window.addEventListener('scroll', anchor, true);
    return () => {
      clearTimeout(timer);
      controller?.abort();
      window.removeEventListener('keydown', key, true);
      window.removeEventListener('scroll', anchor, true);
    };
  });
  $effect(() => {
    const previews: HTMLElement[] = [];
    const marked = [] as HTMLElement[];
    function mark(t: Focus, state: string) {
      t.element.dataset.agentState = state;
      marked.push(t.element);
      if (canvas)
        for (const n of document.querySelectorAll<HTMLElement>('[data-agent-layer]'))
          if (n.dataset.agentLayer === t.key) {
            n.dataset.agentState = state;
            marked.push(n);
          }
    }
    if (focus && (inline || chat || controller)) mark(focus, controller ? 'working' : 'selected');
    if (canvas && focus && controller) {
      const badge = document.createElement('span');
      badge.className = 'agent-ghost progress';
      badge.textContent = '✦ ' + (partial.match(/"(?:heading|text)"\s*:\s*"([^"]*)/)?.[1] || 'Working…');
      focus.element.append(badge);
      previews.push(badge);
    }
    for (const e of pending) {
      mark(e.target, 'waiting');
      if (!canvas) continue;
      const layer = document.createElement('div');
      layer.className = 'agent-ghost';
      layer.setAttribute('aria-hidden', 'true');
      if (e.value === 'Remove widget') layer.textContent = '− Remove this widget';
      else {
        const data = JSON.parse(e.value.replace(/^Add text below\n/, ''));
        layer.textContent =
          (e.value.startsWith('Add text below') ? '+ Insert below · ' : 'Preview · ') +
          data.heading +
          '\n' +
          data.text;
        layer.style.borderColor = data.color;
      }
      e.target.element.append(layer);
      previews.push(layer);
    }
    return () => {
      for (const layer of previews) layer.remove();
      for (const n of marked) delete n.dataset.agentState;
    };
  });
</script>

<svelte:window onpointerover={track} onfocusin={track} onpointerup={track} onresize={anchor} />
<div class="aw" class:widgetAgent={canvas}>
  {#if !chat}
    <div class="dock">
      <button aria-pressed={listen} title="Point at content to get suggestions • ⌘J" onclick={toggle}>
        {listen ? heard || 'Listening' : 'Listen'}
      </button>
      <button
        class="primary"
        aria-label="Ask AI"
        class:waiting={pending.length > 0}
        class:working={!!controller}
        onclick={open}
      >
        ✦ {controller ? 'Working…' : pending.length ? pending.length + ' to review' : 'Ask AI'}
      </button>
    </div>
  {/if}
  {#if chat || inline}
    <section
      aria-label="Editing assistant"
      bind:this={box}
      class:inline
      style:top={inline ? top + 'px' : undefined}
      style:left={inline ? left + 'px' : undefined}
    >
      <header>
        <strong>✦ {chat ? 'Contentera AI' : focus?.label}</strong>
        {#if chat}<button onclick={() => (activity = !activity)}>
            {activity ? 'Chat' : 'Activity'} ({history.length})
          </button>{/if}
        <button
          aria-label="Close assistant"
          onclick={() => {
            chat = false;
            inline = false;
          }}
        >
          ×
        </button>
      </header>
      {#if chat && !activity}
        <small>
          Review before applying · <button
            aria-pressed={listen}
            onclick={() => {
              toggle();
              if (listen) chat = false;
            }}
          >
            Listen ⌘J
          </button>
        </small>
        {#if canvas}
          {#if advanced && !controller}<button
              onclick={() => {
                chat = false;
                advanced?.();
              }}
            >
              Design & layout tools
            </button>{/if}
          <details open={!pending.length}>
            <summary>
              {choices.length ? choices.length + ' widgets' : (focus?.label ?? 'Choose widgets')}
            </summary>
            <div class="list">
              {#each targets() as t (t.key)}<label>
                  <input type="checkbox" value={t.key} bind:group={choices} disabled={!!controller} />
                  {t.label}
                </label>{/each}
            </div>
          </details>
        {:else}
          <select
            aria-label="Edit field"
            disabled={!!controller}
            value={focus?.key}
            onchange={(e) => pick(targets().find((t) => t.key === e.currentTarget.value))}
          >
            {#each targets() as t (t.key)}<option value={t.key}>{t.label}</option>{/each}
          </select>
          <details>
            <summary>Publishing check</summary>{#each checks as name (name)}<button
                onclick={() => pick(targets().find((t) => t.key === name))}
              >
                Complete {name}
              </button>{:else}All required text fields are filled.{/each}
          </details>
        {/if}
      {/if}
      {#if activity && !history.length}<p>Changes you review will appear here.</p>{/if}
      {#each activity ? history : pending as entry (entry)}
        <article>
          <strong>{entry.target.label} · {entry.state}</strong>
          {#if canvas}<small>
              · {entry.value === 'Remove widget'
                ? 'Remove'
                : entry.value.startsWith('Add text below')
                  ? 'Add'
                  : 'Edit'}
            </small>{/if}
          <p>{entry.request}</p>
          <small>Before</small>{#if canvas}<WidgetReview value={entry.target.before} readonly />{:else}<p>
              {entry.target.before || 'Empty'}
            </p>{/if}
          {#if entry.state === 'Waiting'}
            {#if canvas}<WidgetReview bind:value={entry.value} />{:else}<textarea
                aria-label="Proposed change"
                rows={canvas ? 5 : 3}
                bind:value={entry.value}></textarea>{/if}
            <button
              class="primary"
              disabled={!!controller || !entry.value.trim()}
              onclick={() => decide(entry, true)}
            >
              Apply
            </button>
            <button disabled={!!controller} onclick={() => decide(entry, false)}>Decline</button>
          {:else if canvas}<WidgetReview value={entry.value} readonly />{:else}<p>{entry.value}</p>{/if}
        </article>
      {/each}
      {#if history.some((e) => e.state === 'Applied')}<button disabled={!!controller} onclick={undo}>
          ↶ Undo last change
        </button>{/if}
      <div role="status">{message}</div>
      {#if controller}
        <p>✦ Working on {focus?.label}…</p>
        {#if !canvas}<p>{partial.slice(-260)}</p>{/if}<button onclick={stop}>Stop</button><button
          onclick={() => {
            stop();
            void tick().then(() => input?.select());
          }}
        >
          Redirect
        </button>
      {:else if !activity && !focus}<p>Choose an editable text field or widget to get started.</p>
      {:else if !activity && focus}
        <div class="chips">
          {#each focus.hints as hint (hint)}<button onclick={() => run(hint)}>{hint}</button>{/each}
        </div>
        <textarea
          aria-label="Ask AI"
          bind:this={input}
          bind:value={request}
          placeholder={'Ask about ' + focus.label + '…'}></textarea>
        <footer>
          <small>⌘ / Ctrl + Enter</small>{#if jobs.length}<button onclick={() => run(request, true)}>
              Resume
            </button>{/if}<button class="primary" disabled={!request.trim()} onclick={() => run()}>
            Suggest →
          </button>
        </footer>
      {/if}
    </section>
  {/if}
</div>

<style>
  .aw {
    font: 14px/1.5 system-ui;
    color: var(--color-fg);
    text-align: left;
  }
  .dock,
  section {
    position: fixed;
    bottom: 22px;
    right: 24px;
    z-index: 55;
    background: var(--color-panel);
    border: 1px solid var(--color-line);
    box-shadow: 0 12px 44px #15102b26;
    border-radius: 20px;
    padding: 6px;
  }
  .widgetAgent .dock {
    bottom: 78px;
  }
  .dock,
  header,
  footer,
  .chips {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  section {
    width: min(374px, 94vw);
    max-height: 78dvh;
    overflow: auto;
    padding: 16px;
    display: grid;
    gap: 12px;
  }
  section.inline {
    bottom: auto;
    right: auto;
    max-height: 58dvh;
  }
  strong,
  footer small {
    margin-right: auto;
  }
  button {
    font-size: 13px;
    padding: 7px 11px;
    border-radius: 14px;
  }
  .primary {
    background: var(--color-accent);
    color: var(--color-on-accent);
  }
  .chips {
    flex-wrap: wrap;
  }
  .chips button {
    background: var(--color-page);
  }
  textarea,
  select {
    padding: 10px;
    width: 100%;
    border: 1px solid var(--color-line);
    border-radius: 12px;
  }
  article,
  .list {
    padding: 10px;
    background: var(--color-page);
    border-radius: 12px;
    overflow-wrap: anywhere;
  }
  .list {
    max-height: 126px;
    overflow: auto;
  }
  label {
    display: block;
  }
  p {
    white-space: pre-wrap;
    max-height: 130px;
    overflow: auto;
    margin: 6px 0;
  }
  small {
    color: var(--color-muted);
  }
  .waiting::before {
    content: '';
    display: inline-block;
    background: #ffcc66;
    border-radius: 50%;
    width: 8px;
    height: 8px;
    margin-right: 6px;
  }
  .working::before {
    content: '';
    display: inline-block;
    width: 12px;
    height: 12px;
    border-radius: 50%;
    border: 2px solid #fff;
    border-top-color: transparent;
    margin-right: 5px;
  }
  @media (prefers-reduced-motion: no-preference) {
    .working::before {
      animation: turn 1s linear infinite;
    }
  }
  @keyframes turn {
    to {
      transform: rotate(360deg);
    }
  }
  .dock button:first-child {
    max-width: 145px;
    white-space: nowrap;
    overflow: hidden;
    text-overflow: ellipsis;
  }
  :global([data-agent-widget][data-agent-state='working']),
  :global([data-agent-widget][data-agent-state='waiting']) {
    position: relative;
  }
  :global(.agent-ghost.progress) {
    inset: 6px auto auto 8px;
    border-radius: 14px;
    padding: 6px 10px;
    max-width: 95%;
    background: var(--color-accent);
    color: white;
  }
  :global(.agent-ghost) {
    position: absolute;
    inset: 0;
    z-index: 12;
    overflow: hidden;
    background: var(--color-panel);
    color: var(--color-fg);
    font: 500 16px/1.6 system-ui;
    white-space: pre-line;
    padding: 14px;
    border-left: 8px solid;
    pointer-events: none;
  }
  @media (prefers-reduced-motion: no-preference) {
    :global(.agent-ghost) {
      animation: arrive 0.28s ease-out;
    }
  }
  @keyframes arrive {
    from {
      opacity: 0;
      transform: translateY(6px);
    }
  }
  :global([data-agent-state]) {
    outline: 2px solid var(--color-accent);
    outline-offset: 2px;
  }
  :global([data-agent-state='waiting']) {
    outline: 2px dashed #d99524;
  }
  @media (prefers-reduced-motion: no-preference) {
    .working,
    :global([data-agent-state='working']) {
      animation: pulse 1s infinite alternate;
    }
  }
  @keyframes pulse {
    to {
      box-shadow: 0 0 0 7px #867afa44;
    }
  }
</style>
