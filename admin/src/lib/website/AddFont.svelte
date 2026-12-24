<!-- Adds a font to a website, from the free library or from the owner's own files. -->
<script lang="ts">
  import { onMount } from 'svelte';
  import { api, type PlanStep } from '../api';
  import { auth } from '../stores/auth.svelte';
  import { live } from '../stores/live.svelte';
  import { requiresConfirmation } from '../plan';
  import PlanView from '../components/PlanView.svelte';
  import Alert from '../components/kit/Alert.svelte';
  import Badge from '../components/kit/Badge.svelte';
  import Button from '../components/kit/Button.svelte';
  import Dialog from '../components/kit/Dialog.svelte';
  import Field from '../components/kit/Field.svelte';
  import {
    catalog,
    download,
    missingLetters,
    nameFrom,
    readFile,
    sample,
    saved,
    store,
    styleNames,
    type LibraryRow,
    type NewFont,
    type SavedFont,
    type Upload
  } from './fontfiles';
  import { fontCollection, fontLibrary, fontName, fonts, weightNames, type FontKind, type SiteFont } from './fontset';
  import { message } from './publishing';

  let { own, add, close }: { own: SiteFont[]; add: (font: SiteFont) => void; close: () => void } = $props();
  const page = 30;
  let from = $state<'library' | 'upload'>('library');
  let rows = $state.raw<LibraryRow[]>([]);
  let earlier = $state.raw<SavedFont[]>([]);
  let search = $state('');
  let style = $state('');
  let vietnamese = $state(true);
  let shown = $state(page);
  let busy = $state('');
  let error = $state('');
  let plan = $state<PlanStep[] | null>(null);

  const ready = $derived(!!live.schema?.collections.some((c) => c.name === fontLibrary));
  const matches = $derived(
    rows.filter(
      (r) =>
        (!vietnamese || r.vietnamese) &&
        (!style || r.style === style) &&
        r.name.toLowerCase().includes(search.trim().toLowerCase()) &&
        !fonts.includes(r.name)
    )
  );
  const taken = (name: string) => own.some((f) => f.name.toLowerCase() === name.toLowerCase());

  onMount(() => {
    catalog().then(
      (list) => (rows = list),
      (e) => (error = message(e))
    );
    return () => {
      gone = true;
      stop.abort();
    };
  });
  $effect(() => {
    if (ready) saved().then((list) => (earlier = list), () => (earlier = []));
  });

  async function run(name: string, task: () => Promise<void>) {
    if (busy) return;
    busy = name;
    error = '';
    try {
      await task();
    } catch (e) {
      error = message(e);
    } finally {
      busy = '';
    }
  }
  function setup() {
    void run('setup', async () => {
      if (!plan) plan = (await api.createCollection(fontCollection, { dryRun: true })).plan;
      else {
        await api.createCollection(fontCollection, { confirm: requiresConfirmation(plan) });
        await live.refresh();
        plan = null;
      }
    });
  }

  // Each row is shown in its own font. Files come one at a time, and only for rows on the screen.
  const fetched: Record<string, Promise<NewFont>> = {};
  const stop = new AbortController();
  let samples = $state<Record<string, true>>({});
  let queue: LibraryRow[] = [];
  let working = false;
  let gone = false;
  const files = (row: LibraryRow) => {
    const known = fetched[row.id] ?? download(row, stop.signal);
    fetched[row.id] = known;
    known.catch(() => delete fetched[row.id]);
    return known;
  };
  async function work() {
    if (working) return;
    working = true;
    try {
      for (let row = queue.pop(); row && !gone; row = queue.pop()) {
        const font = await files(row);
        await sample('Sample ' + row.name, { files: [font.files.find((f) => f.weight.includes(' ') || f.weight === '400') ?? font.files[0]] });
        samples[row.name] = true;
      }
    } catch {
      // The names still show. Pressing Add says what is wrong.
      queue = [];
    } finally {
      working = false;
    }
  }
  function watch(node: HTMLElement, row: LibraryRow) {
    if (typeof IntersectionObserver === 'undefined') return;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const observer = new IntersectionObserver(([entry]) => {
      clearTimeout(timer);
      if (entry.isIntersecting && !samples[row.name])
        timer = setTimeout(() => {
          queue.unshift(row);
          void work();
        }, 350);
      else queue = queue.filter((r) => r !== row);
    });
    observer.observe(node);
    return {
      destroy() {
        clearTimeout(timer);
        observer.disconnect();
        queue = queue.filter((r) => r !== row);
      }
    };
  }
  function pick(row: LibraryRow) {
    void run(row.name, async () => {
      const font = await files(row);
      add({ ...(await store({ ...font, name: row.name }, 'library')), ...(font.vietnamese ? {} : { fallback: replacement(font.kind) }) });
    });
  }
  const replacement = (kind: FontKind) => (kind === 'serif' ? 'Lora' : 'Inter');

  let uploads = $state<Upload[]>([]);
  let name = $state('');
  let kind = $state<FontKind>('sans-serif');
  let missing = $state<string[]>([]);
  let fallback = $state('Inter');
  let licensed = $state(false);
  let trial = $state('');
  let count = 0;
  let picker = $state<HTMLInputElement>();
  let over = $state(false);
  function choose(list: FileList | null | undefined) {
    if (!list?.length) return;
    const chosen = [...list];
    void run('files', async () => {
      const read = await Promise.all(chosen.map(readFile));
      const next = [...uploads.filter((u) => !read.some((r) => r.weight === u.weight)), ...read];
      if (next.length > 9) throw Error('Add up to nine files for one font.');
      const id = 'Trial font ' + ++count;
      try {
        await sample(id, { files: next.map((u) => ({ weight: u.weight, parts: [{ data: u.data }] })) });
      } catch {
        throw Error('The browser cannot read this font. Export it again as WOFF2.');
      }
      uploads = next;
      trial = id;
      missing = missingLetters(id);
      name ||= nameFrom(chosen[0].name);
    });
  }
  const nameError = $derived.by(() => {
    if (!uploads.length || !name.trim()) return '';
    try {
      const clean = fontName(name);
      return taken(clean) ? 'This website already has a font with this name.' : '';
    } catch (e) {
      return message(e);
    }
  });
  const twice = $derived(new Set(uploads.map((u) => u.weight)).size < uploads.length);
  function upload() {
    void run('upload', async () => {
      const font = await store(
        {
          name: fontName(name),
          kind,
          vietnamese: !missing.length,
          licence: '',
          files: uploads.map((u) => ({ weight: u.weight, parts: [{ data: u.data }] }))
        },
        'upload'
      );
      add({ ...font, ...(missing.length ? { fallback } : {}) });
      close();
    });
  }
  const tab = 'min-h-10 rounded-full border-0 px-4 aria-pressed:bg-accent aria-pressed:text-on-accent';
  const line = 'flex items-center gap-3 border-b border-line-soft py-2.5';
