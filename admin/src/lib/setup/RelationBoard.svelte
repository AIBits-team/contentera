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
    class="mcard"
    class:me={id === ME}
    data-node={id}
    style:left="{p.x}px"
    style:top="{p.y}px"
    style:width="{place.card.w}px"
    style:height="{place.card.h}px"
    style:--hue="var(--h-{hue})"
  >
    <div class="t"><span class="tile"><Icon name={id === ME ? 'articles' : 'data-model'} /></span><b title={nameOf(id)}>{nameOf(id)}</b></div>
    <div class="f">{fields.slice(0, 3).join(' · ') || 'No questions yet'}</div>
    <div class="ft">
      {#if id === ME}<button type="button" class="lnk" onclick={edit}>Edit form →</button>
      {:else}{count(id)} connection{count(id) === 1 ? '' : 's'}{/if}
    </div>
    <button
      type="button"
      class="plus"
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
  <label class="search find"
    ><Icon name="search" /><span class="visually-hidden">Find a collection</span><input
      type="search"
      placeholder="Find a collection"
      bind:value={search}
    /></label
  >
{/if}

<div class="board" bind:this={board} bind:clientWidth={width} style:height="{place.height}px">
  {#if width}
    <svg class="edges" aria-hidden="true">
      {#each lines as l (l.id)}
        <!-- The label is the button for the keyboard; the line is a larger target for a pointer. -->
        <!-- svelte-ignore a11y_click_events_have_key_events, a11y_no_static_element_interactions -->
        <path class="hit" d={l.d} onclick={() => (selected = l.id)} />
        <path class="ln" class:cur={l.draft} class:sel={selected === l.id} d={l.d} />
      {/each}
      {#if drag?.moved}<path class="tmp" d="M{drag.start.x} {drag.start.y}L{drag.at.x} {drag.at.y}" />{/if}
    </svg>
    {@render card(ME, 'blue', draft.questions.map((q) => q.label.trim() || 'Untitled'))}
    {#each shown as c, i (c.name)}
      {@render card(c.name, HUES[i % HUES.length], c.fields.map((f) => pretty(f.name)))}
    {/each}
    {#each lines as l (l.id)}
      <button
        type="button"
        class="elab"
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
<p class="hint" role="status">
  {#if pending}Connecting from {nameOf(pending)}. Tap another card’s + to finish, or press Esc to cancel.
  {:else if !collections.length}There is nothing to connect to yet. Create this collection first, then add another.
  {:else if search.trim() && !shown.length}No collection matches “{search.trim()}”.
  {:else}Select a line or its label to edit the connection.{/if}
</p>

<section class="panel insp" aria-label="Connections">
  <div>
    <h2 bind:this={heading} tabindex="-1">Connections from {meName}</h2>
    {#if draft.links.length}
      <ul class="cl">
        {#each draft.links as l (l.key)}
          <li>
            <button type="button" aria-pressed={selected === String(l.key)} onclick={() => (selected = String(l.key))}>
              <Icon name={l.outgoing ? 'chevron-right' : 'chevron-left'} /><span>{nameOf(l.other)}</span><em>{l.label.trim() || LINK_KINDS[l.kind]}</em>
            </button>
          </li>
        {/each}
      </ul>
    {:else}<p class="muted">No connections yet. Drag the + on {meName} onto another card.</p>{/if}
  </div>
  {#if link}
    <div class="fld">
      <h2>Edit connection</h2>
      <p class="muted">{nameOf(current!.a)} → {nameOf(current!.b)}</p>
      <div>
        <label class="lbl" for="link-kind">Relationship</label>
        <select
          class="in"
          id="link-kind"
          value={link.kind}
          aria-describedby="link-means"
          onchange={(e) => change(link.key, { kind: e.currentTarget.value as LinkKind })}
        >
          {#each Object.entries(LINK_KINDS) as [kind, text] (kind)}<option value={kind}>{text}</option>{/each}
        </select>
        <p class="muted small" id="link-means">{meaning(link)}</p>
      </div>
      <div>
        <label class="lbl" for="link-label">Label</label>
        <input
          class="in"
          id="link-label"
          bind:this={labelInput}
          value={link.label}
          placeholder="For example, Written by"
          autocomplete="off"
          aria-invalid={problems[link.key] ? 'true' : undefined}
          aria-describedby={problems[link.key] ? 'link-err' : undefined}
          oninput={(e) => change(link.key, { label: e.currentTarget.value })}
        />
        {#if problems[link.key]}<p class="err" id="link-err">{problems[link.key]}</p>{/if}
      </div>
      <div class="row">
        <button type="button" class="btn" onclick={() => drop(link.key)}><Icon name="delete" /> Remove</button>
        <button type="button" class="btn pri" onclick={() => (selected = '')}>Done</button>
      </div>
    </div>
  {:else if current}
    <div>
      <h2>{current.label}</h2>
      <p class="muted">{nameOf(current.a)} → {nameOf(current.b)}</p>
      <p class="muted">This connection is already in use. You can change it in Collections once you finish here.</p>
    </div>
  {:else}
    <div>
      <h2>Edit a connection</h2>
      <p class="muted">Select a line or a connection to change its relationship or label.</p>
    </div>
  {/if}
</section>
