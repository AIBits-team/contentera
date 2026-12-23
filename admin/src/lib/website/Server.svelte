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

  const headCellClass =
    'border-b border-line-soft py-2 pr-3 pl-0 text-left wrap-anywhere [table.data_&]:border-b [table.data_&]:border-b-line-soft [table.data_&]:px-4 [table.data_&]:py-3 [table.data_&]:text-left';
  const cellClass =
    'border-b border-line-soft py-2 pr-3 pl-0 text-left wrap-anywhere [table.data_&]:border-b [table.data_&]:border-b-line-soft [table.data_&]:px-4 [table.data_&]:py-3 [table.data_&]:text-left [table.data_tbody_:last-child_&]:border-b-0';
  const itemClass = '[&_button]:mx-0 [&_button]:mt-3 [&_button]:mb-2 [li+&]:mt-5.5';
</script>

{#snippet records(names: string[])}
  <table class="mt-2.5 w-full border-collapse text-sm">
    <thead><tr><th class={headCellClass} scope="col">Type</th><th class={headCellClass} scope="col">Name</th><th class={headCellClass} scope="col">Value</th></tr></thead>
    <tbody>
      {#each names as name (name)}<tr><td class={cellClass}>A</td><td class={cellClass}>{name}</td><td class={cellClass}>IP address of your server</td></tr>{/each}
    </tbody>
  </table>
{/snippet}

<Dialog
  open
  title={!target ? 'Connect your own server' : target.connected ? 'Your server is connected' : 'Set up your server'}
  onclose={close}
>
  <div class="content flex flex-col items-start gap-4.5">
    {#if !target}
      <form class="flex w-full flex-col items-start gap-4.5" id="server" onsubmit={submit}>
        <p class="m-0">Your website runs on your own server. After this setup you publish to it with one button.</p>
        <label class="w-full">
          Web address<input class="mt-1.5 block w-full" placeholder="www.example.com" required {pattern} bind:value={domain} />
          <small class="mt-1.5 block text-sm font-normal text-muted">The address that visitors open.</small>
        </label>
        {#if servers.length}
          <label class="w-full">
            Server<select class="mt-1.5 block w-full" bind:value={existing}>
              {#each servers as host (host)}<option value={host}>{host}</option>{/each}
              <option value="">A new server</option>
            </select>
          </label>
        {/if}
        {#if !existing}
          <label class="w-full">
            Server address<input class="mt-1.5 block w-full"
              placeholder="deploy.example.com"
              required
              {pattern}
              bind:value={() => typed ?? serverFor(domain), (value) => (typed = value)}
            />
            <small class="mt-1.5 block text-sm font-normal text-muted">Contentera sends new versions here. Visitors never see it.</small>
          </label>
          <p class="m-0 block text-sm font-normal text-muted">You need a server with Docker that is not used for other websites.</p>
        {/if}
      </form>
    {:else if !target.connected}
      <ol class="m-0 box-border w-full pl-5.5">
        <li class={itemClass}>
          <b>Point the addresses to your server</b>
          <p class="m-0 block text-sm font-normal text-muted">Add these DNS records where you bought the web address.</p>
          {@render records([target.server ?? '', ...addresses])}
        </li>
        <li class={itemClass}>
          <b>Start the package on your server</b>
          <p class="m-0 block text-sm font-normal text-muted">
            Copy the package to the server and unpack it. Then run <code>docker compose up -d</code> in the folder
            <code>contentera-server</code>. Ports 80 and 443 must be open.
          </p>
          <Button {busy} onclick={download}>Download server package</Button>
          <p class="m-0 block text-sm font-normal text-muted">The package contains the key to your server. Do not share it.</p>
        </li>
        <li class={itemClass}>
          <b>Check the connection</b>
          <p class="m-0 block text-sm font-normal text-muted">Contentera asks {target.server} whether it is ready. Nothing is published yet.</p>
        </li>
      </ol>
    {:else}
      <p class="m-0 flex flex-wrap items-center gap-2.5 [&_svg]:flex-none [&_svg]:text-ok"><Icon name="check-circle" size={22} />{target.server} is ready to receive your website.</p>
      {#if astray?.length}
        <Alert tone="warn" flush>
          {astray.join(' and ')}
          {astray.length === 1 ? 'does' : 'do'} not lead to this server yet. You can publish now. Visitors see the
          website there when DNS is updated. If you use a proxy such as Cloudflare, you can ignore this.
        </Alert>
      {/if}
      <div class="w-full">
        <b>DNS records for this website</b>
        {@render records(addresses)}
      </div>
      <div class="flex w-full flex-wrap items-center gap-2.5">
        <Button {busy} onclick={() => void verify()}>Check again</Button>
        <Button variant="link" disabled={busy} onclick={download}>Download server package</Button>
      </div>
    {/if}
    {#if target}
      {#if removing}
        <div class="grid w-full gap-3">
          <p class="m-0">
            Contentera stops publishing to {target.domain}. The version that is there now stays online until you stop
            the server.
          </p>
          <div class="flex flex-wrap items-center gap-2.5">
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
