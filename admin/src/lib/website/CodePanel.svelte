<!-- The Code tab: JavaScript and styles of one element, or everything inside a Code widget. -->
<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import Icon from '../components/Icon.svelte';
  import Button from '../components/kit/Button.svelte';
  import CodeWriter from './CodeWriter.svelte';
  import { writeCode, type Suggestion } from './coder';
  import { cssFault, jsLimit, moments, tailwindFault, widget, type ElementCode, type Moment } from './element';
  import { codeNeeds, type Need } from './snippets';
  import type { Block, Site } from './site';

  let {
    site,
    page,
    index,
    save,
    test
  }: {
    site: Site;
    page: string;
    index: number;
    /** `merge` keeps typing one step to undo. */
    save: (b: Block, merge?: boolean) => void;
    test: () => void;
  } = $props();
  const uid = $props.id();
  type Part = 'html' | 'js' | 'css' | 'tailwind';
  const block = $derived(site.pages.find((p) => p.id === page)!.blocks[index]);
  const code = $derived<ElementCode>(block.code ?? {});
  const box = $derived(block.kind === widget);
  const thing = $derived(block.kind === 'Button' ? 'button' : block.kind === 'Image' ? 'picture' : box ? 'widget' : 'section');
  let kind = $state<'html' | 'js' | 'css'>(untrack(() => (block.kind === widget ? 'html' : 'js')));
  let suggestion = $state<Suggestion<ElementCode> | null>(null);
  let writer = $state<{ ask: (text: string) => Promise<void> }>();
  const parts: Part[] = ['html', 'js', 'css', 'tailwind'];
  const read = (c: ElementCode) => Object.fromEntries(parts.map((p) => [p, c[p] ?? ''])) as Record<Part, string>;
  /** What the fields show. Text with a mistake stays here until it is right. */
  let text = $state(untrack(() => read(code)));
  let stored = untrack(() => read(code));
  $effect(() => {
    // Undo and AI change the code from outside.
    const now = read(code);
    for (const p of parts) if (now[p] !== stored[p]) text[p] = now[p];
    stored = now;
  });

  let unknown = $state.raw<string[]>([]),
    syntax = $state('');
  const faults = $derived({
    html: text.html.length > 20_000 ? 'This HTML is too long. Use up to 20,000 characters.' : '',
    js: text.js && jsLimit(text.js),
    css: text.css && cssFault(text.css),
    tailwind: text.tailwind && tailwindFault(text.tailwind)
  });
  /** JavaScript with a mistake is saved, but cannot be published. Everything else has to be right first. */
  const wrong = $derived(kind === 'js' ? faults.js || syntax : faults[kind]);
  const kept = $derived(kind === 'js' ? !faults.js : !faults[kind]);
  const tidy = (p: Part, value: string) => (p === 'tailwind' ? value.trim().split(/\s+/).join(' ') : value.replace(/\r\n?/g, '\n').trim());

  $effect(() => {
    const { js } = text;
    const inBox = box;
    if (!js.trim()) return void (syntax = '');
    let stale = false;
    const later = setTimeout(() => void import('./syntax').then(({ jsFault }) => stale || (syntax = jsFault(js, inBox))), 500);
    return () => {
      stale = true;
      clearTimeout(later);
    };
  });
  $effect(() => {
    const { tailwind, css } = text;
    if (box || !tailwind.trim() || faults.tailwind || faults.css) return void (unknown = []);
    let stale = false;
    const later = setTimeout(
      () =>
        void import('./styling')
          .then(({ elementCss }) => elementCss([['c-check', { tailwind, css }]]))
          .then((made) => stale || (unknown = made.unknown))
          .catch(() => {}),
      500
    );
    return () => {
      stale = true;
      clearTimeout(later);
    };
  });

  function store(next: ElementCode, merge = false) {
    const clean = { ...next };
    for (const p of parts) if (!clean[p]) delete clean[p];
    const empty = !box && !clean.js && !clean.css && !clean.tailwind;
    if (!clean.js && !box) {
      delete clean.on;
      delete clean.needs;
      delete clean.off;
    }
    save({ ...block, code: empty ? undefined : clean }, merge);
  }
  let timer: ReturnType<typeof setTimeout> | undefined;
  let waiting: Part | undefined;
  function flush(merge = true) {
    clearTimeout(timer);
    const p = waiting;
    waiting = undefined;
    if (!p || faults[p]) return;
    const value = tidy(p, text[p]);
    if (value === (code[p] ?? '')) return;
    stored = { ...stored, [p]: value };
    store({ ...code, [p]: value, ...(p === 'js' && !box && !code.js ? { on: 'click', needs: 'necessary' } : {}) }, merge);
  }
  function type(p: Part, value: string) {
    text[p] = value;
    if (waiting && waiting !== p) flush();
    waiting = p;
    clearTimeout(timer);
    timer = setTimeout(flush, 400);
  }
  onDestroy(() => clearTimeout(timer));

  const tabs = $derived([...(box ? [['html', 'HTML']] : []), ['js', 'JavaScript'], ['css', 'Stylesheet']] as ['html' | 'js' | 'css', string][]);
  const names = $derived({ html: 'HTML', js: 'JavaScript', css: box ? 'Stylesheet' : 'Your own CSS' });
  const notes = $derived({
    html: 'You can use Tailwind classes here.',
    js: box ? 'Used only inside this widget.' : 'Without script tags. The word element stands for this ' + thing + '.',
    css: 'For what Tailwind has no class for. ' + (box ? 'Used only inside this widget.' : 'The sign & stands for this ' + thing + '.')
  });
  const has = (c: ElementCode, k: 'html' | 'js' | 'css') => !!(k === 'css' ? c.css || c.tailwind : c[k]);
  const written = $derived(box ? !!(code.html || code.js) : !!(code.js || code.css || code.tailwind));
  /** Opens the part that a suggestion changes. */
  $effect(() => {
    if (!suggestion) return;
    const { make } = suggestion;
    untrack(() => {
      const changed = tabs.find(([k]) => make[k] !== code[k] || (k === 'css' && make.tailwind !== code.tailwind));
      if (changed) kind = changed[0];
    });
  });
  const codeClass = 'mt-1.5 box-border block w-full font-mono text-sm font-normal whitespace-pre-wrap wrap-anywhere';
  const labelClass = 'block text-control font-label';
  const noteClass = 'mt-1.5 block text-sm font-normal text-muted';
  const preClass = 'm-0 max-h-80 overflow-auto rounded-md bg-page p-3 font-mono text-sm whitespace-pre-wrap wrap-anywhere';
