<!--
  The scripts of the website's theme: what they do, their code, and a sealed page to try them. An administrator
  allows them for this website. The page comes from the website service. Its scripts
  see nothing but the page: no account, no storage, no other page. A browser cannot stop every contact with other
  servers (a navigation looks up the host first, WebRTC has no rule), so the screen does not promise that.
-->
<script lang="ts">
  import { onDestroy, onMount, untrack } from 'svelte';
  import { loadModels } from '../agent/models';
  import { serverModel } from '../agent/local';
  import { isMock } from '../api';
  import Icon from '../components/Icon.svelte';
  import Alert from '../components/kit/Alert.svelte';
  import Button from '../components/kit/Button.svelte';
  import Spinner from '../components/kit/Spinner.svelte';
  import CodeLines from './CodeLines.svelte';
  import { explainScript } from './coder';
  import { delivery, liveHost, local, message } from './publishing';
  import Segments from './Segments.svelte';
  import { editableSite, type Site } from './site';
  import ThemeStage from './ThemeStage.svelte';
  import { allowScripts, allowed, count, dayOf, listed, sectionFor, type ThemePack, type ThemeScript } from './themes';

  let { site, id, name, pack, admin, apply, close }: {
    site: Site;
    /** The saved website, which the service reads. */
    id: string;
    name: string;
    pack: ThemePack;
    /** Others can try the scripts, but not allow them. */
    admin: boolean;
    apply: (next: Site) => void;
    close: () => void;
  } = $props();
  const uid = $props.id();
  const life = new AbortController();
  const theme = $derived(site.package!);
  const on = $derived(allowed(site.package, pack.scripts));
  const all = $derived(on.length === pack.scripts.length);
  /** The pages that a script is on, by its file. */
  const places = $derived(
    Object.fromEntries(
      pack.scripts.map(({ file }) => [file, site.pages.filter((p) => p.blocks.some((b) => pack.uses[sectionFor(b, pack.manifest)?.name ?? '']?.includes(file)))])
    )
  );
  let at = $state(untrack(() => Math.max(0, site.pages.findIndex((p) => Object.values(places).some((list) => list.includes(p))))));
  let running = $state(true),
    keys = $state<Record<string, string>>({}),
    failed = $state(''),
    said = $state(''),
    reading = $state<Record<string, boolean>>({}),
    words = $state<Record<string, { text?: string; error?: string }>>({}),
    frame = $state<HTMLIFrameElement>();
  const side = $derived(running ? 'with' : 'without');
  const key = $derived(keys[side]);
  const kilo = (n: number) => Math.max(1, Math.round(n / 1000)) + ' KB';

  /** The draft from when this opened, with all scripts or with none. */
  async function build(which: string) {
    if (keys[which]) return;
    failed = '';
    if (!local) return void (failed = 'You can try scripts only on the computer that runs Contentera, at localhost.');
    if (!id) return void (failed = 'Save the website first. Then you can try the scripts here.');
    const document = editableSite(allowScripts(site, which === 'with' ? pack.scripts : []));
    try {
      keys[which] = (await delivery<{ key: string }>(id, 'test', { document, options: { sealed: true } }, life.signal)).key;
    } catch (e) {
      if (!life.signal.aborted) failed = message(e);
    }
  }
  onMount(() => void build('with'));
  onDestroy(() => life.abort());
  // The frame holds a page without scripts, which holds the sealed one. The outer page keeps its origin, or the
  // sealed page would refuse to be shown in it.
  // Scripts run in the frame and could send anything. A link can only choose one of the pages.
  function hear(e: MessageEvent) {
    const d = e.data as Record<string, unknown> | null;
    if (!key || e.source !== frame?.contentWindow?.frames[0] || d?.test !== key || d.kind !== 'go') return;
    const next = site.pages.findIndex((p) => p.path === d.path);
    if (next >= 0) at = next;
  }
  async function explain(script: ThemeScript) {
    words[script.file] = {};
    try {
      const models = isMock ? [] : (await loadModels(life.signal)).filter((m) => m.status === 'ready');
      if (!isMock && !models.length) throw Error('AI is offline. Ask an administrator to turn on the model.');
      const model = models.find((m) => m.preferred) ?? models[0];
      words[script.file] = { text: await explainScript(script, life.signal, serverModel(model?.id)) };
    } catch (e) {
      // Browsers have words of their own for a lost connection.
      words[script.file] = { error: e instanceof Error && !(e instanceof TypeError) ? e.message : 'AI did not answer. Try again.' };
    }
  }
</script>

<svelte:window onmessage={hear} />

