<!-- Custom code of a website: the list, and the dialog that adds or changes one piece. -->
<script lang="ts">
  import Icon from '../components/Icon.svelte';
  import Alert from '../components/kit/Alert.svelte';
  import Button from '../components/kit/Button.svelte';
  import Dialog from '../components/kit/Dialog.svelte';
  import { nameOf, whereElement, whereRuns, type Placed } from './connections';
  import { elementName, nodeName, widget } from './element';
  import { codeFault, codeLimits, codeNeeds, codePlaces, readyService, type CodePlace, type Need, type Snippet } from './snippets';
  import type { Site } from './site';

  let {
    site,
    change,
    open,
    test,
    editing = $bindable(null)
  }: {
    site: Site;
    change: (edit: (s: Site) => void) => void;
    /** Opens an element in the editor. */
    open: (page: string, index: number, tab: 'Code') => void;
    test: () => void;
    /** The piece of code in the dialog. */
    editing?: Snippet | null;
  } = $props();
  const uid = $props.id();
  const list = $derived(site.code ?? []);
  /** Elements with code of their own, also when it is off. */
  const elements = $derived(
    site.pages.flatMap((page) =>
      page.blocks.flatMap((block, index): Placed[] => {
        const box = block.kind === widget;
        if (!(block.code?.js || (box && block.code?.html))) return [];
        return [{ page: page.id, index, node: nodeName(page, index), name: elementName(block, page), box, block }];
      })
    )
  );
  const turnElement = ({ page, index }: Placed, on: boolean) =>
    change((s) => {
      const { code } = s.pages.find((p) => p.id === page)!.blocks[index];
      if (on) delete code!.off;
      else code!.off = true;
    });
  const known = $derived(editing && readyService(editing.code, site.connections));
  const fault = $derived(editing?.code.trim() ? codeFault(editing.code, editing.place) : '');
  const complete = $derived(
    !!editing && !known && !!editing.name.trim() && !codeFault(editing.code, editing.place) && editing.pages?.length !== 0
  );
  const exists = $derived(!!editing && list.some((s) => s.id === editing!.id));

  function add() {
    editing = { id: crypto.randomUUID(), name: '', code: '', place: 'end', needs: 'marketing' };
  }
  function save(e: SubmitEvent) {
    e.preventDefault();
    if (!complete) return;
    const next = { ...$state.snapshot(editing!) };
    next.name = next.name.trim();
    next.code = next.code.replace(/\r\n?/g, '\n').trim();
    change((s) => (s.code = exists ? s.code!.map((v) => (v.id === next.id ? next : v)) : [...(s.code ?? []), next]));
    editing = null;
  }
  function remove() {
    const { id } = editing!;
    change((s) => {
      const rest = s.code!.filter((v) => v.id !== id);
      if (rest.length) s.code = rest;
      else delete s.code;
    });
    editing = null;
  }
  function connect() {
    const { id, code } = known!;
    const old = editing!.id;
    change((s) => {
      s.connections = { ...s.connections, [id]: code };
      if (s.code) s.code = s.code.filter((v) => v.id !== old);
      if (!s.code?.length) delete s.code;
    });
    editing = null;
  }
  const turn = (id: string, on: boolean) =>
    change((s) => (s.code = s.code!.map((v) => (v.id === id ? { ...v, off: on ? undefined : true } : v))));
  function choose(id: string, on: boolean) {
    const chosen = editing!.pages ?? [];
    editing!.pages = site.pages.map((p) => p.id).filter((p) => (p === id ? on : chosen.includes(p)));
  }
  const labelClass = 'block font-label';
  const fieldClass = 'mt-1.5 box-border block w-full font-normal';
  const noteClass = 'mt-1.5 block text-sm font-normal text-muted';
  const optionClass = 'flex min-h-11 items-center gap-3';
  const boxClass = 'm-0 size-5 flex-none';
</script>

