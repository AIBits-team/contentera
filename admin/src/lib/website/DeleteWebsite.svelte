<!-- Deletes a website. Says first where it is online, and takes it offline there unless the person keeps it. -->
<script lang="ts">
  import { onMount } from 'svelte';
  import { api, describeError } from '../api';
  import Alert from '../components/kit/Alert.svelte';
  import Button from '../components/kit/Button.svelte';
  import Dialog from '../components/kit/Dialog.svelte';
  import { addressOf, delivery, leaving, liveHost, local, type Status } from './publishing';
  import { collection } from './site';

  let {
    id,
    name,
    deleted,
    close
  }: { id: string; name: string; deleted: () => void; close: () => void } = $props();

  let status = $state.raw<Status | null>(null),
    loading = $state(true),
    busy = $state(false),
    unknown = $state(''),
    error = $state(''),
    /** Places where the website stays online. */
    kept = $state<string[]>([]);
  const places = $derived(leaving(status?.targets ?? []));

  async function look() {
    loading = true;
    unknown = '';
    status = null;
    try {
      if (!local) unknown = 'Contentera can only check this at localhost:8081, on the computer that runs it.';
      else if (!(await api.me()).admin) unknown = 'Only an administrator can take a website offline.';
      else status = await delivery<Status>(id, 'history');
    } catch (e) {
      unknown = e instanceof Error ? e.message : describeError(e);
    } finally {
      loading = false;
    }
  }
  onMount(() => void look());

  async function remove() {
    busy = true;
    error = '';
    try {
      if (status) {
        const offline = places.asked.map((t) => t.name).filter((n) => !kept.includes(n));
        const keep = status.targets.map((t) => t.name).filter((n) => !offline.includes(n));
        await delivery(id, 'site-remove', { options: { offline, keep } });
      }
      await api.deleteItem(collection, id);
    } catch (e) {
      const reason = e instanceof Error ? e.message : describeError(e);
      // Some places can be offline already, so the list is read again.
      if (status) await look();
      error = reason;
      busy = false;
      return;
    }
    deleted();
  }
  const effect = (provider: string, server?: string) =>
    server
      ? 'Deletes the website from ' + server + '. Your server keeps running.'
      : 'Deletes the project in your ' + (provider === 'pages' ? 'Cloudflare' : 'Netlify') + ' account.';
</script>

<Dialog open title={'Delete ' + name + '?'} onclose={() => !busy && close()} hideClose>
  <div class="flex flex-col items-start gap-4.5">
    <p class="m-0">
      This deletes all pages and every saved version. You cannot undo it. Pictures, fonts and form answers stay in
      Contentera.
    </p>
    {#if loading}<p class="m-0 text-sm text-muted" role="status">Checking where it is online…</p>
    {:else if unknown}
      <Alert tone="warn" title="Contentera cannot tell whether this website is online" flush>
        {unknown} If it is online, it stays online after you delete it here.
        {#snippet actions()}{#if local}<Button size="sm" onclick={look}>Check again</Button>{/if}{/snippet}
      </Alert>
    {:else if status}
      {#if status.live}<p class="m-0">It goes offline at {liveHost}.</p>{/if}
      {#if places.asked.length}
        <fieldset class="m-0 grid w-full gap-2.5 border-0 p-0" disabled={busy}>
          <legend class="mb-2.5 p-0 font-semibold">Also take it offline here</legend>
          {#each places.asked as t (t.name)}
            <label class="flex cursor-pointer items-start gap-3.5 rounded-md border border-line-soft px-4 py-3.5 text-fg has-[input:checked]:border-accent">
              <input
                class="size-5 flex-none"
                type="checkbox"
                checked={!kept.includes(t.name)}
                onchange={(e) => (kept = e.currentTarget.checked ? kept.filter((n) => n !== t.name) : [...kept, t.name])}
              />
              <span class="min-w-0 flex-1 wrap-anywhere">
                <b>{addressOf(t)}</b>
                <small class="block text-sm font-normal text-muted">
                  {kept.includes(t.name)
                    ? 'Stays online, but you cannot change it from here any more and any forms stop working.'
                    : effect(t.provider, t.server)}
                </small>
              </span>
            </label>
          {/each}
        </fieldset>
      {/if}
      {#if places.fixed.length}
        <Alert tone="warn" flush>
          {places.fixed.map(addressOf).join(' and ')} {places.fixed.length === 1 ? 'stays' : 'stay'} online. This place comes
          from the settings of your installation, so take the website offline there.
        </Alert>
      {/if}
    {/if}
    {#if error}<Alert tone="danger" flush>{error}</Alert>{/if}
  </div>
  {#snippet footer()}
    <!-- svelte-ignore a11y_autofocus -->
    <button type="button" onclick={close} disabled={busy} autofocus>Cancel</button>
    <Button variant="danger" {busy} busyLabel="Deleting" disabled={loading} onclick={remove}>Delete website</Button>
  {/snippet}
</Dialog>
