<script lang="ts">
  import { api, describeError, type Item, type PlanStep } from '#lib/api/index.ts';
  import { auth } from '#lib/stores/auth.svelte.ts';
  import { live } from '#lib/stores/live.svelte.ts';
  import { requiresConfirmation } from '#lib/plan.ts';
  import Dialog from '#lib/components/kit/Dialog.svelte';
  import PlanView from '#lib/components/PlanView.svelte';
  import { imageSource, type Picture } from './content.ts';
  import { definition, encode, library } from './media.ts';

  let {
    insert,
    disabled,
    compact
  }: {
    insert: (picture: Picture, destination: 'cover' | 'body' | 'replace') => void;
    disabled: boolean;
    compact: boolean;
  } = $props();
  let open = $state(false);
  let plan = $state<PlanStep[] | null>(null);
  let error = $state('');
  let busy = $state(false);
  let picture = $state<Picture | null>(null);
  let pending = $state<Awaited<ReturnType<typeof encode>> | null>(null);
  let destination = $state<'cover' | 'body' | 'replace'>('body');
  let rows = $state<Item[]>([]);
  let search = $state('');
  let offset = $state(0);
  let more = $state(false);
  let picker: HTMLInputElement;
  const schema = $derived(live.schema?.collections.find((c) => c.name === library));
  const compatible = $derived(
    schema && definition.fields.every((f) => schema.fields.some((c) => c.name === f.name && c.type === f.type))
  );
  let version = 0;

  $effect(() => {
    if (!compatible || (compact && !open)) return;
    const term = search.trim(),
      start = offset,
      current = ++version;
    const timer = setTimeout(
      async () => {
        try {
          const result = await api.listItems(library, {
            fields: ['id', 'filename', 'thumbnail'],
            limit: 9,
            offset: start,
            sort: ['-created_at'],
            filter: term ? { filename: { _icontains: term } } : null
          });
          if (current === version) {
            rows = result.data.slice(0, 8);
            more = result.data.length > 8;
            error = '';
          }
        } catch (e) {
          if (current === version) {
            rows = [];
            error = describeError(e);
          }
        }
      },
      term ? 220 : 0
    );
    return () => {
      clearTimeout(timer);
      version++;
    };
  });

  async function run(fn: () => Promise<void>) {
    if (busy || disabled) return;
    busy = true;
    error = '';
    try {
      await fn();
    } catch (e) {
      error = describeError(e);
    } finally {
      busy = false;
    }
  }

  function setup() {
    void run(async () => {
      if (!plan) plan = (await api.createCollection(definition, { dryRun: true })).plan;
      else {
        await api.createCollection(definition, { confirm: requiresConfirmation(plan) });
        await live.refresh();
        plan = null;
      }
    });
  }

  export function show(where: 'cover' | 'body' | 'replace' = 'body', existing?: Picture) {
    if (disabled || busy) return;
    destination = where;
    picture = existing ? { ...existing } : null;
    pending = null;
    open = true;
  }

  export function file(file: File, where: 'cover' | 'body' = 'body') {
    if (!file || disabled || busy) return;
    show(where);
    if (!compatible) return;
    void run(async () => {
      pending = await encode(file);
      picture = { src: pending.picture, alt: '', caption: '' };
    });
  }

  export function select(id: string) {
    show();
    void run(async () => {
      const item = await api.getItem(library, id);
      if (!imageSource(item.picture)) throw new Error('Image unavailable. Check your read permissions.');
      picture = { src: item.picture, alt: String(item.alt ?? ''), caption: String(item.caption ?? '') };
    });
  }

  function use(where: typeof destination) {
    void run(async () => {
      if (!picture) return;
      if (pending) {
        const item = await api.createItem(library, { ...pending, alt: picture.alt, caption: picture.caption });
        rows = [item, ...rows].slice(0, 8);
        search = '';
        offset = 0;
        pending = null;
      }
      insert({ ...picture }, where);
      open = false;
    });
  }

  function drop(e: DragEvent) {
    e.preventDefault();
    if (e.dataTransfer?.files.length)
      file(e.dataTransfer.files[0], open && destination === 'cover' ? 'cover' : 'body');
  }
</script>

<input
  hidden
  type="file"
  accept="image/jpeg,image/png,image/webp"
  bind:this={picker}
  onchange={(e) => {
    const f = e.currentTarget.files?.[0];
    if (f) file(f, open && destination === 'cover' ? 'cover' : 'body');
    e.currentTarget.value = '';
  }}
/>

