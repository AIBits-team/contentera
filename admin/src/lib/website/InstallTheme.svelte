<!-- Installs a theme from a file. Shows first what the theme brings, or why it cannot be installed. -->
<script lang="ts">
  import Icon from '../components/Icon.svelte';
  import Alert from '../components/kit/Alert.svelte';
  import Button from '../components/kit/Button.svelte';
  import Dialog from '../components/kit/Dialog.svelte';
  import { delivery } from './publishing';
  import ThemeFact from './ThemeFact.svelte';
  import ThemePreview from './ThemePreview.svelte';
  import { count, listed, partsOf, type ThemeCard } from './themes';

  let { sample, installed, use, close }: {
    /** Contentera has a theme to start with, and nobody installed it yet. */
    sample: boolean;
    installed: (card: ThemeCard) => void;
    use: (card: ThemeCard) => void;
    close: () => void;
  } = $props();
  type Author = { file: string; line?: number; code?: string };
  let step = $state<'choose' | 'wait' | 'ready' | 'broken' | 'done'>('choose'),
    file = $state(''),
    token = '',
    card = $state.raw<ThemeCard>(),
    known = $state(false),
    reason = $state(''),
    author = $state.raw<Author>(),
    over = $state(false),
    busy = $state(false),
    copied = $state(false);
  let picker = $state<HTMLInputElement>();
  let request: AbortController | undefined;
  const parts = $derived(card && partsOf(card));

  function restart() {
    request?.abort();
    step = 'choose';
    copied = false;
  }
  function refuse(e: unknown) {
    reason = e instanceof Error ? e.message : String(e);
    author = (e as { details?: { author?: Author } }).details?.author;
    step = 'broken';
  }
  async function check(chosen?: File) {
    const now = (request = new AbortController());
    file = chosen?.name ?? 'field-notes.zip';
    step = 'wait';
    try {
      if (chosen && chosen.size > 10_000_000) throw Error('The theme is larger than 10 MB.');
      const options = chosen ? { zip: await encode(chosen) } : { sample: true };
      const found = await delivery<{ token: string; theme: ThemeCard; installed: boolean }>('', 'theme-check', { options }, now.signal);
      ({ token, theme: card, installed: known } = found);
      step = 'ready';
    } catch (e) {
      if (!now.signal.aborted) refuse(e);
    }
  }
  const encode = (f: File) =>
    new Promise<string>((ok, no) => {
      const reader = new FileReader();
      reader.onload = () => ok(String(reader.result).split(',')[1] ?? '');
      reader.onerror = () => no(Error('This file cannot be read.'));
      reader.readAsDataURL(f);
    });
  async function install() {
    busy = true;
    try {
      card = (await delivery<{ theme: ThemeCard }>('', 'theme-install', { options: { token } })).theme;
      installed(card);
      step = 'done';
    } catch (e) {
      refuse(e);
    } finally {
      busy = false;
    }
  }
  const place = $derived(author && author.file + (author.line ? ', line ' + author.line : '') + (author.code ? '\n' + author.code : ''));
  async function copy() {
    await navigator.clipboard.writeText([file, reason, place].filter(Boolean).join('\n'));
    copied = true;
  }
  function leave() {
    request?.abort();
    close();
  }
</script>

