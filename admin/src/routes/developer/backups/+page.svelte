<script lang="ts">
  import { api, ApiError, RateLimitedError } from '#lib/api/index.ts';
  import { describeError } from '#lib/api/errors.ts';
  import {
    PARTS, SETTINGS, TROUBLE, WEEKDAYS, backUp, checkBackup, deleteBackup, doing, getBackups, hours, lastError, pending,
    restoreBackup, savePlan, tested, toLocalDay, took, toUtcDay, when, type Backup, type BackupState, type Every
  } from '#lib/backups.ts';
  import AdminOnly from '#lib/components/AdminOnly.svelte';
  import { Alert, Badge, Button, DataTable, Dialog, Field, PageHeader, Spinner, toasts } from '#lib/components/kit/index.ts';
  import { poll } from '#lib/components/monitoring/poll.ts';
  import { show } from '#lib/monitoring.ts';
  import { auth } from '#lib/stores/auth.svelte.ts';

  let view = $state.raw<BackupState>();
  let failed = $state('');
  let busy = $state(false);

  /** The plan as it is being edited; the weekday is the local one. */
  let form = $state<{ every: Every; hour: number; day: number; days: number; months: number; test: boolean }>();
  const times = hours();

  async function load(signal?: AbortSignal) {
    try {
      const next = await getBackups();
      if (signal?.aborted) return;
      view = next;
      failed = '';
      // Later answers must not undo what is being typed.
      if (next.set_up && !form) {
        const p = next.plan;
        form = {
          every: p.every, hour: p.hour, day: toLocalDay(p.weekday, p.hour), days: p.keep_days, months: p.keep_months, test: p.check_weekly
        };
      }
    } catch (e) {
      if (!signal?.aborted) failed = describeError(e);
    }
  }

  $effect(() => {
    if (!auth.isAdmin) return;
    return poll(load, 5_000);
  });

  async function act(task: () => Promise<unknown>, done: string) {
    busy = true;
    try {
      await task();
      toasts.ok(done);
      await load();
    } catch (e) {
      toasts.error(describeError(e));
    } finally {
      busy = false;
    }
  }

  function save(event: SubmitEvent) {
    event.preventDefault();
    const f = form;
    if (!f) return;
    void act(() => savePlan({
      every: f.every, hour: f.hour, weekday: toUtcDay(f.day, f.hour), keep_days: f.days, keep_months: f.months, check_weekly: f.test
    }), 'Plan saved');
  }

  /** Restoring and deleting ask for the password first. */
  let asking = $state<{ kind: 'restore' | 'delete'; backup: Backup } | null>(null);
  let password = $state('');
  let wrong = $state('');

  function ask(kind: 'restore' | 'delete', backup: Backup) {
    password = '';
    wrong = '';
    asking = { kind, backup };
  }

  async function confirm(event: SubmitEvent) {
    event.preventDefault();
    const email = auth.user?.email;
    if (!asking || !email) return;
    const { kind, backup } = asking;
    busy = true;
    wrong = '';
    try {
      await api.confirmPassword(email, password);
    } catch (e) {
      wrong = e instanceof RateLimitedError ? 'Too many failed attempts. Try again later.'
        : e instanceof ApiError && e.status === 401 ? 'Wrong password.' : describeError(e);
      busy = false;
      return;
    } finally {
      password = '';
    }
    asking = null;
    if (kind === 'restore') await act(() => restoreBackup(backup.name), 'The restore will start in a moment');
    else await act(() => deleteBackup(backup.name), 'The backup will be deleted');
  }

  const now = $derived(view?.set_up ? doing(view.runs) : '');
  const error = $derived(view?.set_up ? lastError(view.runs) : null);
  // Long enough to switch over, then it is only in the way.
  const restored = $derived(view?.set_up ? view.runs.find((r) =>
    r.kind === 'restore' && r.state === 'done' && Date.now() - Date.parse(r.finished_at ?? '') < 86_400_000) : undefined);

  const panelClass =
    'min-w-0 rounded-lg border border-transparent bg-panel p-6 shadow-card max-[700px]:p-4.5 [&_.table-wrap]:rounded-none [&_.table-wrap]:bg-transparent [&_.table-wrap]:shadow-none';
  const rowClass =
    'flex items-center justify-between gap-3.5 border-b border-line-soft px-0 py-3 last:border-b-0 last:pb-0';
</script>

