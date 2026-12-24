<!-- The test page: the website service shows the draft with its outside code, and this lists what ran and what failed. -->
<script lang="ts">
  import { onMount } from 'svelte';
  import Alert from '../components/kit/Alert.svelte';
  import Button from '../components/kit/Button.svelte';
  import { codes, type Purpose } from './connections';
  import { address, type Choice } from './consent';
  import { delivery, liveHost, local, message } from './publishing';
  import { editableSite, type Site } from './site';
  import type { Snippet } from './snippets';

  let { site, id, close, edit }: { site: Site; id: string; close: () => void; edit: (s: Snippet) => void } = $props();
  type Fault = { id?: string; file?: string; line?: number; text: string };
  let key = $state(''),
    path = $state('/'),
    ready = $state(false),
    problem = $state(''),
    choice = $state.raw<Choice>({}),
    faults = $state.raw<Fault[]>([]),
    frame = $state<HTMLIFrameElement>();
  const controller = new AbortController();
  const page = $derived(site.pages.find((p) => p.path === path));
  const used = $derived(codes(site));

  async function start() {
    key = problem = '';
    ready = false;
    choice = {};
    faults = [];
    if (!local) return void (problem = 'The test page opens on the computer that runs Contentera, at localhost.');
    if (!id) return void (problem = 'Save the website first. Then the test page can open.');
    try {
      key = (await delivery<{ key: string }>(id, 'test', { document: editableSite(site) }, controller.signal)).key;
    } catch (e) {
      if (!controller.signal.aborted) problem = message(e);
    }
  }
  onMount(() => {
    void start();
    return () => controller.abort();
  });
  function show(next: string) {
    if (!site.pages.some((p) => p.path === next)) return;
    ready = false;
    path = next;
  }
  // The code under test runs in the frame and could send anything, so everything here is shown as plain text.
  function hear(e: MessageEvent) {
    const d = e.data as Record<string, unknown> | null;
    if (!key || e.source !== frame?.contentWindow || d?.test !== key) return;
    if (d.kind === 'ready') {
      ready = true;
      faults = [];
    } else if (d.kind === 'choice') choice = { ...(d.choice as Choice) };
    else if (d.kind === 'go') show(String(d.path));
    else if (d.kind === 'error' && faults.length < 50)
      faults = [
        ...faults,
        {
          id: typeof d.id === 'string' ? d.id : undefined,
          file: typeof d.file === 'string' ? d.file : undefined,
          line: typeof d.line === 'number' ? d.line : undefined,
          text: String(d.text).slice(0, 500)
        }
      ];
  }
  const allowed = (needs: readonly Purpose[]) => !needs.length || !!site.banner?.own || needs.some((p) => choice[p]);
  const rows = $derived([
    ...used.map((c) => {
      const { snippet } = c;
      const found = faults.filter((f) =>
        snippet ? f.id === snippet.id : !!f.file && c.service !== 'search' && f.file === address[c.service!](c.code)
      );
      const away = !!snippet?.pages && !snippet.pages.includes(page?.id ?? '');
      const state = found.length ? 'Error' : away || !allowed(c.needs) ? 'Waits' : ready ? 'Ran' : 'Loading';
      const note = found.length
        ? 'The code stopped with an error. The rest of the page still works.'
        : away
          ? snippet!.pages!.length > 1
            ? 'Not on this page. Choose one of its pages to try it.'
            : 'Only on ' + site.pages.find((p) => p.id === snippet!.pages![0])?.name + '. Choose that page to try it.'
          : state === 'Waits'
            ? 'Needs the visitor to accept ' + c.needs.join(' or ') + '.'
            : state === 'Ran'
              ? 'No errors.'
              : '';
      return { key: c.key, name: c.name, state, note, snippet, found };
    }),
    ...(site.code ?? [])
      .filter((s) => !used.some((c) => c.key === 'code:' + s.id))
      .map((s) => ({
        key: 'code:' + s.id,
        name: s.name,
        state: 'Off',
        note: s.off ? 'You turned this code off.' : 'It has no page to run on.',
        snippet: s,
        found: [] as Fault[]
      }))
  ]);
  /** Errors that no single piece of code can be named for. */
  const others = $derived(faults.filter((f) => !rows.some((r) => r.found.includes(f))));
