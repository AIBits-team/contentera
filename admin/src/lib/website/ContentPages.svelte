<!-- Adds content pages to a website: first what kind of page, then the collection and its addresses. Also changes the setup later. -->
<script lang="ts">
  import { untrack } from 'svelte';
  import { displayName } from '#lib/collection-name.ts';
  import Button from '../components/kit/Button.svelte';
  import Dialog from '../components/kit/Dialog.svelte';
  import { api, describeError, type Schema } from '../api';
  import { addContent, baseOf, changeContent, hidden, slugOf, suggest, survey, type Entry, type Setup } from './entries';
  import { parseSite, type Site, type WebPage } from './site';
  import { briefKey, loadBrief } from './stock.svelte.ts';

  let { site, from, page, plain, save, close }: {
    site: Site;
    /** The page that gets the link to the new ones. */
    from: number;
    /** An existing content page, to change its setup. */
    page?: WebPage;
    plain: () => void;
    /** `first` is the index of the first new page. */
    save: (next: Site, first?: number) => void;
    close: () => void;
  } = $props();
  const old = untrack(() => page?.entries);
  let kind = $state<'page' | 'content'>('page'),
    step = $state(old ? 1 : 0),
    schema = $state.raw<Schema | null>(null),
    failed = $state(''),
    entries = $state.raw<Entry[] | null>(null),
    count = $state.raw({ key: '', error: '' });
  let setup = $state<Setup>(
    untrack(() =>
      old
        ? {
            ...old,
            base: baseOf(page!),
            body: page!.blocks.find((b) => b.kind !== 'Hero' && b.fields?.text?.field)?.fields!.text!.field,
            list: !!old.list
          }
        : { source: '', slug: '', title: '', order: 'newest', per: 12, base: '', list: true, topics: true }
    )
  );
  const collections = $derived(schema?.collections.filter((c) => !hidden.includes(c.name)) ?? []);
  const chosen = $derived(collections.find((c) => c.name === setup.source));
  const words = $derived(chosen?.fields.filter((f) => ['string', 'text'].includes(f.type)) ?? []);
  const label = (name?: string) => {
    const text = (name ?? '').replaceAll('_', ' ').trim();
    return text.charAt(0).toUpperCase() + text.slice(1);
  };
  api.getSchema().then(
    (s) => {
      schema = s;
      const first = s.collections.find((c) => !hidden.includes(c.name) && c.fields.some((f) => f.type === 'string'));
      if (!setup.source && first) pick(first.name);
    },
    (e) => (failed = describeError(e))
  );
  function pick(source: string) {
    const c = schema!.collections.find((v) => v.name === source)!;
    const { body, ...found } = suggest(source, c.fields);
    let base = '/' + (slugOf(displayName(c)) || 'entries');
    if (!old) for (let n = 2, start = base; site.pages.some((p) => p.path === base || baseOf(p) === base); n++) base = start + '-' + n;
    else base = setup.base;
    setup = { ...setup, ...found, body, base, topics: found.topic ? setup.topics : undefined };
  }
  const settled = $derived.by((): Setup => {
    const { summary, cover, topic, body, topics, feed, ...rest } = setup;
    return {
      ...rest,
      base: '/' + setup.base.trim().toLowerCase().replace(/^\/+|\/+$/g, ''),
      ...(summary ? { summary } : {}),
      ...(cover ? { cover } : {}),
      ...(topic ? { topic } : {}),
      ...(body ? { body } : {}),
      ...(topics && topic && setup.list ? { topics: true } : {}),
      ...(feed ? { feed: true } : {})
    };
  });
  /** The website as it would become, or the reason why it cannot. */
  const result = $derived.by((): { next?: Site; first?: number; id?: string; error?: string } => {
    if (!setup.source) return {};
    if (!setup.title || !setup.slug) return { error: 'This collection has no text field. Add a title to it first.' };
    if (!/^\/[a-z0-9-]+(\/[a-z0-9-]+)*$/.test(settled.base)) return { error: 'Use letters, numbers and dashes for the address, such as /stories.' };
    try {
      const next = parseSite(site);
      if (page) {
        changeContent(next, page.id, settled);
        return { next: parseSite(next), id: page.id };
      }
      const first = addContent(next, from, { ...settled, name: displayName(chosen ?? { name: setup.source }) });
      return { next: parseSite(next), first, id: next.pages.at(-1)!.id };
    } catch (e) {
      return { error: e instanceof Error ? e.message : String(e) };
    }
  });
  const made = $derived(result.next?.pages.find((p) => p.id === result.id));
  const key = $derived(made ? briefKey(made.entries!) : '');
  $effect(() => {
    if (!step || !key || count.key === key) return;
    const [mine, target] = [key, untrack(() => made!)];
    const timer = setTimeout(() => {
      count = { key: mine, error: '' };
      entries = null;
      loadBrief(target).then(
        (list) => count.key === mine && (entries = list),
        (e) => count.key === mine && (count = { key: mine, error: describeError(e) })
      );
    }, 200);
    return () => clearTimeout(timer);
  });
  const sums = $derived(entries && result.next && made ? survey(result.next, { [made.id]: entries }) : null);
  const some = (n: number, one: string, many: string) => n.toLocaleString('en') + ' ' + (n === 1 ? one : many);
  const totals = $derived.by(() => {
    const c = sums?.counts.find((v) => v.page.id === result.id);
    if (!c) return null;
    const lists = c.lists + c.topicPages;
    return {
      pages: c.entries + lists,
      text: [some(c.entries, 'entry', 'entries'), lists && some(lists, 'list page', 'list pages'), c.topics && some(c.topics, 'category', 'categories')]
        .filter(Boolean)
        .join(', ')
    };
  });
  const example = $derived(settled.base + '/' + (entries?.[0]?.slug ?? 'autumn-walk'));

  const choiceClass = 'flex cursor-pointer gap-3 rounded-lg border border-line p-4 text-md text-fg has-checked:border-accent has-checked:bg-selected';
  const fieldClass = 'grid content-start gap-1.5 text-sm font-label text-fg [&>:is(input,select)]:w-full';
  const switchClass = 'flex cursor-pointer items-start gap-3 py-2.5 text-md text-fg';
  const noteClass = 'text-sm font-normal text-muted';
