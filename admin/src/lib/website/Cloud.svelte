<!-- Connects an account at a hosting service: its key, a name with a free address, and the owner's own address. -->
<script lang="ts" module>
  // The page of the service where its owner creates a key, with everything filled in that it can fill in.
  const permissions = JSON.stringify([
    { key: 'page', type: 'edit' },
    { key: 'account_settings', type: 'read' }
  ]);
  export type Provider = keyof typeof services;
  const services = {
    pages: {
      label: 'Cloudflare',
      suffix: '.pages.dev',
      keys:
        'https://dash.cloudflare.com/profile/api-tokens?permissionGroupKeys=' +
        encodeURIComponent(permissions) +
        '&accountId=*&zoneId=all&name=Contentera',
      create: 'Sign in and choose Continue, then Create Token. The right permission is already selected.',
      rights: 'This key can publish websites. It cannot change your domains or payments.',
      naming: 'If the name is taken, Cloudflare adds a few letters. You see the final address before you publish.',
      domain:
        'Start with www or another word. An address without it, such as example.com, only works when Cloudflare manages the domain.'
    },
    netlify: {
      label: 'Netlify',
      suffix: '.netlify.app',
      keys: 'https://app.netlify.com/user/applications#personal-access-tokens',
      create: 'Sign in and choose New access token. Give it a name, choose when it ends, then Generate token.',
      rights: 'Netlify keys cannot be limited, so this key opens your whole Netlify account.',
      naming: credits,
      domain: 'Visitors can open it with and without www.'
    }
  };
</script>

<script lang="ts">
  import { untrack } from 'svelte';
  import Alert from '../components/kit/Alert.svelte';
  import Button from '../components/kit/Button.svelte';
  import Dialog from '../components/kit/Dialog.svelte';
  import Icon from '../components/Icon.svelte';
  import { cleanAddress, credits, projectFor, type Account, type Managed, type Target } from './publishing';

  let {
    provider,
    name,
    target,
    address,
    busy,
    error,
    manage,
    resend,
    use,
    back,
    close
  }: {
    provider: Provider;
    name: string;
    /** The connected place, or null to connect a new one. */
    target: Target | null;
    /** Open the owner's web address instead of the settings. */
    address: boolean;
    busy: boolean;
    error: string;
    manage: (action: string, options: object) => Promise<Managed | null>;
    resend: () => void;
    use: (place: string) => void;
    /** Null when there is no list to go back to. */
    back: (() => void) | null;
    close: () => void;
  } = $props();

  const service = $derived(services[provider]);
  let key = $state(''),
    accounts = $state.raw<Account[]>([]),
    account = $state(''),
    create = $state(true),
    project = $state(untrack(() => projectFor(name))),
    existing = $state(''),
    domain = $state(''),
    view = $state<'settings' | 'key' | 'address'>(untrack(() => (address ? 'address' : target?.refused ? 'key' : 'settings'))),
    tested = $state(false),
    removing = $state(false);
  const owner = $derived(accounts.find((a) => a.id === account));
  const projects = $derived(owner?.projects ?? []);
  const step = $derived(target ? view : accounts.length ? 'name' : 'key');
  const title = $derived(
    {
      key: target ? 'Connect ' + service.label + ' again' : 'Connect ' + service.label,
      name: 'Name your website',
      settings: service.label + ' connection',
      address: !target?.address
        ? 'Add your own web address'
        : target.address.live
          ? 'Your own web address'
          : 'Point ' + target.address.domain + ' to ' + service.label
    }[step]
  );
  const options = $derived({ name: target?.name });

  // The settings say whether the key works, so ask when they open.
  $effect(() => {
    if (step === 'settings' && !untrack(() => tested)) untrack(() => void test());
  });
  async function test() {
    tested = !!(await manage('cloud-check', options));
  }
  async function connect(e: SubmitEvent) {
    e.preventDefault();
    if (target) {
      const failed = target.events[0]?.state === 'Upload failed';
      if (!(await manage('cloud-key', { ...options, key }))) return;
      key = '';
      tested = true;
      if (failed) resend();
      else view = 'settings';
      return;
    }
    const found = await manage('cloud-accounts', { provider, key });
    if (!found?.accounts) return;
    accounts = found.accounts;
    account = accounts[0].id;
  }
  async function add(e: SubmitEvent) {
    e.preventDefault();
    const chosen = create ? project.trim() : existing || projects[0]?.name;
    const result = await manage('cloud-add', { provider, key, account, owner: owner?.name, project: chosen, create });
    if (result?.added) use(result.added);
  }
  async function addAddress(e: SubmitEvent) {
    e.preventDefault();
    await manage('cloud-address', { ...options, domain: cleanAddress(domain) });
  }
  async function remove() {
    if (await manage('cloud-remove', options)) (back ?? close)();
  }

  const noteClass = 'm-0 text-sm text-muted';
  const smallClass = 'block text-sm font-normal text-muted';
  const fieldClass = 'mt-1.5 block w-full';
  const formClass = 'flex w-full flex-col items-start gap-4.5';
  const boxClass = 'w-full rounded-md bg-page px-4 py-3.5 wrap-anywhere';
  const okClass = 'm-0 flex items-start gap-2.5 [&_svg]:flex-none [&_svg]:text-ok';
  const choiceClass = 'aria-pressed:border-accent aria-pressed:bg-selected aria-pressed:text-link';
  const cellClass = 'border-b border-line-soft py-2 pr-3 pl-0 text-left wrap-anywhere';
  const rowClass =
    'grid grid-cols-[minmax(0,1fr)_auto] items-center gap-x-3 border-b border-line-soft py-3.5 [&>button]:col-start-2 [&>button]:row-span-2 [&>button]:row-start-1 [&>small]:col-start-1 [&>small]:wrap-anywhere';