<svelte:head><title>Backups · Contentera</title></svelte:head>
<AdminOnly>
  <PageHeader title="Backups">
    {#snippet actions()}
      {#if view?.set_up}
        <Button variant="primary" disabled={busy || pending(view.runs, 'backup')} onclick={() => act(backUp, 'The backup will start in a moment')}>Back up now</Button>
      {/if}
    {/snippet}
  </PageHeader>
  {#if failed}<Alert tone="danger">Could not read the backups: {failed}</Alert>{/if}
  {#if !view}
    {#if !failed}<Spinner label="Loading the backups" />{/if}
  {:else if !view.set_up}
    <section class={[panelClass, 'grid gap-3 [&_p]:m-0']} data-testid="backups-off">
      <h2 class="m-0 text-lg">Backups are not set up</h2>
      <p>Contentera can back up its own databases to a folder or to S3 storage. The person who runs the server adds two settings and restarts it:</p>
      <dl class="m-0">
        <div class={rowClass}><dt><code>CONTENTERA_BACKUP_TO</code></dt><dd class="m-0 text-right text-muted">A folder, or <code>s3://bucket/folder</code></dd></div>
        <div class={rowClass}><dt><code>CONTENTERA_BACKUP_KEY</code></dt><dd class="m-0 text-right text-muted">64 hex digits, from <code>openssl rand -hex 32</code></dd></div>
      </dl>
      <p>Keep a copy of the key outside the server. Without it, nobody can open the backups.</p>
    </section>
  {:else}
    <div class="grid gap-5 tabular-nums" data-testid="backups">
      {#if view.trouble}
        <Alert tone="warn" flush title={TROUBLE[view.trouble].title}>{TROUBLE[view.trouble].text}{#if error} Reason: {error}{/if}</Alert>
      {:else if error}
        <Alert tone="danger" flush title="The last step did not work">{error}</Alert>
      {/if}
      {#if view.storage.secrets === false}
        <Alert tone="warn" flush title="Secrets are not in the backups">Set <code>CONTENTERA_BACKUP_VAULT_DATABASE_URL</code> on the server to include them.</Alert>
      {/if}
      {#if restored?.result}
        <Alert tone="ok" flush title="Restored into new databases" testid="restored">
          The running databases were not changed. To switch over, use these names in the server settings and restart it:
          <ul class="my-2 pl-5">
            {#each restored.result as r (r.part)}<li>{PARTS[r.part]}: <code class="wrap-anywhere">{r.database}</code> in <code class="wrap-anywhere">{SETTINGS[r.part]}</code></li>{/each}
          </ul>
        </Alert>
      {/if}

      <section class={panelClass}>
        <div class="mb-3 flex flex-wrap items-center justify-between gap-x-5 gap-y-2">
          <h2 class="m-0 text-lg">All backups</h2>
          <span class="text-muted" role="status">{now}</span>
        </div>
        <DataTable
          caption="Backups"
          testid="backup-list"
          rowKey={(b) => b.name}
          rows={view.backups}
          emptyText="No backup yet. The first one is made by the plan, or when you press Back up now."
          columns={[
            { key: 'taken_at', label: 'Data from' },
            { key: 'bytes', label: 'Size', align: 'end' },
            { key: 'took', label: 'Took', align: 'end' },
            { key: 'checked_at', label: 'Test restore' },
            { key: 'actions', label: 'Actions', align: 'end', hideLabel: true }
          ]}
        >
          {#snippet cell(b, col)}
            {#if col.key === 'taken_at'}<b class="whitespace-nowrap">{when(b.taken_at)}</b>
            {:else if col.key === 'bytes'}<span class="whitespace-nowrap">{show(b.bytes, 'bytes')}</span>
            {:else if col.key === 'took'}<span class="whitespace-nowrap">{took(b)}</span>
            {:else if col.key === 'checked_at'}<span title={b.check_error ?? (b.checked_at ? when(b.checked_at) : undefined)}><Badge tone={tested(b).tone}>{tested(b).text}</Badge></span>
            {:else}
              {@const runs = view?.set_up ? view.runs : []}
              <span class="inline-flex gap-2">
                <Button size="sm" disabled={busy || pending(runs, 'check', b.name)} aria-label="Test the backup of {when(b.taken_at)}" onclick={() => act(() => checkBackup(b.name), 'The test will start in a moment')}>Test</Button>
                <Button size="sm" disabled={busy || pending(runs, 'restore', b.name)} aria-label="Restore the backup of {when(b.taken_at)}" onclick={() => ask('restore', b)}>Restore</Button>
                <Button size="sm" disabled={busy || pending(runs, 'delete', b.name)} aria-label="Delete the backup of {when(b.taken_at)}" onclick={() => ask('delete', b)}>Delete</Button>
              </span>
            {/if}
          {/snippet}
        </DataTable>
      </section>

      <div class="grid min-w-0 grid-cols-2 gap-5 max-lg:grid-cols-1">
        <section class={panelClass}>
          <h2 class="mx-0 mt-0 mb-4 text-lg">Plan</h2>
          {#if form}
            <form class="grid gap-4 [&_input:not([type=checkbox])]:max-w-32" onsubmit={save} data-testid="backup-plan">
              <Field label="Make a backup">
                {#snippet control(a)}
                  <select {...a} bind:value={form!.every}>
                    <option value="hour">Every hour</option><option value="day">Every day</option>
                    <option value="week">Every week</option><option value="never">Only by hand</option>
                  </select>
                {/snippet}
              </Field>
              {#if form.every === 'week'}
                <Field label="On">
                  {#snippet control(a)}<select {...a} bind:value={form!.day}>{#each WEEKDAYS as d, i (d)}<option value={i + 1}>{d}</option>{/each}</select>{/snippet}
                </Field>
              {/if}
              {#if form.every === 'day' || form.every === 'week'}
                <Field label="At" hint="Your local time">
                  {#snippet control(a)}<select {...a} bind:value={form!.hour}>{#each times as h (h.utc)}<option value={h.utc}>{h.label}</option>{/each}</select>{/snippet}
                </Field>
              {/if}
              <Field label="Keep every backup for" hint="Days">
                {#snippet control(a)}<input {...a} type="number" min="1" max="3650" required bind:value={form!.days} />{/snippet}
              </Field>
              <Field label="Keep one backup a month for" hint="Months. 0 keeps none.">
                {#snippet control(a)}<input {...a} type="number" min="0" max="120" required bind:value={form!.months} />{/snippet}
              </Field>
              <label class="flex items-center gap-2.5"><input type="checkbox" bind:checked={form.test} /> Test a backup every week</label>
              <span><Button type="submit" {busy}>Save plan</Button></span>
            </form>
          {/if}
        </section>
        <section class={panelClass}>
          <h2 class="mx-0 mt-0 mb-2 text-lg">What is in a backup</h2>
          <dl class="m-0">
            <div class={rowClass}><dt><b>Main database</b><small class="block text-sm font-normal text-muted">Content, drafts, accounts, activity and websites</small></dt><dd class="m-0"><Badge tone="ok">Included</Badge></dd></div>
            {#if view.storage.flex}<div class={rowClass}><dt><b>Flex database</b><small class="block text-sm font-normal text-muted">Custom fields, from the same moment</small></dt><dd class="m-0"><Badge tone="ok">Included</Badge></dd></div>{/if}
            {#if view.storage.secrets !== null}<div class={rowClass}><dt><b>Secrets</b><small class="block text-sm font-normal text-muted">Encrypted. The key that opens them is never in a backup, so keep it yourself.</small></dt><dd class="m-0"><Badge tone={view.storage.secrets ? 'ok' : 'warn'}>{view.storage.secrets ? 'Included' : 'Not included'}</Badge></dd></div>{/if}
            <div class={rowClass}><dt><b>Server settings and published files</b></dt><dd class="m-0"><Badge>Not included</Badge></dd></div>
            <div class={rowClass}><dt><b>{view.storage.kind === 's3' ? 'S3 storage' : 'Folder'}</b><small class="block text-sm font-normal text-muted">Set on the server</small></dt><dd class="m-0 text-right wrap-anywhere"><code>{view.storage.place}</code></dd></div>
            <div class={rowClass}><dt><b>Backup key</b><small class="block text-sm font-normal text-muted">Keep a copy outside the server. Without it, nobody can open the backups.</small></dt><dd class="m-0"><code>{view.storage.key_id}</code></dd></div>
          </dl>
        </section>
      </div>
    </div>
  {/if}

  <Dialog open={!!asking} title={asking?.kind === 'delete' ? 'Delete this backup?' : 'Restore this backup?'} onclose={() => (asking = null)} hideClose>
    {#if asking}
      <form id="backup-confirm" class="grid gap-3" onsubmit={confirm}>
        {#if asking.kind === 'delete'}
          <p>The backup of {when(asking.backup.taken_at)} cannot be brought back.</p>
        {:else}
          <p>The backup of {when(asking.backup.taken_at)} goes into new databases. The website keeps running on the present ones.</p>
        {/if}
        <input type="hidden" name="username" autocomplete="username" value={auth.user?.email} />
        <Field label="Your password" error={wrong || null} required>
          {#snippet control(a)}<input {...a} type="password" autocomplete="current-password" bind:value={password} />{/snippet}
        </Field>
      </form>
    {/if}
    {#snippet footer()}
      <Button disabled={busy} onclick={() => (asking = null)}>Cancel</Button>
      <Button type="submit" form="backup-confirm" variant={asking?.kind === 'delete' ? 'danger' : 'primary'} {busy}>{asking?.kind === 'delete' ? 'Delete' : 'Restore'}</Button>
    {/snippet}
  </Dialog>
</AdminOnly>
