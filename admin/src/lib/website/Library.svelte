<script lang="ts">
  import Icon from '../components/Icon.svelte';
  import { onMount, onDestroy } from 'svelte';
  import { groups, legacy } from './catalog';
  import { generated, section, parseBlock, kinds, type Block, type Kind } from './site';
  import { manual } from './catalog';
  import { localModel } from '../agent/local';
  import Dialog from '../components/kit/Dialog.svelte';
  import Thumbnail from './Thumbnail.svelte';
  import Widget from './Widget.svelte';
  import type { WebPage } from './site';
  import { ownKind, ownSection, type ThemeManifest } from './themes';
  let {
    page,
    theme,
    insert,
    beginDrag,
    search,
    starter
  }: {
    page: WebPage;
    /** The theme of the website, for the sections that only it has. */
    theme?: ThemeManifest;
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
            kinds.filter((k) => !manual.includes(k)).join(', ') +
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
        k !== ownKind &&
        k.toLowerCase().includes(search.trim().toLowerCase()) &&
        (category === 'All' ||
          (category === 'Favorites'
            ? favorites.includes(k)
            : (groups[category as keyof typeof groups] as readonly string[]).includes(k)))
    )
  );
  const extra = $derived(
    Object.entries(theme?.sections ?? {}).filter(([, s]) => !s.replaces && s.label.toLowerCase().includes(search.trim().toLowerCase()))
  );
</script>

{#if theme && extra.length}
  <strong class="mt-3 block">Only in {theme.name}</strong>
  <div class="my-2.5 grid grid-cols-2 gap-1.5" role="group" aria-label={'Sections of ' + theme.name}>
    {#each extra as [name, s] (name)}<button
        class="cursor-grab px-0.75 py-2.5 text-xs whitespace-normal"
        draggable="true"
        ondragstart={(e) => beginDrag(e, ownSection(theme, name))}
        onclick={() => insert(ownSection(theme, name))}
      >
        <Thumbnail kind={ownKind} />{s.label}
      </button>{/each}
  </div>
{/if}
<select class="mx-0 my-1.5 w-full" aria-label="Widget category" bind:value={category}>
  {#each ['All', 'Favorites', ...Object.keys(groups)] as name (name)}<option>{name}</option>{/each}
</select>
<div class="actions flex gap-1">
  <button class="flex-1 px-0.75 py-1.5 text-xs" onclick={() => open('AI')}><Icon name="spark" size={16} />AI</button><button class="flex-1 px-0.75 py-1.5 text-xs" onclick={() => open('JSON')}>JSON</button><button class="flex-1 px-0.75 py-1.5 text-xs"
    onclick={() => open('Starters')}
  >
    Starters
  </button>
</div>
<div class="my-2.5 grid max-h-[42vh] grid-cols-2 gap-1.5 overflow-auto">
  {#each visible as kind (kind)}
    <div class="relative">
      <button
        class="add size-full cursor-grab px-0.75 py-2.5 text-xs whitespace-normal"
        draggable="true"
        ondragstart={(e) => beginDrag(e, kind)}
        onclick={() => insert(kind)}
      >
        <Thumbnail {kind} />{kind}
      </button>
      <button
        class="absolute top-px right-px border-0 bg-transparent px-0.75 py-0 text-control hover:not-disabled:bg-line-soft aria-pressed:text-link aria-pressed:[&_svg]:fill-current"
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
          Describe the widget<textarea class="mx-0 my-1.5 w-full"
            bind:value={prompt}
            oninput={() => (candidate = null)}
            placeholder="A pricing table with three plans"></textarea>
        </label>{/if}
      {#if dialog === 'JSON' || candidate}<label>
          Widget JSON<textarea class="mx-0 my-1.5 w-full"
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
        <div class="preview my-4 p-5 text-[#183c33] [--brand:#194b40] [--display:Georgia] [--onbrand:white] [--round:12px] [--space:16px]" style:background={candidate.color}>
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
