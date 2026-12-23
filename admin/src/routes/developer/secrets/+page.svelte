<script lang="ts">
  import { onMount } from 'svelte';
  import AdminOnly from '#lib/components/AdminOnly.svelte';
  import { Button, PageHeader } from '#lib/components/kit/index.ts';
  import { api, ApiError, RateLimitedError } from '#lib/api/index.ts';
  import { platforms } from '#lib/omni.ts';
  import { t } from '#lib/overview.ts';
  import { auth } from '#lib/stores/auth.svelte.ts';

  type Row = { path: string; revision: number; enabled: boolean; editable: boolean; bindable: boolean };
  type Binding = { consumer: string; destination: string };
  type Version = { revision: number; created_at: string };
  let rows = $state<Row[]>([]);
  let history = $state<Version[]>([]);
  let bindings = $state<Binding[]>([]);
  let consumer = $state('omni.telegram');
  let selected = $state<Row | null>(null);
  let busy = $state(false);
  let ready = $state(false);
  let message = $state('');
  /** The server refused: ask for the password, unless it was just confirmed. */
  let locked = $state(false);
  let confirmedAt = 0;

  // The channel kinds that can use a secret, with the setting that names their destination.
  const consumers = [
    ...platforms.map((p) => ({ id: 'omni.' + p.kind, name: p.name, field: p.choices ? undefined : p.field })),
    { id: 'omni.custom_http', name: t('Custom HTTP'), field: t('Endpoint URL') }
  ];
  const target = $derived(consumers.find((c) => c.id === consumer)?.field);

  async function request<T>(body: object): Promise<T> {
    const token = api.tokens.access;
    if (!token) throw new Error();
    const response = await fetch('/_management/secrets', {
      method: 'POST', credentials: 'omit', redirect: 'error', cache: 'no-store',
      headers: { Authorization: 'Bearer ' + token, 'Content-Type': 'application/json' },
      body: JSON.stringify(body)
    });
    if (response.status === 409) throw new Error('conflict');
    if (response.status === 403) throw new Error('access');
    if (!response.ok) throw new Error();
    return await response.json() as T;
  }

  async function run(task: () => Promise<void>, opening = false) {
    busy = true;
    message = '';
    try {
      await task();
    } catch (error) {
      const reason = error instanceof Error ? error.message : '';
      // The server gives one answer for an old sign-in and for a missing grant.
      // A minute less than its five, so an expiring sign-in is never called a missing grant.
      const recent = Date.now() - confirmedAt < 240_000;
      if (reason === 'access' && !recent) {
        locked = true;
        ready = false;
      }
      message = reason === 'conflict' ? t('Version conflict. Refresh before editing.') :
        reason === 'access' ? (recent
          ? t('Your account does not have access to these secrets. Ask the vault owner for a grant.')
          : opening ? t('Confirm your password to open this page.') : t('Confirm your password to continue. Nothing was changed.')) :
        t('Secret Manager unavailable. Check the packaged admin configuration.');
    } finally {
      busy = false;
    }
  }

  async function refresh() {
    selected = null;
    history = [];
    bindings = [];
    ready = false;
    rows = await request<Row[]>({ action: 'list' });
    ready = true;
    locked = false;
  }

  async function unlock(event: SubmitEvent & { currentTarget: HTMLFormElement }) {
    event.preventDefault();
    const form = event.currentTarget;
    const password = String(new FormData(form).get('password') ?? '');
    const email = auth.user?.email;
    form.reset();
    if (!email) return;
    busy = true;
    message = '';
    try {
      await api.confirmPassword(email, password);
    } catch (error) {
      message = error instanceof RateLimitedError ? t('Too many failed attempts. Try again later.') :
        error instanceof ApiError && error.status === 401 ? t('Wrong password.') :
        t('Could not confirm your password. Try again.');
      busy = false;
      return;
    }
    confirmedAt = Date.now();
    locked = false;
    await run(refresh);
  }

  function submit(event: SubmitEvent & { currentTarget: HTMLFormElement }) {
    event.preventDefault();
    const form = event.currentTarget;
    const fields = new FormData(form);
    const path = selected?.path ?? fields.get('path');
    const expected = selected?.revision ?? 0;
    form.reset();
    void run(async () => {
      await request({ action: 'set', path, expected, value: fields.get('value') });
      await refresh();
      message = t('Secret saved.');
    });
  }

  function allow(event: SubmitEvent & { currentTarget: HTMLFormElement }) {
    event.preventDefault();
    const form = event.currentTarget;
    const destination = new FormData(form).get('destination') ?? 'account';
    void run(async () => {
      bindings = await request<Binding[]>({ action: 'bind', path: selected?.path, consumer, destination });
      form.reset();
      message = t('Use allowed.');
    });
  }

  onMount(() => { void run(refresh, true); });

  const formClass = 'mx-0 my-4 grid max-w-128 gap-3 [&_button]:justify-self-start';
  const entryClass = 'flex flex-wrap items-center gap-3 border-b border-line px-0 py-3';