<Dialog open title="Install a theme" onclose={() => !busy && leave()}>
  {#if step === 'choose'}
    <button
      class={['flex w-full flex-col items-center gap-2 rounded-lg border-[1.5px] border-dashed px-5 py-8.5 text-center', over ? 'border-accent bg-selected' : 'border-line bg-transparent']}
      onclick={() => picker?.click()}
      ondragover={(e) => {
        e.preventDefault();
        over = true;
      }}
      ondragleave={() => (over = false)}
      ondrop={(e) => {
        e.preventDefault();
        over = false;
        const [dropped] = e.dataTransfer?.files ?? [];
        if (dropped) void check(dropped);
      }}
    >
      <span class="text-link"><Icon name="add" size={28} /></span>
      <b class="text-md font-label text-fg">Drop a theme file here</b>
      <span class="text-sm font-normal text-muted">A .zip file, up to 10 MB</span>
    </button>
    <input
      bind:this={picker}
      class="hidden"
      type="file"
      accept=".zip,application/zip"
      aria-label="Theme file"
      onchange={(e) => {
        const [chosen] = e.currentTarget.files ?? [];
        e.currentTarget.value = '';
        if (chosen) void check(chosen);
      }}
    />
    {#if sample}<p class="mt-4 text-sm text-muted">
        No theme at hand? <button class="link" onclick={() => check()}>Try Field Notes</button>, a theme by Contentera.
      </p>{/if}
  {:else if step === 'wait'}
    <div class="flex flex-col items-center gap-3 py-9 text-center" role="status">
      <span class="motion-safe:animate-spin"><Icon name="loading" size={28} /></span>
      <b class="text-md font-label wrap-anywhere">Checking {file}</b>
      <span class="text-sm text-muted">This takes a few seconds.</span>
    </div>
  {:else if step === 'ready' && card && parts}
    <div class="flex items-center gap-4 max-[520px]:flex-col max-[520px]:items-start">
      <div class="w-44 flex-none overflow-hidden rounded-md border border-line">
        <ThemePreview picture={card.preview} paper={card.colors.paper} ink={card.colors.text} accent={card.colors.main} />
      </div>
      <div class="min-w-0 wrap-anywhere">
        <h3 class="m-0">{card.name}</h3>
        <span class="block text-sm text-muted">Version {card.version}, by {card.author}</span>
        {#if card.description}<p class="mt-1.5 mb-0">{card.description}</p>{/if}
      </div>
    </div>
    <ul class="m-0 mt-3 list-none p-0">
      {#if parts.drawn.length}<ThemeFact icon="template" title={'Own design for ' + count(parts.drawn.length, 'widget')} text={parts.drawn.join(', ')} />{/if}
      {#if parts.extra.length}<ThemeFact icon="collections" title={count(parts.extra.length, 'extra section')} text={listed(parts.extra) + ', in your widget library'} />{/if}
      {#if card.fonts || card.pictures}<ThemeFact
          icon="field-image"
          title={listed([...(card.fonts ? [count(card.fonts, 'font')] : []), ...(card.pictures ? [count(card.pictures, 'picture')] : [])])}
          text="Served from your website, not from other servers"
        />{/if}
      <ThemeFact
        icon="lock"
        tone="ok"
        title="No scripts for visitors"
        text="The theme’s code only draws pages. It runs closed off, without internet, passwords or content that the page doesn’t show."
      />
    </ul>
    {#if known}<Alert flush>This version is installed already.</Alert>{/if}
  {:else if step === 'broken'}
    <Alert tone="warn" title="This theme can’t be installed" flush>{reason}</Alert>
    {#if place}
      <h3 class="mt-4 mb-2 text-md">For the author</h3>
      <pre class="m-0 rounded-md bg-page px-4 py-3.5 font-mono text-sm whitespace-pre-wrap wrap-anywhere">{place}</pre>
    {/if}
    <p class="mt-4 mb-0 text-sm text-muted">Nothing was installed and your websites did not change.</p>
  {:else if step === 'done' && card}
    <Alert tone="ok" title={card.name + ' is installed'} flush>Every editor can now choose it.</Alert>
  {/if}
  {#snippet footer()}
    {#if step === 'choose' || step === 'wait'}<Button variant="link" onclick={leave}>Cancel</Button>
    {:else if step === 'ready' && card}
      <Button variant="link" disabled={busy} onclick={restart}>Cancel</Button>
      {#if known}<Button variant="primary" onclick={() => use(card!)}>Use on this website</Button>
      {:else}<Button variant="primary" {busy} busyLabel="Installing" onclick={install}>Install</Button>{/if}
    {:else if step === 'broken'}
      <Button onclick={copy}>{copied ? 'Copied' : 'Copy message'}</Button>
      <Button variant="primary" onclick={restart}>Choose another file</Button>
    {:else if card}
      <Button variant="link" onclick={leave}>Done</Button>
      <Button variant="primary" onclick={() => use(card!)}>Use on this website</Button>
    {/if}
  {/snippet}
</Dialog>
