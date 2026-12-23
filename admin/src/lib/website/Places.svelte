<!-- Where a website is published: a place that is ready to use, or a package for one that is not. -->
<script lang="ts" module>
  export type Choice = 'place' | 'cloudflare' | 'server';
</script>

<script lang="ts">
  import { untrack } from 'svelte';
  import Alert from '../components/kit/Alert.svelte';
  import Button from '../components/kit/Button.svelte';
  import Dialog from '../components/kit/Dialog.svelte';
  import Server from './Server.svelte';
  import { liveHost, type Status, type Target } from './publishing';

  let {
    name,
    start,
    place,
    targets,
    servers,
    busy,
    error,
    choose,
    download,
    manage,
    close
  }: {
    name: string;
    start: Choice;
    place: string;
    targets: Target[];
    servers: string[];
    busy: boolean;
    error: string;
    choose: (place: string) => void;
    download: (options?: object) => void;
    /** Change or check a connected server. Null means that it failed and `error` says why. */
    manage: (action: string, options: object) => Promise<(Status & { added?: string; astray?: string[] }) | null>;
    close: () => void;
  } = $props();

  let picked = $state(untrack(() => (start === 'place' ? place : start))),
    form = $state(false),
    setup = $state(''),
    kind = $state('workers'),
    project = $state(untrack(() => name.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^[^a-z]+|-+$/g, ''))),
    domain = $state('');
  const options = $derived([
    { id: 'here', title: 'This computer', text: liveHost + '. Good for trying things out.' },
    ...targets.map((t) => ({
      id: t.name,
      title: t.domain,
      text:
        t.connected === false
          ? 'Not connected yet. Finish the setup of your server.'
          : 'Ready to use. Public, on your own web address.'
    })),
    { id: 'cloudflare', title: 'Cloudflare', text: 'Public, on your own web address. Needs a Cloudflare account.' },
    { id: 'server', title: 'Your own server', text: 'Public, on a server you rent or own.' },
    { id: 'files', title: 'Download the files', text: 'One ZIP file to upload anywhere.' }
  ]);
  const target = $derived(targets.find((t) => t.name === (setup || picked)));
  const unfinished = $derived(target?.connected === false);
  const actions: Record<string, string> = {
    here: 'Use this computer',
    cloudflare: 'Connect Cloudflare',
    server: 'Connect server',
    files: 'Download ZIP'
  };
  const action = $derived(unfinished ? 'Continue setup' : (actions[picked] ?? 'Use this address'));
  function next() {
    if (picked === 'files') download();
    else if (picked === 'cloudflare' || picked === 'server') form = true;
    else if (unfinished) {
      setup = picked;
      form = true;
    } else choose(picked);
  }
  function submit(e: SubmitEvent) {
    e.preventDefault();
    download({ provider: kind, project: project.trim(), domain: kind === 'pages' ? '' : domain.trim().toLowerCase() });
  }
  async function add(domain: string, server: string) {
    const result = await manage('server-add', { domain, server });
    if (result?.added) setup = result.added;
  }
  async function remove() {
    if (!(await manage('server-remove', { name: setup }))) return;
    if (picked === setup) picked = 'here';
    back();
  }
  function back() {
    form = false;
    if (setup && targets.some((t) => t.name === setup)) picked = setup;
    setup = '';
  }
</script>

{#if !form}
  <Dialog open title={'Where should ' + name + ' go?'} onclose={close}>
    <div class="options">
      {#each options as o (o.id)}
        <label>
          <input type="radio" name="place" value={o.id} bind:group={picked} />
          <span><b>{o.title}</b><small>{o.text}</small></span>
          {#if o.id === place}<span class="tag">In use</span>{/if}
        </label>
      {/each}
    </div>
    {#if error}<Alert tone="danger" flush>{error}</Alert>{/if}
    {#snippet footer()}
      {#if target?.server && !unfinished}<Button
          variant="link"
          onclick={() => {
            setup = picked;
            form = true;
          }}
        >
          Server settings
        </Button>{/if}
      <Button variant="link" onclick={close}>Cancel</Button>
      <Button variant="primary" {busy} onclick={next}>{action}</Button>
    {/snippet}
  </Dialog>
{:else if setup || picked === 'server'}
  <Server
    target={setup ? (target ?? null) : null}
    {servers}
    {busy}
    {error}
    {add}
    {remove}
    {back}
    {close}
    download={() => void manage('server-package', { name: setup })}
    check={async () => (await manage('server-check', { name: setup }))?.astray ?? null}
    use={() => choose(setup)}
  />
{:else}
  <Dialog open title="Connect Cloudflare" onclose={close}>
    <form id="connect" onsubmit={submit}>
      <p>
        Download a package that is ready for Cloudflare, then start it once. Download it again after you publish a new
        version.
      </p>
        <label>
          Cloudflare service<select bind:value={kind}>
            <option value="workers">Workers, for a new website</option>
            <option value="pages">Pages, for a project you already have</option>
          </select>
        </label>
        <label>
          Project name<input required pattern="[a-z][a-z0-9\-]*[a-z0-9]" maxlength="56" bind:value={project} />
          <small>Small letters, numbers and dashes.</small>
        </label>
      {#if kind === 'workers'}
        <label>
          Web address<input
            placeholder="www.example.com"
            pattern={'([A-Za-z0-9]([A-Za-z0-9\\-]*[A-Za-z0-9])?\\.)+[A-Za-z]{2,}'}
            bind:value={domain}
          />
          <small>Without https:// in front.</small>
        </label>
      {/if}
      <ol>
        {#if kind === 'workers'}
          <li>Unpack the package. Your computer needs Wrangler, Cloudflare’s command line tool.</li>
          <li>Run <code>wrangler deploy</code> in that folder.</li>
        {:else}
          <li>Unpack the package. Your computer needs Wrangler, Cloudflare’s command line tool.</li>
          <li>Run <code>wrangler pages deploy public --project-name {project || 'your-project'}</code>.</li>
          <li>Add your web address to the project in Cloudflare.</li>
        {/if}
      </ol>
      <p class="note">
        To publish there with one button, the person who runs this installation can add the address to its hosting
        settings.
      </p>
    </form>
    {#if error}<Alert tone="danger" flush>{error}</Alert>{/if}
    {#snippet footer()}
      <Button variant="link" onclick={() => (form = false)}>Back</Button>
      <Button variant="primary" type="submit" form="connect" {busy}>Download package</Button>
    {/snippet}
  </Dialog>
{/if}

<style>
  .options,
  form {
    display: flex;
    flex-direction: column;
    gap: 10px;
  }
  form {
    gap: 16px;
  }
  .options label {
    display: flex;
    gap: 14px;
    align-items: flex-start;
    padding: 14px 16px;
    border: 1px solid var(--border-soft);
    border-radius: var(--radius-2);
    color: var(--text);
    cursor: pointer;
  }
  .options label:has(input:checked) {
    border-color: var(--accent);
  }
  .options label > span:first-of-type {
    flex: 1;
    min-width: 0;
  }
  input[type='radio'] {
    width: 20px;
    height: 20px;
    flex: none;
  }
  form :is(input, select) {
    display: block;
    width: 100%;
    margin-top: 6px;
  }
  small,
  .note {
    display: block;
    color: var(--text-muted);
    font-size: var(--text-sm);
    font-weight: var(--weight-normal);
  }
  p {
    margin: 0;
  }
  ol {
    margin: 0;
    padding-left: 20px;
  }
  li {
    margin: 6px 0;
    overflow-wrap: anywhere;
  }
</style>
