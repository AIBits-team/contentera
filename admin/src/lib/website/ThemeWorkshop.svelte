<!--
  The workshop: the files of a theme draft beside a page of this website, drawn with it. Changes are saved and
  checked by themselves. The code runs only in the closed builder of the website service.
-->
<script lang="ts">
  import { onDestroy, onMount } from 'svelte';
  import Icon from '../components/Icon.svelte';
  import Alert from '../components/kit/Alert.svelte';
  import Button from '../components/kit/Button.svelte';
  import Dialog from '../components/kit/Dialog.svelte';
  import Field from '../components/kit/Field.svelte';
  import Spinner from '../components/kit/Spinner.svelte';
  import CodeLines from './CodeLines.svelte';
  import { aiFault, usualModel, writeTheme, type Suggestion } from './coder';
  import { checkDraft, encode, installDraft, openDraft, placeOf, where, writeDraft, zipOf, type Changes, type Checked, type Draft, type Place } from './drafts';
  import { loadSaved } from './fontfiles';
  import { modern } from './look';
  import type { Site } from './site';
  import { canHave, editManifest, newSection, showcase } from './themeauthor';
  import { DraftTheme } from './themed.svelte';
  import { count, replaceable, useTheme, type ThemeCard } from './themes';
  import ThemeStage from './ThemeStage.svelte';
  import { upgrade } from './upgrade';

  let { site, name, id, admin, code = true, installed, close }: {
    site: Site;
    /** The name of the website. */
    name: string;
    /** The draft. */
    id: string;
    admin: boolean;
    /** Shows the files. Without them, this only tries the theme on the pages. */
    code?: boolean;
    installed: (card: ThemeCard) => void;
    close: () => void;
  } = $props();
  const uid = $props.id();
  const life = new AbortController();
  const theme = new DraftTheme(() => void check());
  let draft = $state.raw<Draft>(),
    /** The text files as they are on the screen, and as the service has them. */
    text = $state<Record<string, string>>({}),
    saved: Record<string, string> = {},
    others = $state.raw<string[]>([]),
    path = $state('theme.json'),
    at = $state(0),
    checked = $state.raw<Checked>(),
    checking = $state(true),
    mistake = $state.raw<{ message: string; place?: Place }>(),
    failed = $state(''),
    behind = $state(false),
    busy = $state(false);
  let wish = $state(''),
    working = $state.raw<AbortController>(),
    suggestion = $state.raw<Suggestion<Record<string, string>>>(),
    aiProblem = $state('');
  let ask = $state<'' | 'section' | 'delete'>(''),
    label = $state(''),
    replaces = $state(''),
    picker = $state<HTMLInputElement>();
  const words = (e: unknown) => (e instanceof Error ? e.message : String(e));

  // Sections first, because people come for those.
  const rank = (p: string) => (p.startsWith('sections/') ? 0 : p.startsWith('parts/') ? 1 : p === 'styles.css' ? 2 : p === 'theme.json' ? 3 : 4);
  const paths = $derived([...new Set([...Object.keys(text), ...Object.keys(suggestion?.make ?? {})])].sort((a, b) => rank(a) - rank(b) || a.localeCompare(b)));
  const pages = $derived([...site.pages.map((p) => p.name), 'All sections']);
  /** The section whose file is open. */
  const section = $derived(/^sections\/(\w+)\.astro$/.exec(path)?.[1]);
  const shown = $derived.by(() => {
    if (!checked) return;
    const { pack } = checked;
    if (at === site.pages.length) return useTheme(showcase(pack.manifest, section), pack);
    return useTheme(modern(site.theme) ? site : upgrade(site, name), pack);
  });
  $effect(() => void loadSaved(shown?.theme?.fonts, checked?.pack));
  const drawn = $derived.by(() => {
    const all = Object.values(checked?.theme.sections ?? {});
    const own = all.filter((s) => s.replaces).length;
    if (!all.length) return 'Colors, fonts and shapes for the standard design.';
    return count(own, 'design') + (all.length > own ? ' and ' + count(all.length - own, 'extra section') : '') + ' drawn.';
  });

  async function load() {
    failed = '';
    behind = false;
    try {
      const { draft: found, files } = await openDraft(id);
      if (life.signal.aborted) return;
      draft = found;
      saved = Object.fromEntries(files.flatMap((f) => (f.text === undefined ? [] : [[f.path, f.text]])));
      text = { ...saved };
      others = files.filter((f) => f.text === undefined).map((f) => f.path);
      if (text[path] === undefined || path === 'theme.json') path = paths[0];
      await check();
    } catch (e) {
      failed = words(e);
      checking = false;
    }
  }
  onMount(load);

  let run = 0;
  /** Compiles the draft and shows it. Changes that are not saved are shown too, such as a suggestion. */
  async function check(changes: Changes = {}) {
    const mine = ++run;
    checking = true;
    try {
      const found = await checkDraft(id, changes, life.signal);
      if (mine !== run) return;
      theme.show(found);
      checked = found;
      mistake = undefined;
    } catch (e) {
      if (mine === run && !life.signal.aborted) mistake = { message: words(e), place: placeOf(e) };
    } finally {
      if (mine === run) checking = false;
    }
  }
  let timer = 0;
  let saving: Promise<void> = Promise.resolve();
  const unsaved = () => Object.fromEntries(Object.entries(text).filter(([p, t]) => saved[p] !== t));
  /** Saves files. Without a list, everything that somebody typed. */
  function save(changes?: Changes | Record<string, { data: string }>): Promise<void> {
    clearTimeout(timer);
    saving = saving.then(async () => {
      const next = changes ?? unsaved();
      if (!draft || behind) return;
      // Somebody typed something and took it back.
      if (!Object.keys(next).length) return void (checking && !suggestion && check());
      try {
        draft = await writeDraft(draft, next as Changes);
        for (const [p, t] of Object.entries(next)) {
          if (typeof t === 'string') saved[p] = t;
          else delete saved[p];
        }
        failed = '';
        if (!suggestion) void check();
      } catch (e) {
        failed = words(e);
        behind = (e as { status?: number }).status === 409;
      }
    });
    return saving;
  }
  function type(value: string) {
    text[path] = value;
    checking = true;
    clearTimeout(timer);
    timer = window.setTimeout(() => void save(), 700);
  }
  let warned = false;
  async function leave() {
    if (busy) return;
    await save();
    // Somebody who typed a lot and cannot save it should see why before it is gone.
    if (failed && !behind && !warned && Object.keys(unsaved()).length) {
      warned = true;
      failed += ' Close again to leave without the last change.';
      return;
    }
    close();
  }
  onDestroy(() => {
    clearTimeout(timer);
    life.abort();
    working?.abort();
    void loadSaved(site.theme?.fonts);
  });

  async function change(wanted: string) {
    if (!wanted.trim() || working) return;
    const mine = (working = new AbortController());
    aiProblem = '';
    suggestion = undefined;
    try {
      await save();
      const made = await writeTheme(
        $state.snapshot(text),
        path,
        wanted.trim(),
        (changes) =>
          checkDraft(id, changes, mine.signal).then(
            () => '',
            (e) => {
              const place = placeOf(e);
              if (!place) throw e;
              return words(e) + ' ' + where(place) + (place.code ? ': ' + place.code : '');
            }
          ),
        mine.signal,
        await usualModel(mine.signal)
      );
      if (mine.signal.aborted) return;
      suggestion = made;
      if (!(path in made.make)) path = Object.keys(made.make)[0];
      void check(made.make);
    } catch (e) {
      if (!mine.signal.aborted) aiProblem = aiFault(e);
    } finally {
      if (working === mine) working = undefined;
    }
  }
  /** Scrolls to the first line that is new or gone. */
  function toChange(node: HTMLElement) {
    const line = node.querySelector<HTMLElement>('ins, del');
    if (line) node.scrollTop = line.offsetTop - node.offsetTop - 60;
  }
  function take() {
    const { make } = suggestion!;
    Object.assign(text, make);
    suggestion = undefined;
    wish = '';
    void save();
  }
  function drop() {
    suggestion = undefined;
    if (text[path] === undefined) path = paths[0];
    void check();
  }

  /** The widgets that no section of the theme draws yet. */
  const free = $derived(replaceable.filter((k) => !Object.values(checked?.theme.sections ?? {}).some((s) => s.replaces === k)));
  const title = $derived(replaces || label.trim());
  const component = $derived(
    (title.normalize('NFD').replace(/[\u0300-\u036f]/g, '').match(/[a-z0-9]+/gi) ?? []).map((w) => w[0].toUpperCase() + w.slice(1)).join('').replace(/^\d+/, '').replace(/^[a-z]/, (c) => c.toUpperCase()).slice(0, 40)
  );
  const taken = $derived(!!component && text['sections/' + component + '.astro'] !== undefined);
  function add() {
    const { entry, path: file, text: first } = newSection(component, title, replaces || undefined);
    try {
      const { sections = {} } = JSON.parse(text['theme.json']);
      text['theme.json'] = editManifest(text['theme.json'], { sections: { ...sections, [component]: entry } });
    } catch {
      failed = 'theme.json has a typing mistake. Correct it first.';
      ask = '';
      return;
    }
    text[file] = first;
    path = file;
    if (!replaces) at = site.pages.length;
    ask = label = replaces = '';
    void save();
  }
  function erase() {
    const gone: Changes = { [path]: null };
    if (section)
      try {
        const { sections } = JSON.parse(text['theme.json']);
        delete sections[section];
        gone['theme.json'] = text['theme.json'] = editManifest(text['theme.json'], { sections });
      } catch {
        // The check says what is wrong with theme.json.
      }
    delete text[path];
    others = others.filter((p) => p !== path);
    path = paths[0];
    ask = '';
    void save(gone);
  }
  async function picture(file: File) {
    const file_ = 'assets/' + file.name.normalize('NFD').replace(/[^\w.-]+/g, '-').replace(/^[-.]+/, '');
    if (!canHave(file_)) return void (failed = 'Choose an SVG, PNG, JPG or WebP picture.');
    if (/\.svg$/i.test(file_)) {
      text[file_] = await file.text();
      return void save();
    }
    await save({ [file_]: { data: await encode(file) } });
    if (!failed && !others.includes(file_)) others = [...others, file_];
  }
  async function download() {
    busy = true;
    try {
      await save();
      const a = document.createElement('a');
      a.href = URL.createObjectURL(await zipOf(id));
      a.download = draft!.theme + '-' + draft!.version + '.zip';
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 10_000);
    } catch (e) {
      failed = words(e);
    } finally {
      busy = false;
    }
  }
  async function install() {
    busy = true;
    try {
      await save();
      if (!failed) installed(await installDraft(draft!));
    } catch (e) {
      const place = placeOf(e);
      if (place) mistake = { message: words(e), place };
      else failed = words(e);
    } finally {
      busy = false;
    }
  }
  const ready = $derived(!!checked && !checking && !mistake && !suggestion && !behind);