</script>

<svelte:head><title>{t('Secrets')} · Contentera</title></svelte:head>
<AdminOnly>
  <PageHeader title={t('Secrets')} />
  <p class="mt-0 max-w-176 text-muted">{t('Values are encrypted and never displayed. For safety, this page asks for your password again after five minutes.')}</p>
  {#if !locked}<Button disabled={busy} onclick={() => run(refresh)}>{t('Refresh')}</Button>{/if}
  <p role="status">{message}</p>
  {#if locked}
    <form class={formClass} onsubmit={unlock}>
      <input type="hidden" name="username" autocomplete="username" value={auth.user?.email} />
      <label class="grid gap-2">{t('Password for')} {auth.user?.email}
        <input name="password" type="password" required autocomplete="current-password" />
      </label>
      <Button variant="primary" type="submit" disabled={busy}>{t('Open secrets')}</Button>
    </form>
  {/if}
  {#if ready}
    {#each rows as row (row.path)}
      <div class={['entry', entryClass]}>
        <strong class="mr-auto wrap-anywhere">{row.path}</strong>
        <span>v{row.revision} · {row.enabled ? t('Active') : t('Disabled')}</span>
        <Button size="sm" disabled={busy} onclick={() => run(async () => {
          const versions = await request<Version[]>({ action: 'history', path: row.path });
          bindings = await request<Binding[]>({ action: 'bindings', path: row.path });
          selected = row;
          history = versions;
        })}>{t('Manage')}</Button>
      </div>
    {:else}
      <p>{t('No secrets in your namespaces yet.')}</p>
    {/each}
    {#key selected}
      <h2>{selected?.path ?? t('Create secret')}</h2>
      {#if selected}
        <Button disabled={busy} onclick={() => { selected = null; history = []; bindings = []; }}>{t('Back to create')}</Button>
        <h3>{t('Stored versions')}</h3>
        {#each history as version (version.revision)}
          <div class={['entry', entryClass]}>
            <strong class="mr-auto wrap-anywhere">v{version.revision} · {new Date(version.created_at).toLocaleString()}</strong>
            {#if selected.editable && version.revision < selected.revision}
              <Button size="sm" disabled={busy} onclick={() => {
                const row = selected;
                if (row && window.confirm(t('Restore this value as a new active version?'))) void run(async () => {
                  await request({ action: 'restore', path: row.path, source: version.revision, expected: row.revision });
                  await refresh();
                  message = t('Version restored.');
                });
              }}>{t('Restore')}</Button>
            {/if}
          </div>
        {/each}
        <h3>{t('Allowed uses')}</h3>
        <p>{t('Only these channels can use the secret, and only for this destination.')}</p>
        {#each bindings as use (use.consumer + ' ' + use.destination)}
          <div class={['entry', entryClass]}>
            <strong class="mr-auto wrap-anywhere">{consumers.find((c) => c.id === use.consumer)?.name ?? use.consumer} · {use.destination}</strong>
            {#if selected.bindable}
              <Button size="sm" disabled={busy} onclick={() => {
                const row = selected;
                if (row && window.confirm(t('Stop this use? Channels that rely on it stop publishing.'))) void run(async () => {
                  bindings = await request<Binding[]>({ action: 'unbind', path: row.path, consumer: use.consumer, destination: use.destination });
                  message = t('Use removed.');
                });
              }}>{t('Remove')}</Button>
            {/if}
          </div>
        {:else}
          <p>{t('Nothing can use this secret yet.')}</p>
        {/each}
        {#if selected.bindable}
          <form class={formClass} onsubmit={allow}>
            <label class="grid gap-2">{t('Channel type')}
              <select bind:value={consumer}>
                {#each consumers as c (c.id)}<option value={c.id}>{c.name}</option>{/each}
              </select>
            </label>
            {#if target}<label class="grid gap-2">{target}<input name="destination" required /></label>{/if}
            <Button type="submit" disabled={busy}>{t('Allow use')}</Button>
          </form>
        {/if}
      {/if}
      {#if !selected || selected.editable}
        <form class={formClass} onsubmit={submit} autocomplete="off">
          {#if !selected}
            <label class="grid gap-2">{t('Namespace/name')}<input name="path" required placeholder="integrations/mail" /></label>
          {/if}
          <label class="grid gap-2">{t('New value')}<input name="value" required type="password" autocomplete="new-password" /></label>
          <Button variant="primary" type="submit" disabled={busy}>{selected ? t('Replace value') : t('Create secret')}</Button>
        </form>
        {#if selected?.enabled}
          <Button variant="danger" disabled={busy} onclick={() => {
            const row = selected;
            if (row && window.confirm(t('Disable this secret?'))) void run(async () => {
              await request({ action: 'disable', path: row.path, expected: row.revision });
              await refresh();
              message = t('Secret disabled.');
            });
          }}>{t('Disable')}</Button>
        {/if}
      {/if}
    {/key}
  {/if}
</AdminOnly>
