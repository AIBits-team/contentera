<!-- What visitors sent with the forms of one website. -->
<script lang="ts">
  import { untrack } from 'svelte';
  import Alert from '../components/kit/Alert.svelte';
  import Badge from '../components/kit/Badge.svelte';
  import Button from '../components/kit/Button.svelte';
  import Icon from '../components/Icon.svelte';
  import { api, type Item } from '../api';
  import { formatTimestamp } from '../datetime';
  import { answerForms, answersOf, csv, everyAnswer, mark, stateOf } from './answers';
  import { countNew } from './bell';
  import { formSpec } from './form';
  import { message } from './publishing';
  import type { Site } from './site';
  let { site, name, first = '' }: { site: Site; name: string; first?: string } = $props();
  const forms = $derived(answerForms(site));
  let source = $state(untrack(() => first)),
    show = $state<'all' | 'new' | 'spam'>('all'),
    items = $state.raw<Item[]>([]),
    more = $state(false),
    fresh = $state(0),
    open = $state(''),
    loading = $state(true),
    busy = $state(false),
    asking = $state(false),
    error = $state('');
  const form = $derived(forms.find((f) => f.source === source) ?? forms[0]);
  const spec = $derived(form ? formSpec(form.block) : null);
  const current = $derived(items.find((i) => i.id === open));
  const valueOf = (item: Item, field?: string) => String(item[field ?? ''] ?? '');
  const email = $derived(valueOf(current ?? ({} as Item), spec?.questions.find((q) => q.kind === 'email')?.field));
  function titleOf(item: Item) {
    const filled = spec?.questions.map((q) => valueOf(item, q.field)).filter(Boolean) ?? [];
    return { title: filled[0] ?? 'Empty answer', text: filled.at(-1) !== filled[0] ? filled.at(-1) : '' };
  }
  let round = 0;
  async function load(offset = 0) {
    if (!form || !spec) return;
    const mine = ++round;
    loading = true;
    error = '';
    try {
      const [page, count] = await Promise.all([
        answersOf(form.source, spec.tracked, show, offset),
        spec.tracked ? countNew(form.source) : 0
      ]);
      if (mine !== round) return;
      items = offset ? [...items, ...page.items] : page.items;
      more = page.more;
      fresh = count;
    } catch (e) {
      if (mine === round) error = message(e);
    } finally {
      if (mine === round) loading = false;
    }
  }
  $effect(() => {
    void form?.source;
    void show;
    untrack(() => {
      open = '';
      asking = false;
      items = [];
      void load();
    });
  });
  async function act(task: () => Promise<void>) {
    busy = true;
    error = '';
    try {
      await task();
    } catch (e) {
      error = message(e);
    } finally {
      busy = false;
    }
  }
  function select(item: Item) {
    open = item.id;
    asking = false;
    if (spec?.tracked && stateOf(item) === 'new')
      void act(async () => {
        const saved = await mark(form.source, item, 'read');
        items = items.map((i) => (i.id === item.id ? { ...i, ...saved } : i));
        fresh = Math.max(0, fresh - 1);
      });
  }
  /** Take one answer out of the list that is on the screen. */
  function leave(item: Item) {
    items = items.filter((i) => i.id !== item.id);
    open = '';
    asking = false;
  }
  function exportAll() {
    void act(async () => {
      const text = csv(spec!.questions, await everyAnswer(form.source, spec!.tracked, show));
      const a = document.createElement('a');
      a.href = URL.createObjectURL(new Blob([text], { type: 'text/csv;charset=utf-8' }));
      a.download = (name + ' ' + form.name).toLowerCase().replace(/[^a-z0-9]+/g, '-') + '.csv';
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 30000);
    });
  }
  const card = 'flex min-w-0 flex-col gap-3 rounded-lg bg-panel p-6 shadow-card @max-[900px]:p-4';
  const segment = 'min-h-9.5 border-transparent bg-transparent px-3.5 py-0 aria-pressed:bg-panel aria-pressed:shadow-[0_1px_4px_rgb(0_0_0_/_0.14)]';
</script>

