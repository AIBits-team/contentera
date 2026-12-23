<!-- The relationship map: the new collection, the ones that exist, and the lines between them. -->
<script lang="ts">
  import { tick } from 'svelte';
  import type { Collection } from '#lib/api/index.ts';
  import Icon from '#lib/components/Icon.svelte';
  import { connector, layout, type Point } from './board.ts';
  import { displayName, displayNameOf } from '#lib/collection-name.ts';
  import { LINK_KINDS, newLink, pretty, storedOnOther, type Draft, type Link, type LinkKind } from './draft.ts';

  interface Props {
    draft: Draft;
    /** The typed collections: only those can be connected. */
    collections: readonly Collection[];
    problems: Record<number, string>;
    add: (link: Link) => void;
    change: (key: number, patch: Partial<Link>) => void;
    remove: (key: number) => void;
    edit: () => void;
    tell: (message: string) => void;
  }
  let { draft, collections, problems, add, change, remove, edit, tell }: Props = $props();

  /** Never a collection name: those are lower case. */
  const ME = '@new';
  const HUES = ['orange', 'blue', 'green', 'purple', 'pink'];
  const MANY = 6;

  let width = $state(0);
  let board = $state<HTMLDivElement>();
  let search = $state('');
  let selected = $state('');
  let pending = $state('');
  let drag = $state<{ from: string; start: Point; at: Point; moved: boolean } | null>(null);
  let labelInput = $state<HTMLInputElement>();
  let heading = $state<HTMLHeadingElement>();

  const meName = $derived(draft.name.trim() || 'New collection');
  const nameOf = (id: string) => (id === ME ? meName : displayNameOf(id, collections));
  const isLinked = (name: string) => draft.links.some((l) => l.other === name);
  /** Connected ones first, so their lines stay short. */
  const shown = $derived(
    collections
      .filter((c) => displayName(c).toLowerCase().includes(search.trim().toLowerCase()) || isLinked(c.name))
      .toSorted((a, b) => Number(isLinked(b.name)) - Number(isLinked(a.name)))
  );
  const place = $derived(layout(shown.length, width));
  const centre = $derived(new Map<string, Point>([[ME, place.me], ...shown.map((c, i): [string, Point] => [c.name, place.others[i]])]));

  interface Edge {
    id: string;
    a: string;
    b: string;
    label: string;
    draft?: Link;
  }
  const edges = $derived.by(() => {
    const all: Edge[] = [
      ...collections.flatMap((c) =>
        (c.relations ?? [])
          .filter((r) => r.target !== c.name)
          .map((r) => ({ id: `${c.name}.${r.name}`, a: c.name, b: r.target, label: pretty(r.name) }))
      ),
      ...draft.links.map((l) => ({
        id: String(l.key),
        a: l.outgoing ? ME : l.other,
        b: l.outgoing ? l.other : ME,
        label: l.label.trim() || LINK_KINDS[l.kind],
        draft: l
      }))
    ];
    return all;
  });
  /** Several lines between the same two cards run side by side. */
  const lines = $derived.by(() => {
    const pairs: Record<string, number> = {};
    return edges.flatMap((e) => {
      const a = centre.get(e.a);
      const b = centre.get(e.b);
      if (!a || !b) return [];
      const pair = [e.a, e.b].sort().join(' ');
      const n = (pairs[pair] = (pairs[pair] ?? -1) + 1);
      const shift = n ? Math.ceil(n / 2) * (n % 2 ? 1 : -1) * 30 : 0;
      return [{ ...e, ...connector(a, b, place.card, width, shift) }];
    });
  });
  const count = (name: string) => edges.filter((e) => e.a === name || e.b === name).length;
  const current = $derived(edges.find((e) => e.id === selected));
  const link = $derived(current?.draft);

  function connect(a: string, b: string) {
    pending = '';
    if (a !== ME && b !== ME) {
      tell(`Connect one of them to ${meName}. Existing collections are connected in Collections.`);
      return;
    }
    const other = a === ME ? b : a;
    const existing = draft.links.find((l) => l.other === other);
    if (existing) {
      selected = String(existing.key);
      tell('Those two are already connected.');
      return;
    }
    const next = newLink(other, a === ME);
    add(next);
    selected = String(next.key);
    tell(`Connected ${nameOf(a)} to ${nameOf(b)}.`);
    void tick().then(() => labelInput?.focus({ preventScroll: true }));
  }

  function tap(id: string) {
    if (!pending) pending = id;
    else if (pending === id) pending = '';
    else connect(pending, id);
  }

  function point(e: PointerEvent): Point {
    const r = board!.getBoundingClientRect();
    return { x: e.clientX - r.left, y: e.clientY - r.top };
  }
  function start(e: PointerEvent, id: string) {
    if (!e.isPrimary || e.button !== 0) return;
    (e.currentTarget as HTMLElement).setPointerCapture(e.pointerId);
    drag = { from: id, start: point(e), at: point(e), moved: false };
  }
  function move(e: PointerEvent) {
    if (!drag || !e.isPrimary) return;
    drag.at = point(e);
    if (Math.hypot(drag.at.x - drag.start.x, drag.at.y - drag.start.y) > 6) drag.moved = true;
  }
  function end(e: PointerEvent) {
    if (!drag || !e.isPrimary) return;
    const { from, moved } = drag;
    drag = null;
    if (!moved) return tap(from);
    const to = document.elementFromPoint(e.clientX, e.clientY)?.closest<HTMLElement>('[data-node]')?.dataset.node;
    if (to && to !== from) connect(from, to);
    else tell('Drop the line on another card to connect.');
  }

  async function drop(key: number) {
    selected = '';
    remove(key);
    await tick();
    heading?.focus();
  }

  /** What the choice means in the editors' own forms. */
  function meaning(l: Link): string {
    const other = nameOf(l.other);
    if (storedOnOther(l)) return `Each entry in ${other} can choose one entry from ${meName}. This adds a question to ${other}.`;
    if (l.kind === 'many_to_many') return `Each entry in ${meName} can choose any number of entries from ${other}.`;
    if (l.kind === 'one_to_one') return `Each entry in ${meName} can choose one entry from ${other}, and each can be chosen only once.`;
    return `Each entry in ${meName} can choose one entry from ${other}.`;
  }

  const headingClass = 'mx-0 mt-0 mb-3 font-display text-body font-semibold wrap-anywhere outline-none';
  const lblClass = 'mx-0 mt-0 mb-1.5 block text-sm font-semibold wrap-anywhere text-fg';