</script>

{#snippet choose(name: 'title' | 'slug' | 'summary' | 'cover' | 'body' | 'topic', text: string, needed = false)}
  <label class={fieldClass}>
    {text}
    <select bind:value={setup[name]}>
      {#if !needed}<option value={undefined}>None</option>{/if}
      {#each words as f (f.name)}<option value={f.name}>{label(f.name)}</option>{/each}
      {#if name === 'cover'}{#each chosen?.fields.filter((f) => f.type === 'uuid') ?? [] as f (f.name)}<option value={f.name}>{label(f.name)}</option>{/each}{/if}
    </select>
  </label>
{/snippet}

<Dialog open title={page ? 'Change content pages' : step ? 'Set up content pages' : 'Add a page'} onclose={close}>
  {#if !step}
    <div class="grid gap-3" role="radiogroup" aria-label="Kind of page">
      <label class={choiceClass}>
        <input class="mt-0.5 size-5 flex-none" type="radio" name="kind" value="page" bind:group={kind} />
        <span><b class="font-label">Page</b><span class="block text-sm font-normal text-fg-2">One page that you design yourself, such as About or Contact.</span></span>
      </label>
      <label class={choiceClass}>
        <input class="mt-0.5 size-5 flex-none" type="radio" name="kind" value="content" bind:group={kind} />
        <span>
          <b class="font-label">Content page</b>
          <span class="block text-sm font-normal text-fg-2">
            One design for every entry of a collection, such as all stories or all products. New entries get their page when you publish.
          </span>
        </span>
      </label>
    </div>
  {:else if failed}<p role="alert">{failed}</p>
  {:else if !schema}<p role="status">Loading collections…</p>
  {:else if !collections.length}<p>Create a collection first. Its entries become the pages.</p>
  {:else}
    <div class="grid gap-4">
      <label class={fieldClass}>
        Collection
        <select value={setup.source} onchange={(e) => pick(e.currentTarget.value)}>
          {#each collections as c (c.name)}<option value={c.name}>{displayName(c)}</option>{/each}
        </select>
      </label>
      <div class="grid grid-cols-2 gap-4 max-[480px]:grid-cols-1">
        <label class={fieldClass}>Address starts with<input spellcheck="false" autocapitalize="off" bind:value={setup.base} /></label>
        {@render choose('slug', 'Each address ends with', true)}
      </div>
      <small class="-mt-2 block text-sm wrap-anywhere text-muted">For example {example}</small>
      <div class="divide-y divide-line-soft border-y border-line-soft">
        <label class={switchClass}>
          <input class="mt-0.5 size-5 flex-none" type="checkbox" bind:checked={setup.list} />
          <span><b class="font-label">List of all entries</b><span class={['block wrap-anywhere', noteClass]}>
            At {settled.base}, {setup.per} on each page, {setup.order === 'title' ? 'from A to Z' : 'newest first'}.
          </span></span>
        </label>
        <label class={[switchClass, 'has-disabled:cursor-default']}>
          <input class="mt-0.5 size-5 flex-none" type="checkbox" disabled={!setup.topic || !setup.list} checked={!!settled.topics} onchange={(e) => (setup.topics = e.currentTarget.checked || undefined)} />
          <span><b class="font-label">A page for each category</b><span class={['block wrap-anywhere', noteClass]}>
            {setup.topic
              ? 'Uses the field ' + label(setup.topic) + ', such as ' + settled.base + '/' + slugOf(setup.topic) + '/' + (slugOf(entries?.find((e) => e.topic)?.topic ?? '') || 'temples') + '.'
              : 'Choose a field for the category under Fields.'}
          </span></span>
        </label>
        <label class={switchClass}>
          <input class="mt-0.5 size-5 flex-none" type="checkbox" checked={!!setup.feed} onchange={(e) => (setup.feed = e.currentTarget.checked || undefined)} />
          <span><b class="font-label">RSS feed</b><span class={['block', noteClass]}>
            Readers can follow new entries in their app.{setup.feed && !site.seo?.url ? ' It needs the web address of your website under Search and sharing.' : ''}
          </span></span>
        </label>
      </div>
      <details>
        <summary class="min-h-11 cursor-pointer content-center text-link">Fields and order</summary>
        <div class="grid grid-cols-2 gap-4 pt-2 max-[480px]:grid-cols-1">
          {@render choose('title', 'Title', true)}
          {@render choose('summary', 'Summary')}
          {@render choose('cover', 'Cover')}
          {#if !page}{@render choose('body', 'Text')}{/if}
          {@render choose('topic', 'Category')}
          <label class={fieldClass}>Order<select bind:value={setup.order}><option value="newest">Newest first</option><option value="title">A to Z</option></select></label>
          <label class={fieldClass}>Entries on each page of the list<select bind:value={setup.per}>
              {#each [...new Set([6, 12, 24, 48, setup.per])].sort((a, b) => a - b) as n (n)}<option value={n}>{n}</option>{/each}
            </select></label>
        </div>
      </details>
      <div class="rounded-md bg-page px-4 py-3.5" aria-live="polite">
        {#if result.error}<p class="m-0! text-danger-fg" role="alert">{result.error}</p>
        {:else if count.error}<p class="m-0! text-danger-fg" role="alert">{count.error}</p>
        {:else if !totals}<p class="m-0! text-muted">Counting entries…</p>
        {:else}
          <b class="font-label">{some(totals.pages, 'page', 'pages')}</b>
          <p class="m-0! text-sm text-muted">{totals.text}. Only published entries that visitors may read.</p>
          {#if sums?.clashes.length}<p class="mt-2! mb-0! text-sm text-warn-fg">
              {some(sums.clashes.length, 'address is', 'addresses are')} used twice, such as {sums.clashes[0].path}. You can fix this before you publish.
            </p>{/if}
        {/if}
      </div>
      {#if !site.engine}<p class="mb-0! text-sm text-muted">Content pages need the Astro engine. This website switches from Svelte to Astro and keeps its look.</p>{/if}
    </div>
  {/if}
  {#snippet footer()}
    {#if step && !page}<Button variant="link" onclick={() => (step = 0)}>Back</Button>
    {:else}<Button variant="link" onclick={close}>Cancel</Button>{/if}
    {#if !step}<Button variant="primary" onclick={() => (kind === 'page' ? plain() : (step = 1))}>Continue</Button>
    {:else}<Button variant="primary" disabled={!result.next || !!result.error} onclick={() => save(result.next!, result.first)}>{page ? 'Save setup' : 'Create pages'}</Button>{/if}
  {/snippet}
</Dialog>