</script>

<h2 class="m-0 text-lg">Code</h2>
<p class="mx-0 mt-1.5 mb-4.5 text-sm text-muted">
  {box ? 'What this widget is made of. It runs in its closed box.' : 'Your own code for this ' + thing + ' only.'}
</p>
<CodeWriter
  bind:this={writer}
  bind:suggestion
  hint={box ? 'A calculator for the price of a walk, per person' : block.kind === 'Button' ? 'Make it round, and show Opening... after a click' : 'Let it glow softly when it scrolls into view'}
  label={written ? 'Change the code' : 'Write the code'}
  take="Use this code"
  offline="AI is offline. Ask an administrator to turn on the model. You can still write the code yourself."
  write={(wish, signal, model) => writeCode(site, { page, index }, wish, signal, model)}
  use={(made) => store(made)}
/>
<div class="mb-3.5 flex gap-0.5 rounded-[22px] bg-page p-1" role="group" aria-label="Kind of code">
  {#each tabs as [k, label] (k)}
    <button
      class="min-h-10 flex-auto rounded-[20px] border-0 bg-transparent px-1.5 whitespace-nowrap text-sm aria-pressed:bg-panel aria-pressed:shadow-card"
      aria-pressed={kind === k}
      onclick={() => (kind = k)}
    >
      {#if has(suggestion?.make ?? code, k)}<span class="mr-1.25 inline-block size-1.75 rounded-[50%] bg-accent align-middle"></span>{/if}{label}
    </button>
  {/each}
</div>
{#if suggestion}
  {@const { make } = suggestion}
  <p class="mx-0 mt-0 mb-2 text-sm text-muted">Suggested by AI, not in use yet</p>
  <!-- svelte-ignore a11y_no_noninteractive_tabindex (both scroll, so the keyboard must reach them) -->
  {#if kind === 'css' && make.tailwind}<pre class={[preClass, 'mb-2.5']} tabindex="0" aria-label="Suggested Tailwind classes">{make.tailwind}</pre>{/if}
  <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
  {#if make[kind]}<pre class={preClass} tabindex="0" aria-label={'Suggested ' + names[kind]}>{make[kind]}</pre>
  {:else if !(kind === 'css' && make.tailwind)}<p class="m-0 text-sm text-muted">Nothing here.</p>{/if}
  {#if kind === 'js' && make.js && !box}<p class="mx-0 mt-2 mb-0 text-sm text-muted">Starts when: {moments[make.on ?? 'click'].toLowerCase()}. {codeNeeds[make.needs ?? 'necessary'].label}.</p>{/if}
{:else}
  {#if kind === 'css' && !box}
    <div class="mb-4.5">
    <label class={labelClass}>
      Tailwind classes<textarea
        class={[codeClass, 'min-h-21', faults.tailwind && 'border-danger-fg!']}
        rows="3"
        spellcheck="false"
        autocapitalize="off"
        placeholder="rounded-full hover:shadow-lg"
        aria-invalid={!!faults.tailwind}
        aria-describedby={uid + '-classes'}
        value={text.tailwind}
        oninput={(e) => type('tailwind', e.currentTarget.value)}
        onblur={() => flush()}></textarea>
    </label>
    <div id={uid + '-classes'}>
      {#if faults.tailwind}<span class="mt-1.5 block text-sm font-normal text-danger-fg" role="alert">{faults.tailwind}</span>
      {:else if unknown.length}<span class="mt-1.5 block text-sm font-normal text-warn-fg wrap-anywhere" role="status">Tailwind does not know {unknown.join(', ')}. Check the spelling.</span>
      {:else}<span class={noteClass}>Go into the CSS file of this page, not into the HTML.</span>{/if}
    </div>
    </div>
  {/if}
  <label class={labelClass}>
    {names[kind]}<textarea
      class={[codeClass, 'min-h-35', wrong && 'border-danger-fg!']}
      rows={kind === 'css' && !box ? 6 : 10}
      spellcheck="false"
      autocapitalize="off"
      autocomplete="off"
      aria-invalid={!!wrong}
      aria-describedby={uid + '-note'}
      value={text[kind]}
      oninput={(e) => type(kind, e.currentTarget.value)}
      onblur={() => flush()}></textarea>
  </label>
  {#if !wrong}<span class={noteClass} id={uid + '-note'}>{notes[kind]}</span>{/if}
  {#if wrong}
    <p id={uid + '-note'} class="mt-2! mb-3 text-sm text-danger-fg wrap-anywhere" role="alert">{wrong}{kept ? '' : ' This change is not saved yet.'}</p>
    {#if kept}<button onclick={() => void writer?.ask('Fix this mistake in the ' + names[kind] + ' and change nothing else. ' + wrong)}><Icon name="spark" size={18} /> Fix with AI</button>{/if}
  {/if}
  {#if kind === 'js' && code.js && !box}
    <div class="mt-4.5 flex flex-col gap-4.5">
      <label class={labelClass}>
        Starts when<select class="mt-1.5 box-border block w-full font-normal" value={code.on} onchange={(e) => store({ ...code, on: e.currentTarget.value as Moment })}>
          {#each Object.entries(moments) as [id, label] (id)}<option value={id}>{label}</option>{/each}
        </select>
      </label>
      {@render permission('Right for your own code that follows nobody.', 'Before that, the code does nothing.')}
    </div>
  {/if}
  <p class="mx-0 mt-4 mb-0 text-sm text-muted">
    {kind === 'css' && !box ? 'You see the style on the page right away.' : (box ? 'Code' : 'JavaScript') + ' does not run while you edit.'}
  </p>
  <Button variant="link" class="-ml-3.5" onclick={test}>Open test page</Button>
{/if}

{#snippet permission(own: string, later: string)}
  <div>
  <label class={labelClass}>
    When it may run<select aria-describedby={uid + '-when'} class="mt-1.5 box-border block w-full font-normal" value={code.needs} onchange={(e) => store({ ...code, needs: e.currentTarget.value as Need })}>
      {#each ['necessary', 'statistics', 'marketing'] as const as n (n)}<option value={n}>{codeNeeds[n].label}</option>{/each}
    </select>
  </label>
  <span class={noteClass} id={uid + '-when'}>{code.needs === 'necessary' ? own : later}</span>
  </div>
{/snippet}
