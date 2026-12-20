<script lang="ts">
  import { beforeNavigate } from '$app/navigation';
  import { untrack } from 'svelte';
  import { api, describeError, type Item } from '../api';
  import { library } from '../studio/media';
  import { imageSource } from '../studio/content';
  import Dialog from '../components/kit/Dialog.svelte';
  import Board from './Board.svelte';
  import Page from './Page.svelte';
  import Assistant from './Assistant.svelte';
  import {
    collection,
    summary,
    parseSite,
    makePage,
    kinds,
    section,
    unreachable,
    type Site,
    type Block,
    type Kind
  } from './site';
  import { loadSite, saveSite, checkCurrent, snapshots, type Loaded } from './storage';
  let {
    initial,
    initialSite,
    name,
    close
  }: { initial: Loaded | null; initialSite: Site; name: string; close: () => void } = $props();
  let site = $state.raw(untrack(() => initialSite)),
    loaded = $state.raw(untrack(() => initial)),
    past = $state.raw<Site[]>([]);
  let view = $state<'board' | 'editor' | 'test'>('board'),
    origin = $state<'board' | 'editor'>('board'),
    start = 0;
  let history = $state<number[]>([]),
    index = $state(0),
    part = $state(0),
    phone = $state(false),
    drag = -1;
  let dialog = $state(''),
    panel = $state(''),
    error = $state(''),
    notice = $state(''),
    busy = $state(false);
  let source = $state(0),
    link = $state(-1),
    dest = $state(''),
    label = $state(''),
    path = $state(''),
    title = $state(''),
    preview = $state(0);
  let images = $state<Item[]>([]),
    versions = $state.raw<Awaited<ReturnType<typeof snapshots>>>([]);
  const page = $derived(site.pages[index]),
    current = $derived(page.blocks[part]);
  const dirty = $derived(!loaded || JSON.stringify(site) !== JSON.stringify(loaded.site));
  const pending = $derived(loaded && (!loaded.published || loaded.version > 0));
  beforeNavigate((n) => {
    if (busy || (dirty && !window.confirm('Leave without saving your website changes?'))) n.cancel();
  });
  function exit() {
    if (!dirty || window.confirm('Discard unsaved changes and return to websites?')) close();
  }
  function apply(next: Site, merge = false) {
    if (busy) return;
    try {
      const checked = parseSite(next);
      if (!merge) past = [...past.slice(-29), site];
      site = checked;
      normalize();
      error = '';
      dialog = '';
      notice = '';
    } catch (e) {
      error = String(e);
    }
  }
  function normalize() {
    index = Math.max(0, Math.min(index, site.pages.length - 1));
    part = Math.min(part, page.blocks.length - 1);
  }
  function change(edit: (s: Site) => void) {
    const next = parseSite(site);
    edit(next);
    apply(next);
  }
  function undo() {
    const prev = past.at(-1);
    if (prev) {
      past = past.slice(0, -1);
      site = prev;
      normalize();
      notice = 'Undone';
      error = '';
    }
  }
  async function task(fn: () => Promise<void>) {
    if (busy) return;
    busy = true;
    error = '';
    notice = '';
    try {
      await fn();
    } catch (e) {
      error = e instanceof Error ? e.message : describeError(e);
    } finally {
      busy = false;
    }
  }
  function save() {
    void task(async () => {
      loaded = await saveSite(site, name, loaded);
      site = loaded.site;
      normalize();
      notice = 'Draft saved';
    });
  }
  function publish() {
    void task(async () => {
      if (!loaded || dirty || !loaded.canPublish) return;
      await checkCurrent(loaded);
      await api.transitionItem(collection, loaded.id, 'publish', loaded.version);
      loaded = await loadSite(loaded.id);
      site = loaded.site;
      dialog = '';
      notice = 'Published';
    });
  }
  function edit(i: number) {
    index = i;
    part = 0;
    view = 'editor';
    panel = '';
  }
  function openPage(i = -1) {
    source = i;
    title = i < 0 ? '' : site.pages[i].name;
    path = i < 0 ? '' : site.pages[i].path;
    dialog = 'page';
    error = '';
  }
  function submitPage() {
    const next = parseSite(site);
    if (source < 0) {
      const p = makePage(title.trim(), path.trim(), next.pages.length);
      next.pages.push(p);
      next.pages[index].links.push({ label: title.trim(), to: p.id });
    } else {
      next.pages[source].name = title.trim();
      next.pages[source].path = path.trim();
    }
    apply(next);
    if (!error && source < 0) index = next.pages.length - 1;
  }
  function connect(i: number, j = -1, to?: string) {
    source = i;
    link = j;
    const p = site.pages[i];
    label = p.links[j]?.label ?? 'Learn more';
    dest = to ?? p.links[j]?.to ?? site.pages.find((q) => q.id !== p.id)?.id ?? '';
    dialog = 'link';
    error = '';
  }
  function submitLink() {
    change((s) => {
      const links = s.pages[source].links;
      links[link < 0 ? links.length : link] = { label: label.trim(), to: dest };
    });
  }
  function move(i: number, j: number) {
    if (i < 0 || j < 0 || j >= page.blocks.length || i === j) return;
    change((s) => {
      const blocks = s.pages[index].blocks;
      blocks.splice(j, 0, blocks.splice(i, 1)[0]);
    });
    part = j;
  }
  function update(i: number, b: Block, merge = false) {
    const next = parseSite(site);
    next.pages[index].blocks[i] = b;
    apply(next, merge);
  }
  function add(kind: Kind) {
    change((s) => s.pages[index].blocks.push(section(kind)));
    part = page.blocks.length - 1;
  }
  function test() {
    origin = view === 'board' ? 'board' : 'editor';
    start = index;
    history = [];
    if (origin === 'board') index = 0;
    part = 0;
    view = 'test';
    panel = '';
  }
  function media() {
    void task(async () => {
      images = (
        await api.listItems(library, { limit: 24, fields: ['id', 'thumbnail', 'filename'], sort: ['-created_at'] })
      ).data;
      dialog = 'image';
    });
  }
  function showHistory() {
    void task(async () => {
      if (loaded) versions = await snapshots(loaded.id);
      dialog = 'history';
    });
  }
