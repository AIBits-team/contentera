<!-- The Actions tab: events that one element sends to the connected services. -->
<script lang="ts">
  import Icon from '../components/Icon.svelte';
  import Alert from '../components/kit/Alert.svelte';
  import CodeWriter from './CodeWriter.svelte';
  import { writeEvent } from './coder';
  import { nameOf, outside } from './connections';
  import { elementLimits, eventFault, moments, type Moment, type Signal } from './element';
  import type { Block, Site } from './site';

  let {
    site,
    page,
    index,
    save,
    connect
  }: { site: Site; page: string; index: number; save: (b: Block) => void; connect: () => void } = $props();
  const block = $derived(site.pages.find((p) => p.id === page)!.blocks[index]);
  const list = $derived(block.events ?? []);
  const services = $derived(outside(site).map((s) => nameOf(s.id)));
  const thing = $derived(block.kind === 'Button' ? 'button' : 'element');
  const more = $derived(list.length < elementLimits.events);
  /** A name with a mistake stays in its field until it is right. */
  let wrong = $state.raw<{ at: number; name: string; says: string } | null>(null);

  function store(events: Signal[]) {
    wrong = null;
    save({ ...block, events: events.length ? events : undefined });
  }
  const patch = (i: number, change: Partial<Signal>) => store(list.map((e, k) => (k === i ? { ...e, ...change } : e)));
  function rename(i: number, input: string) {
    const name = input.trim();
    const says = eventFault(name);
    if (says) wrong = { at: i, name: input, says };
    else patch(i, { name });
  }
  function add() {
    const base = (block.kind === 'Button' ? 'button_click' : block.kind.toLowerCase().replace(/[^a-z]+/g, '_') + '_seen').slice(0, 36);
    let name = base;
    for (let n = 2; list.some((e) => e.name === name); n++) name = base + '_' + n;
    store([...list, { on: block.kind === 'Button' ? 'click' : 'view', name }]);
  }
  const fieldClass = 'mt-1.5 box-border block w-full font-normal';
</script>

<h2 class="m-0 text-lg">Actions</h2>
<p class="mx-0 mt-1.5 mb-4.5 text-sm text-muted">
  Tell your services when someone uses this {thing}.{block.kind === 'Button' ? ' The button keeps its link.' : ''}
</p>
{#if more}
  <CodeWriter
    hint="Count how many people start a booking"
    label="Set it up"
    take="Add this event"
    offline="AI is offline. Ask an administrator to turn on the model. You can still set it up yourself."
    write={(wish, signal, model) => writeEvent(site, { page, index }, wish, signal, model)}
    use={(made) => store([...list, made])}
  >
    {#snippet show(made)}<p class="m-0 text-sm wrap-anywhere"><b>{made.name}</b><br />Starts when: {moments[made.on].toLowerCase()}</p>{/snippet}
  </CodeWriter>
{/if}
{#each list as e, i (i)}
  {@const bad = wrong?.at === i ? wrong : null}
  <div class="mb-3.5 flex flex-col gap-4 rounded-[14px] border border-line-soft p-4">
    <div class="flex items-center gap-2">
      <b class="flex-1">Send an event</b>
      <button class="grid size-11 place-items-center border-0 bg-transparent p-0" aria-label={'Remove ' + e.name} onclick={() => store(list.filter((_, k) => k !== i))}><Icon name="delete" size={18} /></button>
    </div>
    <label class="block text-control font-label">
      Starts when<select class={fieldClass} value={e.on} onchange={(v) => patch(i, { on: v.currentTarget.value as Moment })}>
        {#each Object.entries(moments) as [id, label] (id)}<option value={id}>{label}</option>{/each}
      </select>
    </label>
    <label class="block text-control font-label">
      Name of the event<input
        class={[fieldClass, bad && 'border-danger-fg!']}
        autocomplete="off"
        autocapitalize="off"
        spellcheck="false"
        maxlength="60"
        aria-invalid={!!bad}
        value={bad?.name ?? e.name}
        onchange={(v) => rename(i, v.currentTarget.value)}
      />
      {#if bad}<span class="mt-1.5 block text-sm font-normal text-danger-fg" role="alert">{bad.says}</span>
      {:else}<span class="mt-1.5 block text-sm font-normal text-muted">Letters, numbers and _. Use this name to find it in your statistics.</span>{/if}
    </label>
    {#if services.length}
      <div>
        <b class="text-control font-label">Goes to</b>
        <p class="mx-0 mt-1 mb-0 text-sm text-muted">
          {new Intl.ListFormat('en').format(services)}. {site.banner?.own ? '' : services.length > 1 ? 'Each one gets it only if the visitor accepted it.' : 'Only if the visitor accepted it.'}
        </p>
      </div>
    {:else}
      <Alert flush>
        Connect Google Tag Manager, Google Analytics, Meta Pixel or TikTok Pixel first. They receive the event.
        {#snippet actions()}<button onclick={connect}>Open connections</button>{/snippet}
      </Alert>
    {/if}
  </div>
{/each}
{#if more}<button class="w-full" onclick={add}>Add an event</button>
{:else}<p class="m-0 text-sm text-muted">This element has three events. That is the most it can send.</p>{/if}