</script>

<svelte:window onmessage={hear} />

{#snippet detail(f: Fault, code = '')}
  {@const text = f.line ? code.split('\n')[f.line - 1]?.trim().slice(0, 200) : ''}
  <code class="mt-2 block rounded-md bg-page p-3 font-mono text-sm whitespace-pre-wrap wrap-anywhere">{f.text}{f.line ? '\nLine ' + f.line + (text ? ': ' + text : '') : ''}</code>
{/snippet}

<div class="flex flex-wrap items-center gap-3">
  <div class="flex-[1_1_300px]">
    <h1 class="m-0 text-xl">Test page</h1>
    <p class="mx-0 mt-1.5 mb-0 text-sm text-muted">Your code really runs here, so its provider may count this visit. Visitors do not see this page.</p>
  </div>
  <button onclick={() => void start()}>Start again</button>
  <Button variant="link" onclick={close}>Back to connections</Button>
</div>
{#if problem}<Alert tone="danger" flush>{problem}</Alert>{/if}
<div class="grid grid-cols-[minmax(0,1.35fr)_minmax(0,1fr)] items-start gap-5 @max-[900px]:grid-cols-1">
  <div class="h-155 max-h-[75dvh] overflow-hidden rounded-lg bg-white shadow-card">
    {#if key}
      {#key key + path}
        <iframe
          class="block size-full border-0"
          title="Test page"
          sandbox="allow-scripts allow-same-origin allow-forms allow-popups"
          src={'http://' + liveHost + '/_test/' + key + path}
          bind:this={frame}
        ></iframe>
      {/key}
    {:else if !problem}<p class="m-6 text-[#172125]" role="status">Building the test page…</p>{/if}
  </div>
  <section class="min-w-0 rounded-lg bg-panel p-6 shadow-card @max-[900px]:p-4" aria-label="What happened">
    <h2 class="mx-0 mt-0 mb-3.5 text-lg">What happened</h2>
    <label class="mb-4 block font-label">
      Page<select class="mt-1.5 box-border block w-full font-normal" value={path} onchange={(e) => show(e.currentTarget.value)}>
        {#each site.pages as p (p.id)}<option value={p.path}>{p.name}</option>{/each}
      </select>
    </label>
    <div aria-live="polite">
      {#each rows as r (r.key)}
        <div class="border-t border-line-soft py-4">
          <div class="flex flex-wrap items-center gap-2">
            <b class="min-w-0 flex-[1_1_110px] font-label wrap-anywhere">{r.name}</b>
            <span class={['tag', r.state === 'Ran' && 'ok', r.state === 'Error' && 'warn']}>{r.state}</span>
          </div>
          {#if r.note}<p class="mx-0 mt-1 mb-0 text-sm text-muted">{r.note}</p>{/if}
          {#each r.found.slice(0, 5) as f, i (i)}{@render detail(f, r.snippet?.code)}{/each}
          {#if r.found.length && r.snippet}<Button variant="link" class="mt-1.5 -ml-3" onclick={() => edit(r.snippet!)}>Edit code</Button>{/if}
        </div>
      {/each}
      {#if others.length}
        <div class="border-t border-line-soft py-4">
          <div class="flex items-center gap-2"><b class="flex-1 font-label">Other errors</b><span class="tag warn">Error</span></div>
          <p class="mx-0 mt-1 mb-0 text-sm text-muted">These came from code that another file started.</p>
          {#each others.slice(0, 5) as f, i (i)}{@render detail(f)}{/each}
        </div>
      {/if}
    </div>
  </section>
</div>
