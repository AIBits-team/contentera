<!-- "Make a theme": the ways to start one. -->
<script lang="ts">
  import { api, describeError } from '../api';
  import Icon from '../components/Icon.svelte';
  import type { IconName } from '../components/icons.ts';
  import Alert from '../components/kit/Alert.svelte';
  import Button from '../components/kit/Button.svelte';
  import Dialog from '../components/kit/Dialog.svelte';
  import Field from '../components/kit/Field.svelte';
  import { encode, startDraft, type Draft, type Start } from './drafts';
  import ThemeFact from './ThemeFact.svelte';
  import { newer, type SampleTheme, type ThemeCard } from './themes';

  let { themes, samples, admin, brand, started, close }: {
    themes: ThemeCard[];
    /** Themes that come with Contentera and are not installed. */
    samples: SampleTheme[];
    admin: boolean;
    /** Opens the screen for a theme from a logo. */
    brand: () => void;
    started: (draft: Draft) => void;
    close: () => void;
  } = $props();
  let step = $state<'ways' | 'copy' | 'agent'>('ways'),
    from = $state(''),
    name = $state(''),
    next = $state(false),
    busy = $state(false),
    error = $state(''),
    command = $state(''),
    copied = $state(false),
    picker = $state<HTMLInputElement>();
  const uid = $props.id();
  const list = $derived([
    ...themes.filter((t) => !themes.some((o) => o.id === t.id && newer(o.version, t.version))).map((t) => ({ id: t.id, name: t.name, version: t.version, own: t.author !== 'Contentera' })),
    ...samples.filter((s) => !themes.some((t) => t.id === s.id)).map((s) => ({ ...s, own: false }))
  ]);
  const chosen = $derived(list.find((t) => t.id === from) ?? list[0]);
  const names = $derived(list.slice(0, 2).map((t) => t.name).join(' or ') || 'a theme');
  const address = 'http://' + location.hostname + ':8083/mcp';
  const days = 7;

  async function start(options: Start) {
    busy = true;
    error = '';
    try {
      started((await startDraft(options)).draft);
    } catch (e) {
      error = e instanceof Error ? e.message : String(e);
    } finally {
      busy = false;
    }
  }
  async function open(file: File) {
    if (file.size > 10_000_000) return void (error = 'The theme is larger than 10 MB.');
    await start({ zip: await encode(file) });
  }
  /** One agent for this work, and a new key each time, because a key is shown only once. */
  async function key() {
    busy = true;
    error = '';
    try {
      const me = await api.me();
      const scope = { allow: ['themes.*'], deny: [] };
      const known = (await api.listAgents()).find((a) => a.name === 'Theme author' && a.owner_user_id === me.id);
      const agent = known
        ? await api.updateAgent(known.id, { capability_scope: scope })
        : await api.createAgent({ name: 'Theme author', description: 'Writes website themes as drafts. It cannot install them.', autonomy_level: 'suggest', capability_scope: scope });
      const expires_at = new Date(Date.now() + days * 86_400_000).toISOString();
      const { token } = await api.createAgentToken(agent.id, { name: 'Theme tools', expires_at });
      command = 'claude mcp add --transport http contentera-themes ' + address + ' --header "Authorization: Bearer ' + token + '"';
    } catch (e) {
      error = describeError(e);
    } finally {
      busy = false;
    }
  }
</script>

