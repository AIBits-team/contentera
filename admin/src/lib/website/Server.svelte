<!-- Connects a server of the owner: its address, the package to start there, and a check that it answers. -->
<script lang="ts">
  import { untrack } from 'svelte';
  import Alert from '../components/kit/Alert.svelte';
  import Button from '../components/kit/Button.svelte';
  import Dialog from '../components/kit/Dialog.svelte';
  import Icon from '../components/Icon.svelte';
  import { cleanAddress, serverFor, type Target } from './publishing';

  let {
    target,
    servers,
    busy,
    error,
    add,
    download,
    check,
    remove,
    use,
    back,
    close
  }: {
    /** The server that is being set up, or null to add one. */
    target: Target | null;
    /** Servers that other websites already use. */
    servers: string[];
    busy: boolean;
    error: string;
    add: (domain: string, server: string) => void;
    download: () => void;
    /** Resolves to the addresses that do not lead to the server yet, or null when the check failed. */
    check: () => Promise<string[] | null>;
    remove: () => void;
    use: () => void;
    back: () => void;
    close: () => void;
  } = $props();

  let domain = $state(''),
    typed = $state<string | null>(null),
    existing = $state(untrack(() => servers[0] ?? '')),
    astray = $state<string[] | null>(null),
    removing = $state(false);
  const server = $derived(existing || cleanAddress(typed ?? serverFor(domain)));
  const addresses = $derived(target ? [target.domain, ...(target.aliases ?? [])] : []);
  const pattern = '\\s*(https?:\\/\\/)?([A-Za-z0-9]([A-Za-z0-9\\-]*[A-Za-z0-9])?\\.)+[A-Za-z]{2,}\\/?\\s*';

  function submit(e: SubmitEvent) {
    e.preventDefault();
    add(cleanAddress(domain), server);
  }
  async function verify() {
    const found = await check();
    if (found) astray = found;
  }
</script>

{#snippet records(names: string[])}
  <table>
    <thead><tr><th scope="col">Type</th><th scope="col">Name</th><th scope="col">Value</th></tr></thead>
    <tbody>
      {#each names as name (name)}<tr><td>A</td><td>{name}</td><td>IP address of your server</td></tr>{/each}
    </tbody>
  </table>
{/snippet}

<Dialog
  open
  title={!target ? 'Connect your own server' : target.connected ? 'Your server is connected' : 'Set up your server'}
  onclose={close}
>
  <div class="content">
    {#if !target}
      <form id="server" onsubmit={submit}>
        <p>Your website runs on your own server. After this setup you publish to it with one button.</p>
        <label>
          Web address<input placeholder="www.example.com" required {pattern} bind:value={domain} />
          <small>The address that visitors open.</small>
        </label>
        {#if servers.length}
          <label>
            Server<select bind:value={existing}>
              {#each servers as host (host)}<option value={host}>{host}</option>{/each}
              <option value="">A new server</option>
            </select>
          </label>
        {/if}
        {#if !existing}
          <label>
            Server address<input
              placeholder="deploy.example.com"
              required
              {pattern}
              bind:value={() => typed ?? serverFor(domain), (value) => (typed = value)}
            />
            <small>Contentera sends new versions here. Visitors never see it.</small>
          </label>
          <p class="note">You need a server with Docker that is not used for other websites.</p>
        {/if}
      </form>
    {:else if !target.connected}
      <ol>
        <li>
          <b>Point the addresses to your server</b>
          <p class="note">Add these DNS records where you bought the web address.</p>
          {@render records([target.server ?? '', ...addresses])}
        </li>
        <li>
          <b>Start the package on your server</b>
          <p class="note">
            Copy the package to the server and unpack it. Then run <code>docker compose up -d</code> in the folder
            <code>contentera-server</code>. Ports 80 and 443 must be open.
          </p>
          <Button {busy} onclick={download}>Download server package</Button>
          <p class="note">The package contains the key to your server. Do not share it.</p>
        </li>
        <li>
          <b>Check the connection</b>
          <p class="note">Contentera asks {target.server} whether it is ready. Nothing is published yet.</p>
        </li>
      </ol>
    {:else}
      <p class="ok"><Icon name="check-circle" size={22} />{target.server} is ready to receive your website.</p>
      {#if astray?.length}
        <Alert tone="warn" flush>
          {astray.join(' and ')}
          {astray.length === 1 ? 'does' : 'do'} not lead to this server yet. You can publish now. Visitors see the
          website there when DNS is updated. If you use a proxy such as Cloudflare, you can ignore this.
        </Alert>
      {/if}
      <div>
        <b>DNS records for this website</b>
        {@render records(addresses)}
      </div>
      <div class="buttons">
        <Button {busy} onclick={() => void verify()}>Check again</Button>
        <Button variant="link" disabled={busy} onclick={download}>Download server package</Button>
      </div>
    {/if}
    {#if target}
      {#if removing}
        <div class="ask">
          <p>
            Contentera stops publishing to {target.domain}. The version that is there now stays online until you stop
            the server.
          </p>
          <div class="buttons">
            <Button variant="danger" {busy} onclick={remove}>Remove connection</Button>
            <Button variant="link" disabled={busy} onclick={() => (removing = false)}>Keep it</Button>
          </div>
        </div>
      {:else}
        <Button variant="link" disabled={busy} onclick={() => (removing = true)}>Remove this connection</Button>
      {/if}
    {/if}
    {#if error}<Alert tone="danger" flush>{error}</Alert>{/if}
  </div>
  {#snippet footer()}
    <Button variant="link" onclick={back}>Back</Button>
    {#if !target}<Button variant="primary" type="submit" form="server" {busy}>Continue</Button>
    {:else if !target.connected}<Button variant="primary" {busy} onclick={() => void verify()}>Check connection</Button>
    {:else}<Button variant="primary" disabled={busy} onclick={use}>Use this address</Button>{/if}
  {/snippet}
</Dialog>

<style>
  .content,
  form {
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    gap: 18px;
  }
  form,
  .content > div,
  form label {
    width: 100%;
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
  label small {
    margin-top: 6px;
  }
  p {
    margin: 0;
  }
  ol {
    margin: 0;
    padding-left: 22px;
    width: 100%;
    box-sizing: border-box;
  }
  li + li {
    margin-top: 22px;
  }
  li :global(button) {
    margin: 12px 0 8px;
  }
  table {
    width: 100%;
    margin-top: 10px;
    border-collapse: collapse;
    font-size: var(--text-sm);
  }
  :is(th, td) {
    padding: 8px 12px 8px 0;
    border-bottom: 1px solid var(--border-soft);
    text-align: left;
    overflow-wrap: anywhere;
  }
  .ok,
  .buttons {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 10px;
  }
  .ok :global(svg) {
    color: var(--ok);
    flex: none;
  }
  .ask {
    display: grid;
    gap: 12px;
  }
</style>
