<!-- Where a website is published: a place that is ready to use, or a package for one that is not. -->
<script lang="ts" module>
  export type Choice = 'place' | 'cloudflare' | 'server';
</script>

<script lang="ts">
  import { untrack } from 'svelte';
  import Alert from '../components/kit/Alert.svelte';
  import Button from '../components/kit/Button.svelte';
  import Dialog from '../components/kit/Dialog.svelte';
  import { liveHost, type Target } from './publishing';

  let {
    name,
    start,
    place,
    targets,
    busy,
    error,
    choose,
    download,
    close
  }: {
    name: string;
    start: Choice;
    place: string;
    targets: Target[];
    busy: boolean;
    error: string;
    choose: (place: string) => void;
    download: (options?: object) => void;
    close: () => void;
  } = $props();

  let picked = $state(untrack(() => (start === 'place' ? place : start))),
    form = $state(false),
    kind = $state('workers'),
    project = $state(untrack(() => name.toLowerCase().replace(/[^a-z0-9]+/g, '-').replace(/^[^a-z]+|-+$/g, ''))),
    domain = $state('');
  const options = $derived([
    { id: 'here', title: 'This computer', text: liveHost + '. Good for trying things out.' },
    ...targets.map((t) => ({ id: t.name, title: t.domain, text: 'Ready to use. Public, on your own web address.' })),
    { id: 'cloudflare', title: 'Cloudflare', text: 'Public, on your own web address. Needs a Cloudflare account.' },
    { id: 'server', title: 'Your own server', text: 'Public, on a server you already have.' },
    { id: 'files', title: 'Download the files', text: 'One ZIP file to upload anywhere.' }
  ]);
  const action = $derived(
    { here: 'Use this computer', cloudflare: 'Connect Cloudflare', server: 'Connect server', files: 'Download ZIP' }[
      picked
    ] ?? 'Use this address'
  );
  function next() {
    if (picked === 'files') download();
    else if (picked === 'cloudflare' || picked === 'server') form = true;
    else choose(picked);
  }
  function submit(e: SubmitEvent) {
    e.preventDefault();
    const provider = picked === 'server' ? 'docker' : kind;
    download({ provider, project: provider === 'docker' ? '' : project.trim(), domain: provider === 'pages' ? '' : domain.trim().toLowerCase() });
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
      <Button variant="link" onclick={close}>Cancel</Button>
      <Button variant="primary" {busy} onclick={next}>{action}</Button>
    {/snippet}
  </Dialog>
{:else}
  <Dialog open title={picked === 'server' ? 'Connect your own server' : 'Connect Cloudflare'} onclose={close}>
    <form id="connect" onsubmit={submit}>
      <p>
        Download a package that is ready for {picked === 'server' ? 'your server' : 'Cloudflare'}, then start it once.
        Download it again after you publish a new version.
      </p>
      {#if picked === 'cloudflare'}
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
      {/if}
      {#if picked === 'server' || kind === 'workers'}
        <label>
          Web address<input
            placeholder="www.example.com"
            required={picked === 'server'}
            pattern={'([A-Za-z0-9]([A-Za-z0-9\\-]*[A-Za-z0-9])?\\.)+[A-Za-z]{2,}'}
            bind:value={domain}
          />
          <small>Without https:// in front.</small>
        </label>
      {/if}
      <ol>
        {#if picked === 'server'}
          <li>Point the web address to your server, and open ports 80 and 443.</li>
          <li>Copy the package to the server and unpack it. The server needs Docker.</li>
          <li>Run <code>docker compose up -d</code> in that folder. HTTPS turns on by itself.</li>
        {:else if kind === 'workers'}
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