{#snippet way(icon: IconName, title: string, text: string, go: () => void)}
  <li class="border-t border-line-soft">
    <button type="button" class="flex w-full items-center gap-3.5 rounded-none border-0 bg-transparent px-1 py-3.5 text-left whitespace-normal" disabled={busy} onclick={go}>
      <span class="flex-none text-link"><Icon name={icon} size={24} /></span>
      <span class="min-w-0 flex-1 text-sm font-normal text-muted"><b class="block text-md font-label text-fg">{title}</b>{text}</span>
      <span class="flex-none text-muted"><Icon name="chevron-right" size={18} /></span>
    </button>
  </li>
{/snippet}

<Dialog open title={step === 'ways' ? 'Make a theme' : step === 'copy' ? 'From a theme you have' : 'Let an agent build it'} onclose={() => !busy && close()}>
  {#if step === 'ways'}
    <p>Everything you make stays a draft until an administrator installs it.</p>
    <ul class="m-0 list-none p-0">
      {@render way('spark', 'From your brand', 'AI suggests colors, fonts and shapes from your logo. No code.', brand)}
      {@render way('duplicate', 'From a theme you have', 'Copy ' + names + ' and change its sections.', () => (step = 'copy'))}
      {@render way('agents', 'With Claude Code or another agent', 'It writes the sections, and Contentera checks and shows them.', () => (step = 'agent'))}
      {@render way('folder', 'From a file', 'Open the .zip of a theme and go on with it.', () => picker?.click())}
    </ul>
    <input
      bind:this={picker} class="hidden" type="file" accept=".zip,application/zip" aria-label="Theme file"
      onchange={(e) => {
        const [file] = e.currentTarget.files ?? [];
        e.currentTarget.value = '';
        if (file) void open(file);
      }}
    />
  {:else if step === 'copy'}
    <form
      id="{uid}-copy"
      class="flex flex-col gap-4"
      onsubmit={(e) => {
        e.preventDefault();
        const { id, version } = chosen;
        void start({ theme: { id, version }, name: name.trim(), next: next && chosen.own });
      }}
    >
      <Field label="Theme">
        {#snippet control(a)}<select {...a} class="w-full" value={chosen?.id} onchange={(e) => (from = e.currentTarget.value)}>
            {#each list as t (t.id)}<option value={t.id}>{t.name} {t.version}</option>{/each}
          </select>{/snippet}
      </Field>
      {#if chosen?.own}<fieldset class="m-0 flex flex-col gap-2 border-0 p-0">
          <legend class="mb-1.5 p-0 text-control font-label">What do you want to make?</legend>
          {#each [[false, 'Another theme'], [true, 'The next version of ' + chosen.name]] as [value, label] (label)}<label class="flex items-center gap-3 text-md font-normal">
              <input class="m-0 size-5 flex-none" type="radio" name="{uid}-kind" checked={next === value} onchange={() => (next = !!value)} />{label}
            </label>{/each}
        </fieldset>{/if}
      {#if !(next && chosen?.own)}<Field label="Name of your theme">
          {#snippet control(a)}<input {...a} class="w-full" maxlength="40" placeholder={chosen?.name + ' copy'} bind:value={name} />{/snippet}
        </Field>{/if}
    </form>
  {:else if !admin}<p>An administrator has to make the key for an agent. Ask one to open this screen.</p>
  {:else}
    <p>{command ? 'Run this once in your terminal. You see the key only now. It works for ' + days + ' days, and you can turn it off under Agents.' : 'Contentera makes a key that only works for writing themes. It ends after ' + days + ' days, and you can turn it off earlier under Agents.'}</p>
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    {#if command}<pre class="mt-0 mb-3 max-h-60 overflow-auto rounded-md bg-page px-3.5 py-3 text-sm whitespace-pre-wrap wrap-anywhere" tabindex="0" aria-label="Command">{command}</pre>{/if}
    <ul class="m-0 list-none p-0">
      <ThemeFact icon="check" tone="ok" title="It can" text="Read your themes, write drafts, check them, and open a preview page with every section" />
      <ThemeFact icon="lock" title="It cannot" text="Install a theme, allow scripts, change a website or publish" />
    </ul>
    <p class="mt-3">Then ask it, for example: Make a theme for a bakery, with a section for the bread of the day.</p>
  {/if}
  {#if error}<div class="mt-3"><Alert tone="danger" flush>{error}</Alert></div>{/if}
  {#snippet footer()}
    <Button variant="link" disabled={busy} onclick={close}>{command ? 'Close' : 'Cancel'}</Button>
    {#if step === 'copy'}<Button variant="primary" type="submit" form="{uid}-copy" {busy} disabled={!chosen}>Open the workshop</Button>
    {:else if step === 'agent' && admin}
      {#if command}<Button variant="primary" onclick={() => void navigator.clipboard.writeText(command).then(() => (copied = true))}>{copied ? 'Copied' : 'Copy'}</Button>
      {:else}<Button variant="primary" {busy} onclick={key}>Make a key</Button>{/if}
    {/if}
  {/snippet}
</Dialog>