</script>

{#snippet problemText()}
  {#if mistake}<b class="block font-label">{mistake.message}</b>
    {#if mistake.place}<span class="block">{where(mistake.place)}{#if mistake.place.code}<code class="mt-1 block text-sm whitespace-pre-wrap wrap-anywhere">{mistake.place.code}</code>{/if}</span>{/if}{/if}
{/snippet}

<ThemeStage title={draft?.name ?? 'Theme draft'} site={shown} at={at === site.pages.length ? 0 : at} opened={theme} busy={mistake || failed ? '' : 'Drawing the theme…'} onclose={leave}>
  {#snippet bar()}
    {#if draft}<span class="text-sm text-muted">Draft of {draft.version}{draft.from ? ', copied from ' + draft.from : ''}</span>{/if}
    <select class="min-h-11 max-w-44" aria-label="Page" bind:value={at}>
      {#each pages as p, i (i)}<option value={i}>{p}</option>{/each}
    </select>
    {#if code}<Button disabled={!draft || busy} onclick={download}>Download</Button>{/if}
    {#if admin}<Button variant="primary" {busy} busyLabel="Installing" disabled={!ready} onclick={install}>Install</Button>
    {:else}<span class="text-sm text-muted">An administrator can install it.</span>{/if}
  {/snippet}
  {#snippet problem()}
    {#if failed}<Alert tone="danger" flush>{failed}{#snippet actions()}{#if behind || !draft}<Button size="sm" onclick={load}>Open it again</Button>{/if}{/snippet}</Alert>{/if}
    {#if !code && mistake}<Alert tone="danger" flush>{@render problemText()}</Alert>{/if}
  {/snippet}
  {#snippet before()}
    {#if code}
      <nav class="flex w-52 flex-none flex-col gap-0.5 overflow-auto border-r border-line-soft bg-panel px-3 py-4 max-lg:w-full max-lg:px-4.5 max-lg:border-r-0" aria-label="Files">
        <div class="hidden max-lg:block">
          <label class="text-sm font-label" for="{uid}-file">File</label>
          <select class="mt-1.5 block w-full" id="{uid}-file" bind:value={path}>{#each [...paths, ...others] as p (p)}<option>{p}</option>{/each}</select>
        </div>
        <div class="flex flex-col gap-0.5 max-lg:hidden">
          {#each [...paths, ...others] as p (p)}<button
              type="button"
              class="min-h-10 rounded-md border-0 bg-transparent px-3 text-left text-sm font-normal whitespace-normal text-fg wrap-anywhere aria-pressed:bg-selected aria-pressed:text-link"
              aria-pressed={path === p}
              onclick={() => (path = p)}>{p}{#if suggestion?.make[p] !== undefined}<span class="block text-link">Changed</span>{/if}</button>{/each}
        </div>
        <div class="mt-2 flex flex-col items-start max-lg:flex-row max-lg:flex-wrap">
          <Button variant="link" class="px-3!" disabled={!draft || !!suggestion} onclick={() => (ask = 'section')}>Add a section</Button>
          <Button variant="link" class="px-3!" disabled={!draft || !!suggestion} onclick={() => picker?.click()}>Add a picture</Button>
        </div>
        <input
          bind:this={picker} class="hidden" type="file" accept=".svg,.png,.jpg,.jpeg,.webp" aria-label="Picture for the theme"
          onchange={(e) => {
            const [file] = e.currentTarget.files ?? [];
            e.currentTarget.value = '';
            if (file) void picture(file);
          }}
        />
      </nav>
      <section class="flex w-[min(33rem,38vw)] flex-none flex-col border-r border-line-soft bg-panel max-lg:w-full max-lg:border-r-0 max-lg:border-b" aria-label="Code">
        <div class="flex flex-col gap-2.5 border-b border-line-soft px-4.5 py-3.5">
          <form
            class="flex flex-col gap-1.5"
            onsubmit={(e) => {
              e.preventDefault();
              void change(wish);
            }}
          >
            <label class="text-control font-label" for="{uid}-wish">Change it with AI</label>
            <div class="flex gap-2">
              <input class="min-w-0 flex-1" id="{uid}-wish" maxlength="1000" placeholder="Make the picture round" disabled={!draft || !!suggestion} bind:value={wish} />
              {#if working}<Button onclick={() => working?.abort()}>Stop</Button>
              {:else}<Button type="submit" disabled={!draft || !!suggestion || !wish.trim()}>Write</Button>{/if}
            </div>
          </form>
          {#if working}<div class="flex items-center gap-2.5 text-sm" role="status"><Spinner />Writing and checking...</div>
          {:else if aiProblem}<p class="m-0 text-sm text-danger-fg" role="alert">{aiProblem}</p>
          {:else if suggestion}<div class="flex flex-wrap items-center gap-2 rounded-md bg-selected px-3.5 py-3 text-sm" role="status">
              <span class="min-w-40 flex-1 wrap-anywhere">{suggestion.says || 'Look at the change, then decide.'} The preview shows it.</span>
              <Button variant="link" class="px-2.5!" onclick={drop}>Leave it</Button>
              <Button onclick={take}>Use it</Button>
            </div>{/if}
        </div>
        <div class="flex min-h-0 flex-1 flex-col p-4.5 max-lg:min-h-90">
          {#if suggestion?.make[path] !== undefined}
            {#key path}<div class="min-h-0 flex-1 overflow-auto max-lg:max-h-90 [&_pre]:max-h-none [&_pre]:[font-variant-ligatures:none]" use:toChange><CodeLines name={path} before={text[path] ?? ''} code={suggestion.make[path]} /></div>{/key}
          {:else if text[path] !== undefined}
            <textarea
              class="m-0 min-h-0 w-full flex-1 resize-none font-mono text-sm leading-relaxed [font-variant-ligatures:none] font-normal whitespace-pre-wrap max-lg:min-h-80"
              aria-label={'Code of ' + path}
              aria-describedby="{uid}-state"
              spellcheck="false"
              autocapitalize="off"
              autocomplete="off"
              readonly={!!suggestion || !!working || behind}
              value={text[path]}
              oninput={(e) => type(e.currentTarget.value)}
              onblur={() => void save()}
            ></textarea>
          {:else if draft}<p class="m-0 text-sm text-muted">This file is a picture or a font. Use it in the code as theme:{path}.</p>{/if}
          {#if draft && path !== 'theme.json' && !suggestion}<Button variant="link" class="mt-2 self-start px-0!" onclick={() => (ask = 'delete')}>Delete this file</Button>{/if}
        </div>
        <div class={['border-t border-line-soft px-4.5 py-3 text-sm', mistake ? 'text-danger-fg' : checking ? 'text-muted' : 'text-ok-fg']} id="{uid}-state" role="status">
          {#if checking}<span class="flex items-center gap-2.5"><Spinner size="sm" />Saving and checking...</span>
          {:else if mistake}{@render problemText()}
            {#if checked}<span class="mt-1 block text-muted">The preview shows the last version that worked.</span>{/if}
            <span class="mt-2 flex flex-wrap gap-2">
              {#if mistake.place && mistake.place.file !== path && text[mistake.place.file] !== undefined}<Button size="sm" onclick={() => (path = mistake!.place!.file)}>Open the file</Button>{/if}
              {#if !working}<Button size="sm" onclick={() => {
                  const { message, place } = mistake!;
                  if (place && text[place.file] !== undefined) path = place.file;
                  void change('Fix this mistake and change nothing else. ' + message + (place ? ' ' + where(place) + ' ' + (place.code ?? '') : ''));
                }}>Fix with AI</Button>{/if}
            </span>
          {:else if checked}<span class="flex items-start gap-2.5 [--color-icon-accent:currentColor]"><Icon name="check" size={20} /><span>No mistakes. {drawn}</span></span>{/if}
        </div>
      </section>
    {/if}
  {/snippet}
</ThemeStage>

{#if ask === 'section'}
  <Dialog open title="Add a section" onclose={() => (ask = '')}>
    <form
      id="{uid}-add"
      class="flex flex-col gap-4"
      onsubmit={(e) => {
        e.preventDefault();
        if (component && !taken) add();
      }}
    >
      <Field label="What it is" hint={replaces ? 'Every ' + replaces + ' on a website gets this design.' : 'People add it to a page from the widget library.'}>
        {#snippet control(a)}<select {...a} class="w-full" bind:value={replaces}>
            <option value="">A new section</option>
            {#each free as k (k)}<option value={k}>A design for {k}</option>{/each}
          </select>{/snippet}
      </Field>
      {#if !replaces}<Field label="Name" error={taken ? 'The theme has a section with this name.' : label.trim() && !component ? 'Use some letters without accents.' : null}>
          {#snippet control(a)}<input {...a} class="w-full" maxlength="40" placeholder="Bread of the day" bind:value={label} />{/snippet}
        </Field>
      {:else if taken}<p class="m-0 text-sm text-danger-fg" role="alert">The file sections/{component}.astro exists already.</p>{/if}
    </form>
    {#snippet footer()}
      <Button variant="link" onclick={() => (ask = '')}>Cancel</Button>
      <Button variant="primary" type="submit" form="{uid}-add" disabled={!component || taken}>Add</Button>
    {/snippet}
  </Dialog>
{:else if ask === 'delete'}
  <Dialog open title="Delete this file?" onclose={() => (ask = '')}>
    <p class="wrap-anywhere">{path} leaves the draft{path.startsWith('sections/') ? ', and its entry in theme.json too' : ''}. You cannot undo this.</p>
    {#snippet footer()}
      <Button variant="link" onclick={() => (ask = '')}>Cancel</Button>
      <Button variant="danger" onclick={erase}>Delete</Button>
    {/snippet}
  </Dialog>
{/if}
