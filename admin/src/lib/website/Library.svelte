<script lang="ts">
  import Icon from '../components/Icon.svelte';
  import { onMount, onDestroy } from 'svelte';
  import { groups, legacy } from './catalog';
  import { generated, section, parseBlock, kinds, type Block, type Kind } from './site';
  import { localModel } from '../agent/local';
  import Dialog from '../components/kit/Dialog.svelte';
  import Thumbnail from './Thumbnail.svelte';
  import Widget from './Widget.svelte';
  import type { WebPage } from './site';
  let {
    page,
    insert,
    beginDrag,
    search,
    starter
  }: {
    page: WebPage;
    insert: (b: Kind | Block) => void;
    beginDrag: (e: DragEvent, b: Kind | Block) => void;
    search: string;
    starter: (k: Kind[]) => void;
  } = $props();
  const starters: { name: string; kinds: Kind[] }[] = [
    {
      name: 'Company',
      kinds: ['Header', 'Hero', 'Logo strip', 'Features', 'Testimonials', 'FAQ', 'Contact', 'Footer']
    },
    {
      name: 'Publication',
      kinds: ['Header', 'Hero', 'Collection list', 'Author', 'Related posts', 'Footer']
    },
    {
      name: 'Portfolio',
      kinds: ['Header', 'Heading', 'Gallery', 'Card', 'Testimonials', 'Contact', 'Footer']
    }
  ];
  let category = $state('All'),
    favorites = $state<Kind[]>([]),
    dialog = $state(''),
    prompt = $state(''),
    code = $state(''),
    candidate = $state.raw<Block | null>(null),
    error = $state(''),
    busy = $state(false);
  const key = 'contentera.studio.favorites';
  onMount(() => {
    try {
      const saved = JSON.parse(localStorage.getItem(key) ?? '[]');
      if (Array.isArray(saved)) favorites = kinds.filter((k) => saved.includes(k));
    } catch {
      /* optional preference */
    }
  });
  function star(kind: Kind) {
    favorites = favorites.includes(kind) ? favorites.filter((k) => k !== kind) : [...favorites, kind];
    try {
      localStorage.setItem(key, JSON.stringify(favorites));
    } catch {
      /* session only */
    }
  }
  let controller: AbortController | undefined;
  function close() {
    controller?.abort();
    dialog = '';
    error = '';
    candidate = null;
    busy = false;
  }
  onDestroy(close);
  function open(mode: string) {
    close();
    dialog = mode;
    code = JSON.stringify(section('Features', 'What we offer'), null, 2);
  }
  async function preview() {
    const request = new AbortController();
    controller = request;
    busy = true;
    error = '';
    candidate = null;
    try {
      if (dialog === 'AI') {
        const response = await localModel.complete({
          system:
            'Design a single Contentera widget. Return a JSON object only. Use kind from ' +
            kinds.filter((k) => k !== 'HTML and CSS').join(', ') +
            '. Keys: kind, heading, text, color (six-digit hex), image (empty string), optional settings.entries list of {label,detail}. No HTML, scripts, URLs or form destinations.',
          messages: [{ role: 'user', text: prompt }],
          tools: [],
          signal: request.signal
        });
        if (request.signal.aborted) return;
        code = (response.text ?? '')
          .trim()
          .replace(/^\x60{3}(json)?/i, '')
          .replace(/\x60{3}$/, '');
      }
      const raw = JSON.parse(code);
      const b = dialog === 'AI' ? generated(raw) : parseBlock({ ...section(raw.kind), ...raw });
      delete b.action;
      if (b.settings) {
        delete b.settings.shared;
        delete b.settings.revision;
      }
      candidate = b;
    } catch (e) {
      if (!request.signal.aborted)
        error = e instanceof SyntaxError ? 'Use a valid JSON widget definition.' : String(e);
    } finally {
      if (!request.signal.aborted) busy = false;
    }
  }
  const visible = $derived(
    kinds.filter(
      (k) =>
        k.toLowerCase().includes(search.trim().toLowerCase()) &&
        (category === 'All' ||
          (category === 'Favorites'
            ? favorites.includes(k)
            : (groups[category as keyof typeof groups] as readonly string[]).includes(k)))
    )
  );
