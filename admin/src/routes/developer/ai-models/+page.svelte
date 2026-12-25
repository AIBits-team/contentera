<script lang="ts">
  import { goto } from '$app/navigation';
  import { untrack } from 'svelte';
  import {
    CHOICES, findLocal, getAi, money, price, prices, setModels, size, spent, state as stateOf, used,
    type AiState, type Choice, type Connection, type OwnModel
  } from '#lib/ai-models.ts';
  import { cameBack, returned, type Returned } from '#lib/ai-sign-in.ts';
  import { describeError } from '#lib/api/errors.ts';
  import AdminOnly from '#lib/components/AdminOnly.svelte';
  import ConnectAi from '#lib/components/ai/ConnectAi.svelte';
  import EditPrices from '#lib/components/ai/EditPrices.svelte';
  import KeysOff from '#lib/components/ai/KeysOff.svelte';
  import ManageAi from '#lib/components/ai/ManageAi.svelte';
  import ProviderList from '#lib/components/ai/ProviderList.svelte';
  import { Alert, Badge, Button, Field, PageHeader, Spinner, toasts } from '#lib/components/kit/index.ts';
  import { auth } from '#lib/stores/auth.svelte.ts';

  let view = $state.raw<AiState>();
  let found = $state(0);
  let failed = $state('');
  let saving = $state(false);
  let dialog = $state.raw<{ kind: 'connect'; start?: Choice; back?: Returned } | { kind: 'manage'; id: string; renew: boolean } | { kind: 'prices' } | null>(null);

  async function load() {
    try {
      view = await getAi();
      failed = '';
      // Only a help: without an answer there is nothing to offer.
      found = (await findLocal().catch(() => null))?.models ?? 0;
    } catch (e) {
      failed = describeError(e);
    }
  }

  $effect(() => {
    if (!auth.isAdmin) return;
    void load();
    untrack(arrive);
  });

  /** Back from signing in at a provider. */
  function arrive() {
    const url = new URL(location.href);
    if (!cameBack(url)) return;
    const back = returned(url);
    // The code works once, so a reload must not send it again.
    void goto(url.pathname, { replace: true });
    if (typeof back === 'string') toasts.error(back);
    else if (!back.connection) dialog = { kind: 'connect', back };
    else void save(back.finish, `${back.choice.name} is connected again`);
  }

  const connections = $derived(view?.connections ?? []);
  const managed = $derived.by(() => {
    const d = dialog;
    return d?.kind === 'manage' ? connections.find((c) => c.id === d.id) : undefined;
  });

  interface Row { c: Connection; m: OwnModel }
  const models = $derived<Row[]>(connections.flatMap((c) => c.models.map((m) => ({ c, m }))));
  const inUse = $derived(models.filter((r) => r.m.enabled));
  const first = $derived(inUse.find((r) => r.m.default));

  let everything = $state(false);
  let search = $state('');
  const SHOWN = 60;
  const matching = $derived.by(() => {
    if (!everything) return inUse;
    const words = search.trim().toLowerCase();
    return models.filter((r) => `${r.m.name} ${r.m.model} ${r.c.name}`.toLowerCase().includes(words));
  });
  const keyOf = (r: Row) => `${r.c.id}/${r.m.model}`;

  async function save(task: () => Promise<unknown>, done: string) {
    saving = true;
    try {
      await task();
      toasts.ok(done);
    } catch (e) {
      toasts.error(describeError(e));
    } finally {
      await load();
      saving = false;
    }
  }

  const use = (r: Row, enabled: boolean) => save(
    () => setModels(r.c.id, [{ model: r.m.model, enabled }]),
    enabled ? `${r.m.name} can be used` : `${r.m.name} is no longer used`
  );

  function answerFirst(key: string) {
    const r = inUse.find((x) => keyOf(x) === key);
    if (r) void save(() => setModels(r.c.id, [], r.m.model), `${r.m.name} answers first`);
  }

  function changed(done: string) {
    if (done) toasts.ok(done);
    void load();
  }

  const panelClass = 'min-w-0 rounded-lg border border-transparent bg-panel p-6 shadow-card max-[700px]:p-4.5';
  const headClass = 'px-0 pt-0 pb-2.5 text-right text-sm font-medium text-muted';
  const cellClass = 'border-t border-line-soft px-0 py-3 text-right tabular-nums';