<div class="@container h-full overflow-auto bg-page text-md [--button-radius:980px] [--control-min:44px]">
  <div class="mx-auto flex max-w-shell flex-col gap-6 px-11 pt-9 pb-14 @max-[900px]:px-4 @max-[900px]:pt-6 @max-[900px]:pb-10">
    <div class="flex flex-wrap items-end gap-4">
      <div class="min-w-0 flex-[1_1_300px]">
        <h1 class="m-0 text-xl">Answers</h1>
        <p class="mx-0 mt-2 mb-0 text-body text-fg-2" role="status">
          {#if !form}No form on this website keeps its answers yet.
          {:else if fresh}{fresh === 1 ? '1 new message.' : (fresh > 99 ? 'More than 99' : fresh) + ' new messages.'}
          {:else}{loading ? 'Loading…' : 'No new messages.'}{/if}
        </p>
      </div>
      {#if form}
        {#if forms.length > 1}<select class="max-w-full" aria-label="Form" value={form.source} onchange={(e) => (source = e.currentTarget.value)}>
            {#each forms as f (f.source)}<option value={f.source}>{f.name}</option>{/each}
          </select>{/if}
        <Button disabled={busy || !items.length} onclick={exportAll}>Export CSV</Button>
      {/if}
    </div>
    {#if error}<Alert tone="danger" flush>{error}</Alert>{/if}
    {#if !form}<section class={card}><p class="m-0">Open a page with a form in the editor, and choose Set up answers in its settings.</p></section>
    {:else}
      <div class="grid grid-cols-[minmax(0,1fr)_minmax(0,1.25fr)] items-start gap-5 @max-[900px]:grid-cols-1">
        <section class={card} aria-label="Messages">
          {#if spec?.tracked}<div class="inline-flex w-fit rounded-pill bg-page p-0.75" role="group" aria-label="Show">
              {#each [['all', 'All'], ['new', 'New'], ['spam', 'Spam']] as [id, label] (id)}
                <button class={segment} aria-pressed={show === id} onclick={() => (show = id as typeof show)}>{label}</button>
              {/each}
            </div>{/if}
          {#each items as item (item.id)}
            {@const { title, text } = titleOf(item)}
            <button
              class="flex w-full items-center gap-3 rounded-lg border border-line-soft bg-transparent p-3 text-left aria-pressed:border-accent aria-pressed:bg-selected"
              aria-pressed={open === item.id}
              onclick={() => select(item)}
            >
              <span class="min-w-0 flex-1">
                <span class={['block truncate', stateOf(item) === 'new' ? 'font-semibold' : 'font-label']}>{title}</span>
                <span class="block truncate text-sm text-fg-2">{text}</span>
              </span>
              {#if stateOf(item) === 'new'}<Badge tone="info">New</Badge>{/if}
              <span class="flex-none text-sm text-fg-2">{formatTimestamp(item.created_at)}</span>
            </button>
          {:else}
            {#if !loading && !error}<p class="m-0 text-muted">
                {show === 'new' ? 'Nothing new.' : show === 'spam' ? 'No spam.' : 'Nobody has sent this form yet.'}
              </p>{/if}
          {/each}
          {#if more}<Button variant="link" disabled={loading} onclick={() => void load(items.length)}>Show more</Button>{/if}
        </section>
        <section class={card} aria-label="Message">
          {#if !current}<p class="m-0 text-muted">Choose a message to read it.</p>
          {:else}
            <div>
              <h2 class="m-0 text-lg wrap-anywhere">{titleOf(current).title}</h2>
              <p class="mx-0 mt-1 mb-0 text-sm text-muted">{form.name}, {formatTimestamp(current.created_at)}</p>
            </div>
            <dl class="m-0 grid gap-3">
              {#each spec?.questions ?? [] as q (q.id)}
                {@const value = valueOf(current, q.field)}
                <div class="border-t border-line-soft pt-3">
                  <dt class="text-sm text-muted">{q.label}</dt>
                  <dd class="m-0 whitespace-pre-wrap wrap-anywhere">
                    {#if !value}<span class="text-muted">No answer</span>
                    {:else if q.kind === 'email'}<a href={'mailto:' + encodeURIComponent(value).replace('%40', '@')}>{value}</a>
                    {:else if q.kind === 'phone'}<a href={'tel:' + value.replace(/[^\d+]/g, '')}>{value}</a>
                    {:else}{value}{/if}
                  </dd>
                </div>
              {/each}
            </dl>
            {#if asking}
              <div class="rounded-md bg-page px-4 py-3.5">
                <p class="m-0">This deletes the message for everyone. You cannot get it back.</p>
                <div class="mt-2.5 flex flex-wrap gap-2.5">
                  <Button variant="danger" {busy} onclick={() => act(async () => {
                    const item = current!;
                    await api.deleteItem(form.source, item.id);
                    leave(item);
                  })}>Delete message</Button>
                  <Button variant="link" onclick={() => (asking = false)}>Cancel</Button>
                </div>
              </div>
            {:else}
              <div class="flex flex-wrap gap-2">
                {#if email}<a class="button primary" href={'mailto:' + encodeURIComponent(email).replace('%40', '@') + '?subject=' + encodeURIComponent('Re: ' + form.block.heading)}>Answer by email</a>{/if}
                {#if spec?.tracked}<Button {busy} onclick={() => act(async () => {
                    const item = current!;
                    await mark(form.source, item, stateOf(item) === 'spam' ? 'read' : 'spam');
                    leave(item);
                  })}>{stateOf(current) === 'spam' ? 'Not spam' : 'Mark as spam'}</Button>{/if}
                <Button variant="link" class="text-danger-fg" onclick={() => (asking = true)}><Icon name="delete" size={18} /> Delete</Button>
              </div>
            {/if}
          {/if}
        </section>
      </div>
    {/if}
  </div>
</div>