</script>

<select aria-label="Widget category" bind:value={category}>
  {#each ['All', 'Favorites', ...Object.keys(groups)] as name (name)}<option>{name}</option>{/each}
</select>
<div class="actions">
  <button onclick={() => open('AI')}><Icon name="spark" size={16} />AI</button><button onclick={() => open('JSON')}>JSON</button><button
    onclick={() => open('Starters')}
  >
    Starters
  </button>
</div>
<div class="library">
  {#each visible as kind (kind)}
    <div class="tile">
      <button
        class="add"
        draggable="true"
        ondragstart={(e) => beginDrag(e, kind)}
        onclick={() => insert(kind)}
      >
        <Thumbnail {kind} />{kind}
      </button>
      <button
        class="star"
        aria-label={'Favorite ' + kind}
        aria-pressed={favorites.includes(kind)}
        onclick={() => star(kind)}
      >
        <Icon name="star" size={16} />
      </button>
    </div>
  {:else}<small>No matches in {category}.</small>{/each}
</div>
{#if dialog}
  <Dialog
    open
    title={dialog === 'Starters' ? 'Starter sections' : 'Create widget · ' + dialog}
    onclose={close}
  >
    {#if dialog === 'Starters'}<p>
        Append these sections below the selected grid. Existing content stays in place.
      </p>
      {#each starters as preset (preset.name)}<button
          onclick={() => {
            starter(preset.kinds);
            close();
          }}
        >
          {preset.name}
        </button>
        <p>{preset.kinds.join(' · ')}</p>{/each}
    {:else}
      {#if dialog === 'AI'}<label>
          Describe the widget<textarea
            bind:value={prompt}
            oninput={() => (candidate = null)}
            placeholder="A pricing table with three plans"></textarea>
        </label>{/if}
      {#if dialog === 'JSON' || candidate}<label>
          Widget JSON<textarea
            rows="9"
            bind:value={code}
            oninput={() => {
              candidate = null;
              dialog = 'JSON';
            }}></textarea>
        </label>{/if}
      {#if error}<p role="alert">{error}</p>{/if}
      <button disabled={busy || (dialog === 'AI' && !prompt.trim())} onclick={preview}>
        {busy ? 'Working…' : dialog === 'AI' ? 'Generate preview' : 'Preview widget'}
      </button>
      {#if candidate}
        <div class="preview" style:background={candidate.color}>
          {#if legacy.includes(candidate.kind)}<strong>{candidate.heading}</strong>
            <p>{candidate.text}</p>{:else}<Widget block={candidate} {page} phone={false} />{/if}
        </div>
        <button
          class="primary"
          onclick={() => {
            if (candidate) insert(candidate);
            close();
          }}
        >
          Insert widget
        </button>
      {/if}
    {/if}
  </Dialog>
{/if}

<style>
  select,
  textarea {
    width: 100%;
    margin: 6px 0;
  }
  .library {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 6px;
    max-height: 42vh;
    overflow: auto;
    margin: 10px 0;
  }
  .tile {
    position: relative;
  }
  .add {
    width: 100%;
    font-size: 12px;
    padding: 10px 3px;
    height: 100%;
    cursor: grab;
    white-space: normal;
  }
  .star {
    position: absolute;
    right: 1px;
    top: 1px;
    font-size: 14px;
    padding: 0 3px;
    background: transparent;
    border: none;
  }
  .star[aria-pressed='true'] {
    color: var(--link);
  }
  .star[aria-pressed='true'] :global(svg) {
    fill: currentColor;
  }
  .actions {
    display: flex;
    gap: 4px;
  }
  .actions button {
    flex: 1;
    font-size: 12px;
    padding: 6px 3px;
  }
  .preview {
    --brand: #194b40;
    --onbrand: white;
    --round: 12px;
    --space: 16px;
    --display: Georgia;
    color: #183c33;
    padding: 20px;
    margin: 16px 0;
  }
</style>