<section class="flex min-w-0 flex-col items-stretch rounded-lg bg-panel p-6 shadow-card @max-[900px]:p-4" aria-labelledby={uid + '-title'}>
  <div class="mb-2 flex flex-wrap items-center justify-between gap-2.5">
    <h2 class="m-0 text-lg" id={uid + '-title'}>Custom code</h2>
    <button disabled={list.length >= codeLimits.count} onclick={add}>Add code</button>
  </div>
  {#each list as s (s.id)}
    <div class="flex flex-wrap items-center gap-3.5 border-t border-line-soft py-4 @max-[900px]:gap-2.5">
      <span class="grid size-11 flex-none place-items-center rounded-md bg-page text-fg-2"><Icon name="template" size={22} /></span>
      <div class="min-w-0 flex-[1_1_110px] wrap-anywhere">
        <b class="font-label">{s.name}</b>
        <p class="m-0 text-sm text-muted">{whereRuns(s, site)}</p>
      </div>
      <label class="flex min-h-11 items-center gap-2 text-sm">
        <input
          class={boxClass}
          type="checkbox"
          aria-label={'Run ' + s.name}
          checked={!s.off}
          onchange={(e) => turn(s.id, e.currentTarget.checked)}
        />
        {s.off ? 'Off' : 'On'}
      </label>
      <button aria-label={'Edit ' + s.name} onclick={() => (editing = { ...s })}>Edit</button>
    </div>
  {:else}
    <p class="m-0">
      For a service that is not in the list, such as a live chat. Paste the code its provider gave you. It can run on
      the whole website or on chosen pages.
    </p>
  {/each}
  {#if elements.length}
    <h3 class="mx-0 mt-5 mb-1 text-body">On elements</h3>
    <p class="mx-0 mt-0 mb-3.5 text-sm text-muted">Code that you added in the editor. Open it to change it there.</p>
    {#each elements as e (e.page + e.index)}
      <div class="flex flex-wrap items-center gap-3.5 border-t border-line-soft py-4 @max-[900px]:gap-2.5">
        <span class="grid size-11 flex-none place-items-center rounded-md bg-page text-fg-2"><Icon name="template" size={22} /></span>
        <div class="min-w-0 flex-[1_1_110px] wrap-anywhere">
          <b class="font-label">{e.name}</b>
          <p class="m-0 text-sm text-muted">{whereElement(e, site)}</p>
        </div>
        <label class="flex min-h-11 items-center gap-2 text-sm">
          <input class={boxClass} type="checkbox" aria-label={'Run ' + e.name} checked={!e.block.code!.off} onchange={(v) => turnElement(e, v.currentTarget.checked)} />
          {e.block.code!.off ? 'Off' : 'On'}
        </label>
        <button aria-label={'Open ' + e.name} onclick={() => open(e.page, e.index, 'Code')}>Open</button>
      </div>
    {/each}
  {/if}
  {#if list.length || elements.length}
    <div class="flex flex-wrap items-center gap-3 border-t border-line-soft pt-4">
      <p class="m-0 flex-[1_1_240px] text-sm text-muted">Code does not run while you edit. Try it on the test page before you publish.</p>
      <Button variant="link" onclick={test}>Open test page</Button>
    </div>
  {/if}
</section>

{#if editing}
  <Dialog open title={exists ? 'Edit code' : 'Add code'} onclose={() => (editing = null)}>
    <form id={uid + '-form'} class="grid gap-4.5" onsubmit={save} novalidate>
      <label class={labelClass}>
        Name<input
          class={fieldClass}
          autocomplete="off"
          maxlength={codeLimits.name}
          placeholder="For example, Live chat"
          bind:value={editing.name}
        />
        <span class={noteClass}>Only you and your team see it.</span>
      </label>
      <div>
        <label class={labelClass}>
          Code<textarea
            class={[fieldClass, 'min-h-42 font-mono text-sm', fault && !known && 'border-danger-fg!']}
            rows="7"
            spellcheck="false"
            autocomplete="off"
            placeholder="Paste the code here, with its script tags"
            aria-invalid={!!fault && !known}
            aria-describedby={uid + '-note'}
            bind:value={editing.code}></textarea>
        </label>
        <div id={uid + '-note'} aria-live="polite">
          {#if known}
            <div class="mt-3 flex flex-wrap items-center gap-3 rounded-md bg-page p-3.5 text-sm">
              <span class="flex-[1_1_220px]">
                <b>This is {nameOf(known.id)}.</b> Connect it with its ID instead. Contentera then keeps the code correct.
              </span>
              <button class="bg-panel" type="button" onclick={connect}>Connect {known.code}</button>
            </div>
          {:else if fault}<p class="mt-1.5! text-sm text-danger-fg">{fault}</p>{/if}
        </div>
      </div>
      {#if !known}
        <fieldset class="m-0 min-w-0 border-0 p-0">
          <legend class="p-0 font-label">Pages</legend>
          <label class={optionClass}>
            <input class={boxClass} type="radio" name={uid} checked={!editing.pages} onchange={() => delete editing!.pages} />
            Whole website
          </label>
          <label class={optionClass}>
            <input class={boxClass} type="radio" name={uid} checked={!!editing.pages} onchange={() => (editing!.pages = [])} />
            Chosen pages
          </label>
          {#if editing.pages}
            <div class="max-h-60 overflow-auto pl-8">
              {#each site.pages as p (p.id)}
                <label class={optionClass}>
                  <input
                    class={boxClass}
                    type="checkbox"
                    checked={editing.pages.includes(p.id)}
                    onchange={(e) => choose(p.id, e.currentTarget.checked)}
                  />
                  <span class="min-w-0 wrap-anywhere">{p.name}</span>
                </label>
              {/each}
            </div>
          {/if}
        </fieldset>
        <label class={labelClass}>
          Place<select class={fieldClass} bind:value={editing.place}>
            {#each Object.keys(codePlaces) as CodePlace[] as p (p)}<option value={p}>{codePlaces[p].label}</option>{/each}
          </select>
          <span class={noteClass}>{codePlaces[editing.place].note}</span>
        </label>
        <label class={labelClass}>
          When it loads<select class={fieldClass} bind:value={editing.needs}>
            {#each Object.keys(codeNeeds) as Need[] as n (n)}<option value={n}>{codeNeeds[n].label}</option>{/each}
          </select>
          <span class={noteClass}>{codeNeeds[editing.needs].note}</span>
        </label>
        {#if editing.needs === 'necessary'}
          <Alert tone="warn" flush>
            Choose this only for code that the website cannot work without. In many countries, Vietnam included,
            visitors must agree to statistics and marketing first.
          </Alert>
        {:else if site.banner?.own}
          <Alert tone="warn" flush>You use another cookie banner, so this code loads right away.</Alert>
        {/if}
      {/if}
    </form>
    {#snippet footer()}
      {#if exists}<Button variant="danger" class="mr-auto" onclick={remove}>Remove</Button>{/if}
      <Button variant="link" onclick={() => (editing = null)}>Cancel</Button>
      <Button variant="primary" type="submit" form={uid + '-form'} disabled={!complete}>{exists ? 'Save' : 'Add code'}</Button>
    {/snippet}
  </Dialog>
{/if}
