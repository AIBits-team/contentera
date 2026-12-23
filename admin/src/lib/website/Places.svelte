<!-- Where a website is published: a place that is ready to use, or the setup of a new one. -->
<script lang="ts" module>
  /** What to open: the list, with a new place picked, or a part of the place in use. */
  export type Choice = 'place' | 'pages' | 'netlify' | 'server' | 'settings' | 'address';
</script>

<script lang="ts">
  import { untrack } from 'svelte';
  import Alert from '../components/kit/Alert.svelte';
  import Button from '../components/kit/Button.svelte';
  import Dialog from '../components/kit/Dialog.svelte';
  import Cloud from './Cloud.svelte';
  import Server from './Server.svelte';
  import { addressOf, liveHost, type Managed, type Target } from './publishing';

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
    resend,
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
    /** Change or check a connected place. Null means that it failed and `error` says why. */
    manage: (action: string, options: object) => Promise<Managed | null>;
    /** Send a version again that did not arrive. */
    resend: () => void;
    close: () => void;
  } = $props();

  let picked = $state(untrack(() => (['pages', 'netlify', 'server'].includes(start) ? start : place))),
    form = $state(untrack(() => start === 'settings' || start === 'address')),
    setup = $state(untrack(() => (start === 'settings' || start === 'address' ? place : '')));
  const options = $derived([
    { id: 'here', title: 'This computer', text: liveHost + '. Good for trying things out.' },
    ...targets.map((t) => ({
      id: t.name,
      title: addressOf(t),
      text:
        t.connected === false
          ? 'Not connected yet. Finish the setup of your server.'
          : t.refused
            ? 'Needs a new key before you can publish.'
            : 'Ready to use. Public, on your own web address.'
    })),
    {
      id: 'pages',
      title: 'Cloudflare Pages',
      text: 'Public, with a free address ending in pages.dev. Needs a Cloudflare account.',
      tag: 'Recommended'
    },
    {
      id: 'netlify',
      title: 'Netlify',
      text: 'Public, with a free address ending in netlify.app. Needs a Netlify account.'
    },
    { id: 'server', title: 'Your own server', text: 'Public, on a server you rent or own.' },
    { id: 'files', title: 'Download the files', text: 'One ZIP file to upload anywhere.' }
  ]);
  const target = $derived(targets.find((t) => t.name === (setup || picked)));
  const cloud = $derived(
    (['pages', 'netlify'] as const).find((p) => p === picked || (target?.owner !== undefined && p === target.provider))
  );
  const unfinished = $derived(target?.connected === false);
  const actions: Record<string, string> = {
    here: 'Use this computer',
    pages: 'Connect Cloudflare',
    netlify: 'Connect Netlify',
    server: 'Connect server',
    files: 'Download ZIP'
  };
  const action = $derived(unfinished ? 'Continue setup' : (actions[picked] ?? 'Use this address'));
  function next() {
    if (picked === 'files') download();
    else if (['pages', 'netlify', 'server'].includes(picked)) form = true;
    else if (unfinished) {
      setup = picked;
      form = true;
    } else choose(picked);
  }
  async function add(domain: string, server: string) {
    const result = await manage('server-add', { domain, server });
    if (result?.added) setup = result.added;
  }
  async function remove() {
    if (!(await manage('server-remove', { name: setup }))) return;
    back();
  }
  function back() {
    form = false;
    // The place can be gone when its connection was just removed.
    if (setup) picked = targets.some((t) => t.name === setup) ? setup : 'here';
    setup = '';
  }
</script>

{#if !form}
  <Dialog open title={'Where should ' + name + ' go?'} onclose={close}>
    <div class="options flex flex-col gap-2.5">
      {#each options as o (o.id)}
        <label class="flex cursor-pointer items-start gap-3.5 rounded-md border border-line-soft px-4 py-3.5 text-fg has-[input:checked]:border-accent">
          <input class="size-5 flex-none" type="radio" name="place" value={o.id} bind:group={picked} />
          <span class="min-w-0 flex-1"><b>{o.title}</b><small class="block text-sm font-normal text-muted">{o.text}</small></span>
          {#if o.id === place}<span class="tag">In use</span>
          {:else if o.tag}<span class="tag ok">{o.tag}</span>{/if}
        </label>
      {/each}
    </div>
    {#if error}<Alert tone="danger" flush>{error}</Alert>{/if}
    {#snippet footer()}
      {#if (target?.server || target?.owner !== undefined) && !unfinished}<Button
          variant="link"
          onclick={() => {
            setup = picked;
            form = true;
          }}
        >
          {target?.server ? 'Server settings' : 'Settings'}
        </Button>{/if}
      <Button variant="link" onclick={close}>Cancel</Button>
      <Button variant="primary" {busy} onclick={next}>{action}</Button>
    {/snippet}
  </Dialog>
{:else if cloud}
  <Cloud
    provider={cloud}
    {name}
    target={target ?? null}
    address={start === 'address'}
    {busy}
    {error}
    {manage}
    {resend}
    use={choose}
    back={start === 'settings' || start === 'address' ? null : back}
    {close}
  />
{:else}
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
{/if}