{#snippet gallery(full: boolean)}
  {#if !schema}
    <p>Set up a shared image library for this workspace.</p>
    {#if auth.isAdmin}
      {#if plan && full}
        <p>This creates the studio_media collection. Check role permissions before sharing images.</p>
        <PlanView {plan} />
      {/if}
      <button
        type="button"
        disabled={busy || disabled}
        onclick={() => {
          open = true;
          setup();
        }}
      >
        {plan && full ? 'Create media library' : 'Preview library setup'}
      </button>
    {:else}<p>Ask an administrator to enable the library.</p>{/if}
  {:else if !compatible}
    <p role="alert">The studio_media collection is missing required fields. Check its schema and permissions.</p>
  {:else}
    <button
      class="upload"
      type="button"
      ondragover={(e) => e.preventDefault()}
      ondrop={drop}
      onclick={() => picker.click()}
      disabled={busy || disabled}
    >
      <strong>Upload or drop an image</strong>
      <small>JPG, PNG or WebP · up to 10 MB</small>
    </button>
    {#if full}
      <input
        type="search"
        placeholder="Find by filename"
        aria-label="Find by filename"
        value={search}
        oninput={(e) => {
          search = e.currentTarget.value;
          offset = 0;
        }}
      />
    {/if}
    <div class="tiles" class:full>
      {#each rows.slice(0, full ? 8 : 4) as row (row.id)}
        <button
          type="button"
          class="tile"
          disabled={busy || disabled}
          onclick={() => {
            const where = destination;
            select(row.id);
            if (full) destination = where;
          }}
          draggable="true"
          ondragstart={(e) => e.dataTransfer?.setData('application/x-contentera-media', String(row.id))}
        >
          {#if imageSource(row.thumbnail)}<img src={row.thumbnail} alt="" />{/if}
          <span>{row.filename}</span>
        </button>
      {:else}
        {#if full && !busy && !error}<small>No images found.</small>{/if}
      {/each}
    </div>
    {#if full && (offset || more)}
      <button type="button" disabled={!offset} onclick={() => (offset -= 8)}>Previous</button>
      <button type="button" disabled={!more} onclick={() => (offset += 8)}>Next</button>
    {/if}
  {/if}
{/snippet}

{#if !compact}
  <section class="shelf">
    <div class="head">
      <strong>Media library</strong><button type="button" {disabled} onclick={() => show()}>View all</button>
    </div>
    {@render gallery(false)}
    {#if error && !open}<p role="alert">{error}</p>{/if}
  </section>
{/if}

{#if open}
  <Dialog
    open
    size="lg"
    title={picture ? 'Image details' : 'Media library'}
    onclose={() => {
      if (!busy) {
        open = false;
        plan = null;
      }
    }}
    hideClose={busy}
  >
    {#if picture}
      <img class="large" src={picture.src} alt={picture.alt} />
      <label>
        Describe the image for screen readers<input type="text" bind:value={picture.alt} disabled={busy} />
      </label>
      <label>Caption (optional)<input type="text" bind:value={picture.caption} disabled={busy} /></label>
      <p>
        {pending ? 'The image will be saved to the shared library. ' : ''}Anyone who can read the article can see
        the inserted copy.
      </p>
    {:else}
      {@render gallery(true)}
    {/if}
    {#if busy}<p role="status">Working…</p>{/if}
    {#if error}<p role="alert">{error}</p>{/if}
    {#snippet footer()}
      <button
        type="button"
        disabled={busy}
        onclick={() => {
          open = false;
          plan = null;
        }}
      >
        Cancel
      </button>
      {#if picture}
        {#if destination === 'body'}<button type="button" disabled={busy} onclick={() => use('cover')}>
            Use as cover
          </button>{/if}
        <button type="button" class="primary" disabled={busy} onclick={() => use(destination)}>
          {destination === 'cover'
            ? 'Use as cover'
            : destination === 'replace'
              ? 'Save details'
              : 'Insert in article'}
        </button>
      {/if}
    {/snippet}
  </Dialog>
{/if}

<style>
  .shelf {
    padding: 18px;
    border-radius: var(--radius-card);
    box-shadow: var(--shadow);
    background: var(--surface);
    align-self: start;
    min-width: 0;
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: 6px;
    flex-wrap: wrap;
  }
  .head button {
    border: 0;
    padding: 4px;
    color: var(--link);
    font-size: var(--text-sm);
  }
  .upload {
    display: grid;
    justify-items: center;
    gap: 5px;
    width: 100%;
    margin: 16px 0;
    border: 1px dashed var(--accent);
    background: color-mix(in srgb, var(--accent) 6%, var(--surface));
    color: var(--link);
    padding: 20px 8px;
    font-size: 14px;
  }
  small,
  p {
    font-size: var(--text-sm);
    color: var(--text-muted);
    overflow-wrap: anywhere;
  }
  .tiles {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 12px;
  }
  .tiles.full {
    grid-template-columns: repeat(auto-fit, minmax(min(135px, 100%), 1fr));
    margin: 12px 0;
  }
  .tile {
    min-width: 0;
    padding: 0;
    border: 0;
    text-align: left;
    font-size: 12px;
  }
  .tile span {
    display: block;
    overflow: hidden;
    white-space: nowrap;
    text-overflow: ellipsis;
  }
  img {
    width: 100%;
    aspect-ratio: 1.45;
    object-fit: cover;
    border-radius: 10px;
  }
  .large {
    height: 28vh;
    object-fit: contain;
    background: var(--bg);
  }
  label {
    display: grid;
    gap: 5px;
    margin: 12px 0;
  }
  input {
    width: 100%;
    min-width: 0;
  }
</style>