</script>

<Dialog open size="lg" title="Add a font" onclose={close}>
  <div class="grid gap-4">
    <div class="flex w-fit flex-wrap gap-1 rounded-full bg-line-soft p-1" role="group" aria-label="Where the font comes from">
      <button class={tab} aria-pressed={from === 'library'} onclick={() => (from = 'library')}>Font library</button>
      <button class={tab} aria-pressed={from === 'upload'} onclick={() => (from = 'upload')}>Upload your own</button>
    </div>
    {#if error}<Alert tone="danger" flush>{error}</Alert>{/if}
    {#if !ready}
      {#if auth.isAdmin}
        <p class="m-0">The first font needs a place on your server for its files. You do this once for all websites.</p>
        {#if plan}<PlanView {plan} />{/if}
        <div><Button variant="primary" busy={busy === 'setup'} onclick={setup}>{plan ? 'Create the font storage' : 'Set up font storage'}</Button></div>
      {:else}<p class="m-0">Ask an administrator to add the first font. After that, you can add fonts too.</p>{/if}
    {:else if from === 'library'}
      <div class="grid gap-3 min-[560px]:grid-cols-[2fr_1fr]">
        <Field label="Search">
          {#snippet control(a)}<input {...a} class="w-full" type="search" placeholder="Name of a font" bind:value={search} oninput={() => (shown = page)} />{/snippet}
        </Field>
        <Field label="Style">
          {#snippet control(a)}<select {...a} class="w-full" bind:value={style} onchange={() => (shown = page)}>
              <option value="">All</option>
              {#each Object.entries(styleNames) as [id, label] (id)}<option value={id}>{label}</option>{/each}
            </select>{/snippet}
        </Field>
      </div>
      <label class="flex items-center gap-2.5"><input type="checkbox" bind:checked={vietnamese} />Only fonts with Vietnamese letters</label>
      <!-- svelte-ignore a11y_no_noninteractive_tabindex (keyboard users scroll the list) -->
      <div class="max-h-[42dvh] overflow-y-auto border-y border-line-soft" role="region" aria-label="Fonts" tabindex="0">
        {#each matches.slice(0, shown) as r (r.id)}<div class={line} use:watch={r}>
            <span class="min-w-0 flex-1">
              <span class="block truncate text-[22px] leading-[1.4]" style:font-family={samples[r.name] ? "'Sample " + r.name + "'" : undefined}>{r.name}{r.vietnamese ? ', phố cổ' : ''}</span>
              <span class="block text-sm text-muted">{r.name} · {styleNames[r.style]}{r.vietnamese ? '' : ' · no Vietnamese letters'}</span>
            </span>
            {#if taken(r.name)}<Badge tone="ok">Added</Badge>
            {:else}<Button size="sm" aria-label={'Add ' + r.name} busy={busy === r.name} disabled={!!busy} onclick={() => pick(r)}>Add</Button>{/if}
          </div>
        {:else}<p class="py-6 text-center">{rows.length ? 'No font matches. Try another name or style.' : 'Loading fonts…'}</p>{/each}
        {#if matches.length > shown}<Button variant="link" class="my-2" onclick={() => (shown += page)}>Show more fonts</Button>{/if}
      </div>
      <p class="m-0 text-sm text-muted">These fonts are free for websites. Contentera keeps a copy on your server, so visitors never contact a font service.</p>
    {:else}
      <input
        hidden
        multiple
        type="file"
        accept=".woff2,.woff,.ttf,.otf"
        aria-label="Font files"
        bind:this={picker}
        onchange={(e) => {
          choose(e.currentTarget.files);
          e.currentTarget.value = '';
        }}
      />
      <!-- svelte-ignore a11y_no_static_element_interactions (the button inside does the same) -->
      <div
        class={['grid justify-items-center gap-2 rounded-lg border border-dashed p-6 text-center', over ? 'border-accent bg-selected' : 'border-line']}
        ondragover={(e) => {
          e.preventDefault();
          over = true;
        }}
        ondragleave={() => (over = false)}
        ondrop={(e) => {
          e.preventDefault();
          over = false;
          choose(e.dataTransfer?.files);
        }}
      >
        <strong>{uploads.length ? 'Add another thickness' : 'Drop font files here'}</strong>
        <span class="text-sm text-muted">WOFF2, WOFF, TTF or OTF, up to 1 MB each. Add every thickness you need.</span>
        <Button variant={uploads.length ? 'default' : 'primary'} busy={busy === 'files'} onclick={() => picker?.click()}>Choose files</Button>
      </div>
      {#if uploads.length}
        <div class="grid gap-3 min-[560px]:grid-cols-2">
          <Field label="Font name" error={nameError || null}>
            {#snippet control(a)}<input {...a} class="w-full" maxlength="40" bind:value={name} />{/snippet}
          </Field>
          <Field label="Style">
            {#snippet control(a)}<select {...a} class="w-full" bind:value={kind} onchange={() => (fallback = replacement(kind))}>
                <option value="sans-serif">Sans serif</option>
                <option value="serif">Serif</option>
                <option value="cursive">Handwriting</option>
                <option value="monospace">Monospace</option>
              </select>{/snippet}
          </Field>
        </div>
        <div>
          {#each uploads as u, i (u.file + i)}<div class={line}>
              <span class="min-w-0 flex-1 truncate">{u.file}</span>
              <select aria-label={'Thickness of ' + u.file} bind:value={u.weight}>
                {#each Object.entries(weightNames) as [w, label] (w)}<option value={w}>{label}</option>{/each}
                <option value="100 900">All (variable font)</option>
              </select>
              <Button variant="link" size="sm" aria-label={'Leave out ' + u.file} onclick={() => (uploads = uploads.filter((x) => x !== u))}>Remove</Button>
            </div>{/each}
        </div>
        {#if twice}<Alert tone="warn" flush>Two files have the same thickness. Choose a different one for each file.</Alert>{/if}
        {#if missing.length}
          <Alert tone="warn" flush title={missing.length > 6 ? 'This font has no Vietnamese letters.' : 'Some Vietnamese letters are missing.'}>
            Missing: {missing.slice(0, 6).join(' ')}. Those letters show in a different font.
          </Alert>
          <Field label="For missing letters, use">
            {#snippet control(a)}<select {...a} class="w-full" bind:value={fallback}>{#each fonts as f (f)}<option>{f}</option>{/each}</select>{/snippet}
          </Field>
        {:else}
          <Alert tone="ok" flush title="Vietnamese and English letters are included.">
            <span class="text-[22px] leading-[1.6]" style:font-family={"'" + trial + "'"}>Đường phố, quán cà phê, Kyoto</span>
          </Alert>
        {/if}
        <label class="flex items-center gap-2.5"><input type="checkbox" bind:checked={licensed} />I have a licence to use this font on a website.</label>
      {/if}
      {#if earlier.some((f) => !taken(f.name))}
        <div>
          <h3 class="m-0 text-md">Uploaded for another website</h3>
          {#each earlier.filter((f) => !taken(f.name)) as f (f.name)}<div class={line}>
              <span class="min-w-0 flex-1 truncate">{f.name}</span>
              <Button size="sm" aria-label={'Add ' + f.name} onclick={() => add({ name: f.name, kind: f.kind, files: f.files, ...(f.vietnamese ? {} : { fallback: replacement(f.kind) }) })}>Add</Button>
            </div>{/each}
        </div>
      {/if}
    {/if}
  </div>
  {#snippet footer()}
    {#if from === 'upload' && uploads.length && ready}
      <Button variant="link" onclick={close}>Cancel</Button>
      <Button variant="primary" busy={busy === 'upload'} disabled={!licensed || !name.trim() || !!nameError || twice} onclick={upload}>Add font</Button>
    {:else}<Button variant="primary" onclick={close}>Done</Button>{/if}
  {/snippet}
</Dialog>