</script>

<Dialog open {title} onclose={close}>
  <div class="flex flex-col items-start gap-4.5">
    {#if step === 'key'}
      <form class={formClass} id="cloud" onsubmit={connect}>
        {#if !target}<p class={noteClass}>Step 1 of 2</p>{/if}
        <ol class="m-0 box-border w-full pl-5.5">
          <li>
            <b>Create a key in {service.label}</b>
            <p class={noteClass}>{service.create}</p>
            <a class="button mt-3" href={service.keys} target="_blank" rel="noreferrer">
              Open {service.label}<Icon name="external" size={18} />
            </a>
          </li>
          <li class="mt-5.5">
            <b>Paste the key here</b>
            <p class={noteClass}>{service.label} shows the key only once.</p>
            <label class="mt-3 block w-full">
              Key<input class={fieldClass} type="password" autocomplete="off" required minlength="10" bind:value={key} />
            </label>
          </li>
        </ol>
        <p class="m-0 flex items-start gap-2.5 text-sm text-muted [&_svg]:flex-none">
          <Icon name="lock" size={20} />
          <span>{service.rights} Contentera keeps it on your server and never shows it again.</span>
        </p>
      </form>
    {:else if step === 'name'}
      <form class={formClass} id="cloud" onsubmit={add}>
        <p class={noteClass}>Step 2 of 2</p>
        {#if accounts.length > 1}
          <label class="w-full">
            Account<select class={fieldClass} bind:value={account}>
              {#each accounts as a (a.id)}<option value={a.id}>{a.name}</option>{/each}
            </select>
          </label>
        {:else}<p class={okClass}><Icon name="check-circle" size={20} />Connected to {owner?.name}.</p>{/if}
        {#if projects.length}
          <div class="flex flex-wrap gap-2" role="group" aria-label="Project">
            <button class={choiceClass} type="button" aria-pressed={create} onclick={() => (create = true)}>New website</button>
            <button class={choiceClass} type="button" aria-pressed={!create} onclick={() => (create = false)}>One I already have</button>
          </div>
        {/if}
        {#if create || !projects.length}
          <label class="w-full">
            Name<input class={fieldClass} required pattern="[a-z][a-z0-9\-]*[a-z0-9]" maxlength="56" bind:value={project} />
            <small class={smallClass}>Small letters, numbers and dashes.</small>
          </label>
          <p class={[boxClass, 'm-0']}>
            <small class={smallClass}>Your free web address</small>
            <b>https://{project.trim() || 'name'}{service.suffix}</b>
          </p>
          <p class={noteClass}>{service.naming}</p>
        {:else}
          <label class="w-full">
            Website<select class={fieldClass} bind:value={existing}>
              {#each projects as p (p.name)}<option value={p.name}>{p.domain}</option>{/each}
            </select>
          </label>
          <Alert tone="warn" flush>Publishing replaces what is on this website now.</Alert>
        {/if}
        <p class={noteClass}>Nothing is public yet. You can add your own address later.</p>
      </form>
    {:else if step === 'address' && target}
      {#if target.address?.live}
        <p class={okClass}><Icon name="check-circle" size={22} />{target.address.domain} works.</p>
      {:else if target.address}
        <p class="m-0">
          Add {target.address.records.length > 1 ? 'these records' : 'this record'} where you bought the address.
        </p>
        <table class="w-full border-collapse text-sm">
          <thead><tr><th class={cellClass} scope="col">Type</th><th class={cellClass} scope="col">Name</th><th class={cellClass} scope="col">Value</th></tr></thead>
          <tbody>
            {#each target.address.records as r (r.type + r.name)}
              <tr><td class={cellClass}>{r.type}</td><td class={cellClass}>{r.name}</td><td class={cellClass}>{r.value}</td></tr>
            {/each}
          </tbody>
        </table>
        <div class={[boxClass, 'flex gap-2.5 [&_svg]:flex-none']}>
          <Icon name="clock" size={20} />
          <div>
            <b>Waiting for the new address</b>
            <small class={smallClass}>
              This can take from a few minutes to a day. You can close this window. Contentera checks again when you
              open Publish, and {target.domain} works meanwhile.
            </small>
          </div>
        </div>
        <Button variant="link" disabled={busy} onclick={() => void manage('cloud-address', options)}>
          Use another address
        </Button>
      {:else}
        <form class={formClass} id="cloud" onsubmit={addAddress}>
          <label class="w-full">
            Web address<input
              class={fieldClass}
              placeholder="www.example.com"
              required
              pattern={'\\s*(https?:\\/\\/)?([A-Za-z0-9]([A-Za-z0-9\\-]*[A-Za-z0-9])?\\.)+[A-Za-z]{2,}\\/?\\s*'}
              bind:value={domain}
            />
            <small class={smallClass}>An address you already bought.</small>
          </label>
          <p class={noteClass}>{service.domain}</p>
        </form>
      {/if}
    {:else if target}
      <ul class="m-0 w-full list-none p-0">
        <li class={rowClass}><b>Account</b><small class={smallClass}>{target.owner || 'Your account'}</small></li>
        <li class={rowClass}>
          <b>Key</b>
          <small class={smallClass} role="status">{target.refused ? 'Not accepted any more.' : tested ? 'Works.' : busy ? 'Checking…' : 'Not checked.'}</small>
          <button disabled={busy} onclick={() => (view = 'key')}>Replace key</button>
        </li>
        <li class={rowClass}><b>Free address</b><small class={smallClass}>{target.domain}</small></li>
        <li class={rowClass}>
          <b>Your own address</b>
          <small class={smallClass}>{target.address ? target.address.domain + (target.address.live ? '' : ', waiting') : 'None'}</small>
          {#if target.address?.live}<button
              disabled={busy}
              aria-label={'Remove ' + target.address.domain}
              onclick={() => void manage('cloud-address', options)}
            >
              Remove
            </button>
          {:else}<button disabled={busy} onclick={() => (view = 'address')}>
              {target.address ? 'Show the setup' : 'Add address'}
            </button>{/if}
        </li>
      </ul>
      {#if removing}
        <div class={boxClass}>
          <p class="m-0">
            Contentera deletes the key and stops publishing there. The website stays online until you delete it in
            {service.label}.
          </p>
          <div class="mt-3 flex flex-wrap gap-2">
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
    {#if step === 'name'}<Button variant="link" onclick={() => (accounts = [])}>Back</Button>
    {:else if target && view === 'key' && !target.refused}<Button variant="link" onclick={() => (view = 'settings')}>
        Back
      </Button>
    {:else}<Button variant="link" onclick={back ?? close}>{back ? 'Back' : 'Close'}</Button>{/if}
    {#if step === 'key'}<Button variant="primary" type="submit" form="cloud" {busy}>Connect</Button>
    {:else if step === 'name'}<Button variant="primary" type="submit" form="cloud" {busy}>Use this address</Button>
    {:else if step === 'settings' && target}
      {#if back}<Button variant="primary" disabled={busy} onclick={() => use(target.name)}>Use this place</Button>{/if}
    {:else if target?.address && !target.address.live}<Button variant="primary" {busy} onclick={test}>Check now</Button>
    {:else if !target?.address}<Button variant="primary" type="submit" form="cloud" {busy}>Continue</Button>{/if}
  {/snippet}
</Dialog>