</script>

<svelte:head><title>AI models · Contentera</title></svelte:head>
<AdminOnly>
  <PageHeader title="AI models" description="Connect Claude, OpenAI or any other AI. The Assistant answers with it.">
    {#snippet actions()}
      {#if connections.length}<Button variant="primary" onclick={() => (dialog = { kind: 'connect' })}>Connect AI</Button>{/if}
    {/snippet}
  </PageHeader>
  {#if failed}<Alert tone="danger">Could not read the connections: {failed}</Alert>{/if}
  {#if !view}
    {#if !failed}<Spinner label="Loading the connections" />{/if}
  {:else}
    <div class="grid gap-5" data-testid="ai-models">
      {#if found}
        <section class={[panelClass, 'flex flex-wrap items-center gap-x-6 gap-y-3']}>
          <div class="min-w-60 flex-1">
            <h2 class="m-0 text-lg">Ollama is running on this server</h2>
            <p class="mt-1 mb-0 text-muted">{found} {found === 1 ? 'model is' : 'models are'} ready. They cost nothing and your content stays on this server.</p>
          </div>
          <Button variant={connections.length ? 'default' : 'primary'} onclick={() => (dialog = { kind: 'connect', start: CHOICES.find((c) => c.id === 'ollama') })}>Use Ollama</Button>
        </section>
      {/if}
      {#if !connections.length}
        {#if !view.can_store_keys}<KeysOff />{/if}
        <section class={panelClass} data-testid="ai-empty">
          <h2 class="mx-0 mt-0 mb-3.5 text-lg">Connect an AI</h2>
          <ProviderList keys={view.can_store_keys} {found} onchoose={(start) => (dialog = { kind: 'connect', start })} />
        </section>
      {:else}
        <section class={panelClass}>
          <h2 class="mx-0 mt-0 mb-3.5 text-lg">Connections</h2>
          <ul class="m-0 -mb-4 list-none p-0" data-testid="ai-connections">
            {#each connections as c (c.id)}
              {@const s = stateOf(c)}
              {@const share = used(c)}
              <li class="flex flex-wrap items-center gap-x-6 gap-y-3 border-t border-line-soft py-4">
                <div class="min-w-60 flex-1">
                  <div class="flex flex-wrap items-center gap-2.5"><h3 class="m-0 text-body font-semibold wrap-anywhere">{c.name}</h3><Badge tone={s.tone}>{s.label}</Badge></div>
                  <p class="mt-1 mb-0 text-control text-muted wrap-anywhere">{s.text}</p>
                </div>
                <div class="w-52 text-control text-muted">
                  {#if c.billing === 'free'}No charge
                  {:else if c.billing === 'plan'}In the ChatGPT plan
                  {:else if c.monthly_limit}
                    {spent(c.spent)} of {money(c.monthly_limit)} this month
                    <span class="mt-2 block h-1 w-38 overflow-hidden rounded-full bg-line-soft" aria-hidden="true"><span class="block h-full rounded-full bg-accent" style:width="{(share ?? 0) * 100}%"></span></span>
                  {:else}{spent(c.spent)} this month{/if}
                </div>
                {#if c.trouble === 'key_refused' && c.billing !== 'plan'}
                  <Button class="min-w-30" aria-label="Replace key for {c.name}" onclick={() => (dialog = { kind: 'manage', id: c.id, renew: true })}>Replace key</Button>
                {:else}
                  <Button class="min-w-30" aria-label="Manage {c.name}" onclick={() => (dialog = { kind: 'manage', id: c.id, renew: false })}>Manage</Button>
                {/if}
              </li>
            {/each}
          </ul>
        </section>

        <section class={panelClass}>
          <div class="flex flex-wrap items-center justify-between gap-2">
            <div class="min-w-60 flex-1">
              <h2 class="m-0 text-lg">Models</h2>
              <p class="mt-1 mb-0 text-control text-muted">Prices in US dollars for 1 million tokens. A page of text is roughly 1,000 tokens.</p>
            </div>
            {#if inUse.some((r) => r.c.billing === 'per_token')}<Button variant="link" onclick={() => (dialog = { kind: 'prices' })}>Edit prices</Button>{/if}
          </div>
          {#if inUse.length}
            <div class="mt-4 max-w-96">
              <Field label="Answers first" hint="People can choose another one in the Assistant.">
                {#snippet control(a)}
                  <select {...a} disabled={saving} value={first ? keyOf(first) : ''} onchange={(e) => answerFirst(e.currentTarget.value)}>
                    {#if !first}<option value="">The first one in the list</option>{/if}
                    {#each inUse as r (keyOf(r))}<option value={keyOf(r)}>{r.m.name}, {r.c.name}</option>{/each}
                  </select>
                {/snippet}
              </Field>
            </div>
          {/if}
          {#if everything && models.length > 12}
            <div class="mt-4 max-w-96">
              <Field label="Find a model">
                {#snippet control(a)}<input {...a} type="search" autocomplete="off" bind:value={search} />{/snippet}
              </Field>
            </div>
          {/if}
          <table class="mt-4.5 w-full border-collapse text-md" data-testid="ai-model-list">
            <caption class="sr-only">Models</caption>
            <thead>
              <tr>
                <th scope="col" class={[headClass, 'text-left!']}>Model</th>
                <th scope="col" class={[headClass, 'max-sm:hidden']}>Can read</th>
                <th scope="col" class={[headClass, 'max-sm:hidden']}>You send</th>
                <th scope="col" class={[headClass, 'max-sm:hidden']}>It writes</th>
                <th scope="col" class={headClass}>In use</th>
              </tr>
            </thead>
            <tbody>
              {#each matching.slice(0, SHOWN) as r (keyOf(r))}
                <tr>
                  <th scope="row" class={[cellClass, 'text-left! font-medium wrap-anywhere']}>
                    <span class="flex flex-wrap items-center gap-2.5">{r.m.name}{#if r.m.default}<Badge tone="info">Default</Badge>{/if}</span>
                    <span class="block text-sm font-normal text-muted">{r.c.name}<span class="sm:hidden">, {prices(r.m, r.c.billing)}</span></span>
                  </th>
                  <td class={[cellClass, 'max-sm:hidden']}>{size(r.m.context_tokens)}</td>
                  <td class={[cellClass, 'max-sm:hidden']}>{price(r.m, 'input', r.c.billing)}</td>
                  <td class={[cellClass, 'max-sm:hidden']}>{price(r.m, 'output', r.c.billing)}</td>
                  <td class={cellClass}>
                    <input
                      type="checkbox" checked={r.m.enabled} disabled={saving || r.m.default}
                      title={r.m.default ? 'Choose another model to answer first, then you can turn this one off' : undefined}
                      aria-label="Use {r.m.name} of {r.c.name}" onchange={(e) => use(r, e.currentTarget.checked)}
                    />
                  </td>
                </tr>
              {:else}
                <tr><td colspan="5" class="border-t border-line-soft py-6 text-center text-muted">{everything ? 'No model has this name.' : 'No model is in use.'}</td></tr>
              {/each}
            </tbody>
          </table>
          {#if matching.length > SHOWN}<p class="mt-3 mb-0 text-sm text-muted">{matching.length - SHOWN} more. Search to find them.</p>{/if}
          {#if models.length > inUse.length}
            <p class="mt-3 mb-0"><Button variant="link" class="px-0!" aria-expanded={everything} onclick={() => { everything = !everything; search = ''; }}>
              {everything ? 'Show only models in use' : `Show all ${models.length} models`}
            </Button></p>
          {/if}
        </section>
      {/if}
    </div>

    {#if dialog?.kind === 'connect'}
      <ConnectAi
        start={dialog.start} back={dialog.back} keys={view.can_store_keys} secretManager={view.secret_manager} {found} first={first?.m.name}
        onclose={() => (dialog = null)} ondone={() => load()}
      />
    {:else if managed && dialog?.kind === 'manage'}
      {#key managed.id}
        <ManageAi connection={managed} renew={dialog.renew} onclose={() => (dialog = null)} onchange={changed} />
      {/key}
    {:else if dialog?.kind === 'prices'}
      <EditPrices {connections} onclose={() => (dialog = null)} onsaved={() => changed('Prices saved')} />
    {/if}
  {/if}
</AdminOnly>