</script>

<svelte:window
  onkeydown={(e) => {
    if (e.key !== 'Escape') return;
    if (pending) pending = '';
    else selected = '';
  }}
/>

{#snippet card(id: string, hue: string, fields: readonly string[])}
  {@const p = centre.get(id)!}
  <div
    class="absolute z-2 grid -translate-x-1/2 -translate-y-1/2 content-between rounded-[16px] border border-line bg-panel px-4 py-3.5 max-[900px]:p-3 [&.me]:border-accent [&.me]:shadow-[0_0_0_4px_color-mix(in_oklab,var(--color-accent),transparent_84%),var(--shadow-raised)]"
    class:me={id === ME}
    data-node={id}
    style:left="{p.x}px"
    style:top="{p.y}px"
    style:width="{place.card.w}px"
    style:height="{place.card.h}px"
    style:--hue="var(--color-hue-{hue})"
  >
    <div class="flex min-w-0 items-center gap-2.5"><span class="row-span-2 grid size-8 flex-none place-items-center rounded-[9px] bg-[color-mix(in_oklab,var(--hue),transparent_86%)] text-(--hue) [&_.icon]:size-4.5"><Icon name={id === ME ? 'articles' : 'data-model'} /></span><b class="truncate text-md font-semibold" title={nameOf(id)}>{nameOf(id)}</b></div>
    <div class="min-w-0 truncate text-sm text-muted">{fields.slice(0, 3).join(' · ') || 'No questions yet'}</div>
    <div class="min-w-0 border-t border-line-soft pt-2 text-sm text-muted">
      {#if id === ME}<button type="button" class="rounded-[6px] border-0 bg-transparent p-0 text-sm font-semibold text-link no-underline hover:bg-transparent hover:underline" onclick={edit}>Edit form →</button>
      {:else}{count(id)} connection{count(id) === 1 ? '' : 's'}{/if}
    </div>
    <button
      type="button"
      class="absolute top-[calc(50%_-_14px)] -right-3.5 grid size-7 min-w-0 cursor-crosshair touch-none place-items-center rounded-full border-2 border-panel bg-accent p-0 text-white before:absolute before:-inset-2 before:rounded-[50%] hover:bg-accent-active [&_.icon]:size-3.5 [&_.icon]:stroke-[2.6] [&.pending]:shadow-[0_0_0_5px_color-mix(in_oklab,var(--color-accent),transparent_60%)]"
      class:pending={pending === id}
      aria-label="Connect {nameOf(id)} to another collection"
      aria-pressed={pending === id}
      onpointerdown={(e) => start(e, id)}
      onpointermove={move}
      onpointerup={end}
      onpointercancel={() => (drag = null)}
      onclick={(e) => {
        if (e.detail === 0) tap(id); // the keyboard; a pointer ends in pointerup
      }}><Icon name="add" /></button
    >
  </div>
{/snippet}

{#if collections.length > MANY}
  <label class="relative mb-3 block w-65 max-w-full max-[600px]:w-full [&_.icon]:absolute [&_.icon]:top-3 [&_.icon]:left-3 [&_.icon]:size-4.5"
    ><Icon name="search" /><span class="sr-only">Find a collection</span><input class="h-10.5 w-full rounded-md py-0 pr-3.5 pl-9.5 text-control placeholder:text-muted placeholder:opacity-100"
      type="search"
      placeholder="Find a collection"
      bind:value={search}
    /></label
  >
{/if}

<div class="board relative touch-pan-y overflow-hidden rounded-lg border border-line-soft select-none [background:radial-gradient(var(--color-line)_1px,transparent_1.5px)_0_0_/_22px_22px_var(--color-panel)]" bind:this={board} bind:clientWidth={width} style:height="{place.height}px">
  {#if width}
    <svg class="absolute inset-0 size-full fill-none" aria-hidden="true">
      {#each lines as l (l.id)}
        <!-- The label is the button for the keyboard; the line is a larger target for a pointer. -->
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <path class="hit [pointer-events:stroke] cursor-pointer stroke-transparent stroke-18" d={l.d} onclick={() => (selected = l.id)} />
        <path class="pointer-events-none stroke-line stroke-2 [stroke-linecap:round] [&.cur]:stroke-accent [&.cur]:stroke-[2.5] [&.sel]:stroke-4" class:cur={l.draft} class:sel={selected === l.id} d={l.d} />
      {/each}
      {#if drag?.moved}<path class="stroke-accent stroke-[2.5] [stroke-dasharray:6_6]" d="M{drag.start.x} {drag.start.y}L{drag.at.x} {drag.at.y}" />{/if}
    </svg>
    {@render card(ME, 'blue', draft.questions.map((q) => q.label.trim() || 'Untitled'))}
    {#each shown as c, i (c.name)}
      {@render card(c.name, HUES[i % HUES.length], c.fields.map((f) => pretty(f.name)))}
    {/each}
    {#each lines as l (l.id)}
      <button
        type="button"
        class="absolute z-3 h-6.5 max-w-37.5 -translate-x-1/2 -translate-y-1/2 truncate rounded-pill px-2.5 py-0 text-xs font-semibold [&.cur]:border-accent [&.cur]:text-link [&.sel]:border-accent [&.sel]:bg-accent [&.sel]:text-white"
        class:cur={l.draft}
        class:sel={selected === l.id}
        aria-pressed={selected === l.id}
        aria-label="{l.label}: {nameOf(l.a)} to {nameOf(l.b)}"
        style:left="{l.middle.x}px"
        style:top="{l.middle.y}px"
        onclick={() => (selected = l.id)}>{l.label}</button
      >
    {/each}
  {/if}
</div>
<p class="mx-0.5 mt-3 mb-0 text-muted" role="status">
  {#if pending}Connecting from {nameOf(pending)}. Tap another card’s + to finish, or press Esc to cancel.
  {:else if !collections.length}There is nothing to connect to yet. Create this collection first, then add another.
  {:else if search.trim() && !shown.length}No collection matches “{search.trim()}”.
  {:else}Select a line or its label to edit the connection.{/if}
</p>

<section class="mt-5 grid min-w-0 grid-cols-[1fr_1fr] gap-7 rounded-lg border border-line-soft bg-panel p-6 max-lg:grid-cols-[1fr] max-[600px]:p-4.5" aria-label="Connections">
  <div class="min-w-0">
    <h2 class={headingClass} bind:this={heading} tabindex="-1">Connections from {meName}</h2>
    {#if draft.links.length}
      <ul class="m-0 grid list-none gap-2 p-0 [&_.icon]:size-4">
        {#each draft.links as l (l.key)}
          <li>
            <button class="flex w-full items-center gap-2.5 rounded-md border border-line-soft bg-row px-3 py-2.5 text-left aria-pressed:border-accent aria-pressed:bg-selected" type="button" aria-pressed={selected === String(l.key)} onclick={() => (selected = String(l.key))}>
              <Icon name={l.outgoing ? 'chevron-right' : 'chevron-left'} /><span>{nameOf(l.other)}</span><em class="ml-auto text-sm wrap-anywhere not-italic">{l.label.trim() || LINK_KINDS[l.kind]}</em>
            </button>
          </li>
        {/each}
      </ul>
    {:else}<p class="m-0 text-muted">No connections yet. Drag the + on {meName} onto another card.</p>{/if}
  </div>
  {#if link}
    <div class="grid min-w-0 gap-3.5">
      <h2 class="m-0 font-display text-body font-semibold wrap-anywhere outline-none">Edit connection</h2>
      <p class="m-0 text-muted">{nameOf(current!.a)} → {nameOf(current!.b)}</p>
      <div>
        <label class={lblClass} for="link-kind">Relationship</label>
        <select
          class="h-11 w-full rounded-md py-0 pr-2 pl-3.5 text-control placeholder:text-muted placeholder:opacity-100"
          id="link-kind"
          value={link.kind}
          aria-describedby="link-means"
          onchange={(e) => change(link.key, { kind: e.currentTarget.value as LinkKind })}
        >
          {#each Object.entries(LINK_KINDS) as [kind, text] (kind)}<option value={kind}>{text}</option>{/each}
        </select>
        <p class="mx-0 mt-1.5 mb-0 text-sm text-muted" id="link-means">{meaning(link)}</p>
      </div>
      <div>
        <label class={lblClass} for="link-label">Label</label>
        <input
          class="h-11 w-full rounded-md px-3.5 py-0 text-control placeholder:text-muted placeholder:opacity-100"
          id="link-label"
          bind:this={labelInput}
          value={link.label}
          placeholder="For example, Written by"
          autocomplete="off"
          aria-invalid={problems[link.key] ? 'true' : undefined}
          aria-describedby={problems[link.key] ? 'link-err' : undefined}
          oninput={(e) => change(link.key, { label: e.currentTarget.value })}
        />
        {#if problems[link.key]}<p class="mx-0 mt-1.5 mb-0 text-sm text-danger" id="link-err">{problems[link.key]}</p>{/if}
      </div>
      <div class="flex flex-wrap gap-2.5">
        <button type="button" class="inline-flex h-11 items-center justify-center gap-2 rounded-pill border border-line bg-panel px-5 py-0 font-semibold whitespace-nowrap text-fg no-underline hover:not-disabled:bg-page [&_.icon]:size-4.5" onclick={() => drop(link.key)}><Icon name="delete" /> Remove</button>
        <button type="button" class="inline-flex h-11 items-center justify-center gap-2 rounded-pill border border-accent bg-accent px-5 py-0 font-semibold whitespace-nowrap text-white no-underline hover:not-disabled:bg-accent-active [&_.icon]:size-4.5" onclick={() => (selected = '')}>Done</button>
      </div>
    </div>
  {:else if current}
    <div class="min-w-0">
      <h2 class={headingClass}>{current.label}</h2>
      <p class="m-0 text-muted">{nameOf(current.a)} → {nameOf(current.b)}</p>
      <p class="m-0 text-muted">This connection is already in use. You can change it in Collections once you finish here.</p>
    </div>
  {:else}
    <div class="min-w-0">
      <h2 class={headingClass}>Edit a connection</h2>
      <p class="m-0 text-muted">Select a line or a connection to change its relationship or label.</p>
    </div>
  {/if}
</section>