</script>

<div class="studio">
  <header>
    <button class="brand" onclick={exit} aria-label="Back to websites">C</button>
    {#if view === 'editor'}<button
        onclick={() => {
          view = 'board';
          part = 0;
          panel = '';
        }}
      >
        ← Map
      </button>{/if}
    <b class="name">{view === 'board' ? name : page.name}</b>
    <small class="wide">{dirty ? 'Unsaved' : pending ? 'Draft saved' : 'Published'}</small>
    <div class="actions">
      {#if view === 'test'}
        <button
          onclick={() => {
            index = start;
            view = origin;
          }}
        >
          Exit preview
        </button>
      {:else}
        <button disabled={!past.length || busy} onclick={undo} aria-label="Undo">↶</button>
        {#if loaded}<button class="wide" disabled={busy} onclick={showHistory}>History</button>{/if}
        <button disabled={busy} onclick={test}>▷ Test flow</button>
        {#if dirty}<button class="primary" disabled={busy} onclick={save}>Save draft</button>
        {:else if pending}<button
            class="primary"
            disabled={busy}
            onclick={() => {
              preview = 0;
              dialog = 'review';
            }}
          >
            Review
          </button>
        {:else if loaded}<a href={'/sites/' + loaded.id} target="_blank" rel="noreferrer">Public site ↗</a>{/if}
      {/if}
    </div>
  </header>
  {#if error && !dialog}<div class="error" role="alert">
      {error}<button onclick={() => (error = '')}>Dismiss</button>
    </div>{/if}
  {#if busy || notice}<div class="notice" role="status">{busy ? 'Working…' : notice}</div>{/if}
  <div inert={busy} class="stage">
    {#if view === 'board'}
      <Board
        {site}
        current={index}
        pick={(i) => (index = i)}
        open={edit}
        settings={openPage}
        {connect}
        move={(i, x, y) =>
          change((s) => {
            s.pages[i].x = x;
            s.pages[i].y = y;
          })}
      />
      <div class="bar">
        <div class="wide">
          <strong>Website flow</strong><small>
            {site.pages.length} pages · Drag cards to arrange, drag + to connect
          </small>
        </div>
        <select aria-label="Current page" bind:value={index}>
          {#each site.pages as p, i (i)}<option value={i}>{p.name}</option>{/each}
        </select>
        <button onclick={() => connect(index)}>Connect</button>
        <button onclick={() => edit(index)}>Edit page</button>
        <button class="primary" onclick={() => openPage()}>＋ Page</button>
      </div>
      <Assistant {site} scope={null} {apply} add={() => openPage()} />
    {:else if view === 'editor'}
      <div class="work">
        <aside class:open={panel === 'ai'}>
          <button class="mobile" onclick={() => (panel = '')}>Close</button>
          <Assistant {site} scope={{ page: page.id, index: part }} {apply} add={() => openPage()} />
        </aside>
        <div class="canvas">
          <div class="tools">
            <button class="mobile" onclick={() => (panel = 'ai')}>✦ AI</button>
            <button onclick={() => (dialog = 'section')}>＋ Section</button>
            <small class="wide">Click text to edit directly</small>
            <button aria-pressed={phone} onclick={() => (phone = !phone)}>{phone ? 'Desktop' : 'Phone'}</button>
            <button class="mobile" onclick={() => (panel = 'style')}>Design</button>
          </div>
          <Page
            {page}
            {index}
            active={part}
            select={(i) => (part = i)}
            {update}
            {phone}
            editLink={(i) => connect(index, i)}
          />
        </div>
        <aside class:open={panel === 'style'}>
          <button class="mobile" onclick={() => (panel = '')}>Close</button>
          <strong>Layers</strong>
          {#each page.blocks as b, i (i)}
            <div class="layer" class:chosen={part === i}>
              <button
                draggable="true"
                ondragstart={(e) => {
                  drag = i;
                  e.dataTransfer?.setData('text/plain', String(i));
                }}
                ondragover={(e) => e.preventDefault()}
                ondrop={(e) => {
                  e.preventDefault();
                  move(drag, i);
                }}
                ondragend={() => (drag = -1)}
                onclick={() => (part = i)}
              >
                ⠿ {b.kind}
              </button>
              <button aria-label={'Move section ' + (i + 1) + ' up'} disabled={!i} onclick={() => move(i, i - 1)}>
                ↑
              </button>
              <button
                aria-label={'Move section ' + (i + 1) + ' down'}
                disabled={i === page.blocks.length - 1}
                onclick={() => move(i, i + 1)}
              >
                ↓
              </button>
            </div>
          {/each}
          <hr />
          <strong>{current.kind} settings</strong>
          <label>
            Background<input
              type="color"
              value={current.color}
              onchange={(e) => update(part, { ...current, color: e.currentTarget.value })}
            />
          </label>
          {#if current.kind === 'Hero'}
            <button disabled={busy} onclick={media}>Choose cover</button>
            {#if current.image}<button onclick={() => update(part, { ...current, image: '' })}>
                Default cover
              </button>{/if}
          {/if}
          <button
            disabled={page.blocks.length === 1}
            onclick={() => change((s) => s.pages[index].blocks.splice(part, 1))}
          >
            Remove section
          </button>
          <hr />
          <strong>Page actions</strong>
          {#each page.links as l, i (i)}<button onclick={() => connect(index, i)}>
              {l.label} → {site.pages.find((p) => p.id === l.to)?.name}
            </button>{/each}
          <button onclick={() => connect(index)}>＋ Link</button>
          <small>
            The first action appears on the first section. A newsletter section can show the second action.
          </small>
        </aside>
      </div>
    {:else}
      <div class="visit">
        <div class="tools">
          <button
            disabled={!history.length}
            onclick={() => {
              index = history.at(-1)!;
              history = history.slice(0, -1);
            }}
          >
            ← Back
          </button>
          <small>{[...history, index].map((i) => site.pages[i].name).join(' → ')}</small>
          <button
            onclick={() => {
              index = 0;
              history = [];
            }}
          >
            Start over
          </button>
        </div>
        <Page
          {page}
          {index}
          follow={(id) => {
            history = [...history, index];
            index = site.pages.findIndex((p) => p.id === id);
            document.querySelector('.visit')?.scrollTo(0, 0);
          }}
        />
      </div>
    {/if}
  </div>
</div>
{#if dialog}
  <Dialog
    open
    title={{
      page: source < 0 ? 'Add a connected page' : 'Page settings',
      link: 'Connect from ' + site.pages[source]?.name,
      section: 'Add a section',
      image: 'Choose a cover',
      review: 'Review website',
      history: 'Revision history'
    }[dialog] ?? 'Website'}
    size={dialog === 'review' ? 'lg' : 'md'}
    onclose={() => {
      if (!busy) {
        dialog = '';
        error = '';
      }
    }}
  >
    {#if error}<p role="alert">{error}</p>{/if}
    {#if dialog === 'page'}
      <label>Page name<input maxlength="60" bind:value={title} /></label>
      <label>Page path<input placeholder="/about" disabled={source === 0} bind:value={path} /></label>
      {#if source < 0}<p>Add a link from {page.name}.</p>{/if}
      <button class="primary" onclick={submitPage}>{source < 0 ? 'Create page' : 'Save settings'}</button>
      {#if source > 0}<button
          onclick={() => {
            const id = site.pages[source].id;
            change((s) => {
              s.pages.splice(source, 1);
              for (const p of s.pages) p.links = p.links.filter((l) => l.to !== id);
            });
          }}
        >
          Remove page and its links
        </button>{/if}
    {:else if dialog === 'link'}
      {#if link < 0}{#each site.pages[source].links as l, i (i)}<button onclick={() => connect(source, i)}>
            {l.label} → {site.pages.find((p) => p.id === l.to)?.name}
          </button>{/each}{/if}
      <label>Button or action<input maxlength="60" bind:value={label} /></label>
      <label>
        Destination<select bind:value={dest}>
          {#each site.pages as p, i (i)}{#if source !== i}<option value={p.id}>{p.name}</option>{/if}{/each}
        </select>
      </label>
      {#if !dest}<p>Create another page first.</p>{/if}
      <button class="primary" disabled={!dest} onclick={submitLink}>
        {link < 0 ? 'Add connection' : 'Update link'}
      </button>
      {#if link >= 0}<button onclick={() => change((s) => s.pages[source].links.splice(link, 1))}>
          Remove link
        </button>{/if}
    {:else if dialog === 'section'}
      {#each kinds as kind, k (k)}<button onclick={() => add(kind)}>{kind}</button>{/each}
    {:else if dialog === 'image'}
      <p>Recent library images. Visitors need public read access to the selected image.</p>
      {#each images as image, k (k)}{#if imageSource(image.thumbnail)}<button
            onclick={() => update(part, { ...current, image: image.id })}
          >
            <img src={image.thumbnail} width="92" alt={String(image.filename)} />
          </button>{/if}{:else}<p>No images available.</p>{/each}
    {:else if dialog === 'history'}
      <p>Restore a snapshot to the canvas. Save and publish separately.</p>
      {#each versions as rev, k (k)}<button onclick={() => apply(rev.site)}>
          {rev.action} · {new Date(rev.at).toLocaleString()}
        </button>{:else}<p>No restorable snapshots available.</p>{/each}
    {:else if dialog === 'review' && loaded}
      <p>
        Publishing replaces all pages and routes together. The public role needs read access to this published
        website.
      </p>
      {#each unreachable(site) as p, k (k)}<p>Not reachable from Home · {p.name}</p>{/each}
      {#if loaded.published}<ul>
          {#each summary(loaded.published, site) as change, k (k)}<li>{change}</li>{/each}
        </ul>{/if}
      <select aria-label="Review page" bind:value={preview}>
        {#each site.pages as p, i (i)}<option value={i}>{p.name}</option>{/each}
      </select>
      <div class="compare">
        {#if loaded.published}
          {@const before = loaded.published.pages.findIndex((p) => p.id === site.pages[preview].id)}
          {#if before >= 0}<div>
              <b>Published</b><Page page={loaded.published.pages[before]} index={before} />
            </div>{/if}
        {/if}
        <div><b>Saved draft</b><Page page={site.pages[preview]} index={preview} /></div>
      </div>
      {#if loaded.canPublish}<button class="primary" disabled={busy} onclick={publish}>
          Publish website
        </button>{:else}<p>A publisher can approve this website.</p>{/if}
    {/if}
  </Dialog>
{/if}

<style>
  .studio {
    height: 100dvh;
    display: flex;
    flex-direction: column;
    background: var(--bg);
  }
  header,
  .bar,
  .tools,
  .actions,
  .layer {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  header {
    padding: 13px 21px;
    background: var(--surface);
    border-bottom: 1px solid var(--border);
  }
  .name {
    overflow: hidden;
    text-overflow: ellipsis;
    white-space: nowrap;
  }
  .brand {
    background: var(--accent);
    color: var(--bg);
    font-weight: 800;
    font-size: 20px;
    padding: 6px 12px;
  }
  .actions {
    margin-left: auto;
  }
  .stage,
  .canvas {
    background-image: radial-gradient(color-mix(in srgb, var(--text-muted) 23%, transparent) 1px, transparent 1px);
    background-size: 17px 17px;
  }
  .stage {
    position: relative;
    flex: 1;
    min-height: 0;
    overflow: hidden;
  }
  .bar {
    position: absolute;
    left: 20px;
    right: 20px;
    top: 14px;
    pointer-events: none;
  }
  .bar > * {
    pointer-events: auto;
  }
  .bar .wide {
    margin-right: auto;
  }
  .bar strong {
    font-size: 20px;
  }
  .bar select {
    width: auto;
    max-width: 170px;
    min-width: 0;
  }
  .bar button {
    white-space: nowrap;
  }
  .work {
    display: grid;
    grid-template-columns: minmax(260px, 23%) minmax(0, 1fr) 238px;
    height: 100%;
  }
  aside {
    background: var(--surface);
    padding: 18px;
    overflow: auto;
    border: 1px solid var(--border);
  }
  aside label {
    display: block;
    margin-block: 12px;
  }
  aside > button {
    font-size: 13px;
    width: 100%;
    margin: 5px 0;
    white-space: normal;
    overflow-wrap: anywhere;
  }
  .layer {
    margin: 6px 0;
    padding: 3px;
    border: 1px solid var(--border);
    border-radius: 8px;
  }
  .layer button {
    padding: 4px;
    font-size: 13px;
    border: 0;
    background: transparent;
  }
  .layer button:first-child {
    margin-right: auto;
    cursor: grab;
  }
  .chosen {
    border-color: var(--accent);
    background: var(--surface-2);
  }
  hr {
    border: 0;
    border-top: 1px solid var(--border);
    margin: 18px 0;
  }
  input[type='color'] {
    width: 100%;
    height: 38px;
    padding: 4px;
  }
  .canvas,
  .visit {
    padding: 0 24px 80px;
    overflow: auto;
    height: 100%;
  }
  .visit {
    max-width: 1200px;
    margin: auto;
  }
  .tools {
    justify-content: space-between;
    padding: 14px 0;
    position: sticky;
    top: 0;
    background: var(--bg);
    z-index: 2;
  }
  small {
    display: block;
    font-size: 12px;
    color: var(--text-muted);
  }
  .error,
  .notice {
    padding: 6px 16px;
    background: var(--surface-2);
  }
  .error {
    color: var(--danger-fg);
  }
  .compare {
    display: flex;
    gap: 10px;
    margin: 12px 0;
  }
  .compare > div {
    flex: 1;
    min-width: 0;
  }
  .mobile {
    display: none;
  }
  @media (max-width: 920px) {
    .wide,
    .name {
      display: none;
    }
    .work {
      display: block;
    }
    .mobile {
      display: inline-block;
    }
    aside {
      display: none;
    }
    aside.open {
      display: flex;
      flex-direction: column;
      position: absolute;
      inset: 12% 0 0;
      z-index: 4;
      box-shadow: 0 -5px 30px #0002;
    }
    .bar {
      inset: 12px 6px auto;
      gap: 4px;
    }
    .bar button,
    header button,
    .tools button {
      padding: 7px 6px;
      font-size: 12px;
    }
    header {
      padding: 9px 6px;
      gap: 5px;
    }
    .actions {
      gap: 4px;
    }
    .canvas,
    .visit {
      padding: 0 8px 80px;
    }
    .compare {
      display: block;
    }
  }
</style>