<ThemeStage title={'Scripts of ' + theme.name} {site} {at} onclose={close}>
  {#snippet bar()}
    {#if site.pages.length > 1}<select class="min-h-11 max-w-50 rounded-pill" aria-label="Page" value={at} onchange={(e) => (at = +e.currentTarget.value)}>
        {#each site.pages as p, i (p.id)}<option value={i}>{p.name}</option>{/each}
      </select>{/if}
    <div class="w-60"><Segments
        label="What to show"
        options={[['with', 'With scripts'], ['without', 'Without']]}
        value={side}
        choose={(v) => {
          running = v === 'with';
          void build(v);
        }}
      /></div>
  {/snippet}
  {#snippet before()}
    <aside class="flex w-100 flex-none flex-col border-r border-line-soft bg-panel max-lg:w-full max-lg:border-r-0 max-lg:border-b" aria-label="Scripts">
      <div class="flex min-h-0 flex-1 flex-col gap-3.5 overflow-auto p-5 max-lg:flex-none max-lg:p-4">
        <p class="m-0 text-md">
          {theme.name} {theme.version} brings {count(pack.scripts.length, 'script')}. {pack.scripts.length === 1 ? 'It runs' : 'They run'} in the browser of your visitors, and only after {admin ? 'you allow' : 'an administrator allows'} {pack.scripts.length === 1 ? 'it' : 'them'}.
        </p>
        <Alert tone="warn" flush>An allowed script can see what people do and type on this website. Allow it only if you trust the author.</Alert>
        {#each pack.scripts as s (s.file)}
          {@const found = places[s.file]}
          {@const says = words[s.file]}
          <section class="flex flex-col gap-2.5 border-t border-line-soft pt-3.5" aria-label={s.label}>
            <div class="flex gap-3">
              <span class="flex-none text-link"><Icon name="settings" size={20} /></span>
              <div class="min-w-0 text-sm text-muted wrap-anywhere">
                <h3 class="m-0 text-md font-label text-fg">{s.label}{#if on.includes(s) && !all}<span class="tag ok ml-2">Allowed</span>{/if}</h3>
                <p class="m-0">{s.does}. {found.length ? 'On ' + (found.length > 3 ? found.length + ' pages' : listed(found.map((p) => p.name))) + '.' : 'No page uses it yet.'}</p>
                <p class="m-0">{s.file}, {kilo(s.size)}{s.file.endsWith('.svelte') ? ' with Svelte' : ''}</p>
              </div>
            </div>
            <div class="flex flex-wrap gap-2">
              <Button size="sm" aria-expanded={!!reading[s.file]} aria-controls="{uid}-{s.file}" onclick={() => (reading[s.file] = !reading[s.file])}>{reading[s.file] ? 'Hide the code' : 'Read the code'}</Button>
              <Button size="sm" disabled={!!says && !says.text && !says.error} onclick={() => explain(s)}>Explain with AI</Button>
            </div>
            {#if says}<div class="rounded-md bg-selected px-3.5 py-3 text-sm wrap-anywhere" role="status">
                {#if says.text}{says.text}<span class="mt-1.5 block text-fg-2">Written by AI. It can be wrong.</span>
                {:else if says.error}{says.error}
                {:else}<span class="flex items-center gap-2.5"><Spinner />Reading the code…</span>{/if}
              </div>{/if}
            <div id="{uid}-{s.file}" hidden={!reading[s.file]}>{#if reading[s.file]}<CodeLines name={s.label} code={s.code} />{/if}</div>
          </section>
        {/each}
      </div>
      <div class="flex flex-none flex-col gap-2.5 border-t border-line-soft bg-panel px-5 pt-3.5 pb-4.5 max-lg:fixed max-lg:inset-x-0 max-lg:bottom-0 max-lg:z-1 max-lg:px-4 max-lg:py-3">
        <p class="m-0 text-sm text-muted" role="status">
          {#if said}{said}
          {:else if !admin}Only an administrator can allow scripts. You can try them.
          {:else if all}Allowed for this website on {dayOf(theme.scripts![on[0].file].on)}.
          {:else}Only for this website and this version of the scripts.{/if}
        </p>
        <div class="flex flex-wrap justify-end gap-2">
          {#if !admin}<Button variant="primary" onclick={close}>Close</Button>
          {:else if all}
            <Button
              variant="link"
              onclick={() => {
                apply(allowScripts(site, []));
                said = 'They are off in your draft. Your pages work without them.';
              }}>Turn {pack.scripts.length === 1 ? 'it' : 'them'} off</Button>
            <Button variant="primary" onclick={close}>Done</Button>
          {:else}
            <Button variant="link" onclick={close}>{on.length ? 'Not now' : 'Keep ' + (pack.scripts.length === 1 ? 'it' : 'them') + ' off'}</Button>
            <Button
              variant="primary"
              class="max-w-full wrap-anywhere"
              onclick={() => {
                apply(allowScripts(site, pack.scripts));
                said = 'Allowed in your draft. Visitors get them after you publish.';
              }}>Allow on {name}</Button>
          {/if}
        </div>
      </div>
    </aside>
  {/snippet}
  {#snippet problem()}
    <p class="m-0 text-sm text-fg-2">Try it here. In this preview the scripts are sealed off: they see only this page, not your account or your other content.</p>
  {/snippet}
  {#snippet content()}
    {#if key}{#key key + at}<iframe class="block size-full border-0 bg-white" title="Your page {running ? 'with' : 'without'} scripts" sandbox="allow-scripts allow-same-origin" src={'http://' + liveHost + '/_test/' + key + site.pages[at].path} bind:this={frame}></iframe>{/key}
    {:else if failed}<div class="p-6"><Alert tone="warn" flush>{failed}{#snippet actions()}<Button size="sm" onclick={() => build(side)}>Try again</Button>{/snippet}</Alert></div>
    {:else}<p class="m-0 p-10 text-center text-sm text-muted" role="status">Building the page…</p>{/if}
  {/snippet}
</ThemeStage>
