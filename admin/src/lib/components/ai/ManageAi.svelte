<!-- One connection: its name, who can use it, the limit, the key, a check, and the way out. -->
<script lang="ts">
  import { amount, changeAi, checkAi, disconnectAi, PLAN_USAGE, spent, state as stateOf, type Access, type Connection } from '#lib/ai-models.ts';
  import { signIn } from '#lib/ai-sign-in.ts';
  import { api, type Role } from '#lib/api/index.ts';
  import { describeError } from '#lib/api/errors.ts';
  import { when } from '#lib/backups.ts';
  import { auth } from '#lib/stores/auth.svelte.ts';
  import ConfirmDialog from '#lib/components/ConfirmDialog.svelte';
  import { Alert, Button, Dialog, Field } from '#lib/components/kit/index.ts';

  interface Props {
    connection: Connection;
    /** Start with a new key. */
    renew?: boolean;
    onclose: () => void;
    /** Without a connection: it is gone. */
    onchange: (done: string, c?: Connection) => void;
  }

  let { connection, renew = false, onclose, onchange }: Props = $props();

  // The form starts from the connection; later changes of it must not undo what is typed.
  // svelte-ignore state_referenced_locally
  const { name: oldName, access: oldAccess, roles: oldRoles, monthly_limit: oldLimit } = connection;
  let name = $state(oldName);
  let access = $state<Access>(oldAccess);
  let chosen = $state<string[]>([...oldRoles]);
  let limit = $state(oldLimit ?? '');
  // svelte-ignore state_referenced_locally
  let replacing = $state(renew);
  let key = $state('');
  let roles = $state.raw<Role[]>();
  let failed = $state('');
  let busy = $state('');
  let leaving = $state(false);

  const paid = $derived(connection.billing === 'per_token');
  const plan = $derived(connection.billing === 'plan');
  const own = $derived(connection.created_by === auth.user?.id);
  const month = new Date().toLocaleString('en-GB', { month: 'long', timeZone: 'UTC' });

  $effect(() => {
    if (access !== 'roles' || roles) return;
    api.listRoles().then((all) => (roles = all.filter((r) => r.app_access && !r.admin_access)), (e) => (failed = describeError(e)));
  });

  async function act(what: string, task: () => Promise<void>) {
    busy = what;
    failed = '';
    try {
      await task();
    } catch (e) {
      failed = describeError(e);
    } finally {
      busy = '';
    }
  }

  function save(event: SubmitEvent) {
    event.preventDefault();
    void act('save', async () => {
      const c = await changeAi(connection.id, {
        name: name.trim(), access, roles: chosen,
        ...(paid && { monthly_limit: limit.trim() ? amount(limit) : null }),
        ...(replacing && key.trim() && { key: key.trim() })
      });
      onchange('Saved', c);
      onclose();
    });
  }

  const check = () => act('check', async () => {
    const c = await checkAi(connection.id);
    onchange(c.trouble ? '' : `${c.name} answers`, c);
  });

  const leave = () => act('leave', async () => {
    await disconnectAi(connection.id);
    onchange(`${connection.name} is disconnected`);
    onclose();
  });

  const rowClass = 'flex flex-wrap items-center gap-x-4 gap-y-2 border-t border-line-soft py-3.5 [&>:first-child]:min-w-48 [&>:first-child]:flex-1';
</script>

<Dialog open title={connection.name} {onclose} testid="manage-ai">
  <form id="manage-ai" class="grid gap-4" onsubmit={save}>
    {#if failed}<Alert tone="danger" flush>{failed}</Alert>{/if}
    <Field label="Name" required>
      {#snippet control(a)}<input {...a} type="text" autocomplete="off" maxlength="80" bind:value={name} />{/snippet}
    </Field>
    {#if plan}
      <p class="m-0 text-muted">{own ? 'Only you can use it: it' : 'Only the person who connected it can use it: it'} counts against the ChatGPT plan. <a href={PLAN_USAGE} target="_blank" rel="noopener noreferrer">Manage usage</a></p>
    {:else}
    <Field label="Who can use it">
      {#snippet control(a)}
        <select {...a} bind:value={access}>
          <option value="everyone">Everyone who can use the Assistant</option>
          <option value="roles">Only some roles</option>
          <option value="owner">Only the person who connected it</option>
        </select>
      {/snippet}
    </Field>
    {/if}
    {#if access === 'roles' && roles}
      <fieldset class="m-0 grid gap-2.5 border-0 p-0">
        <legend class="mb-2 p-0 text-sm text-muted">Administrators can always use it.</legend>
        {#each roles as r (r.id)}
          <label class="flex items-center gap-2.5 font-normal"><input type="checkbox" value={r.id} bind:group={chosen} /> {r.name}</label>
        {:else}
          <p class="m-0 text-muted">No other role can open the admin.</p>
        {/each}
      </fieldset>
    {/if}
    {#if paid}
      <Field label="Stop at this amount each month, in US dollars" hint="{spent(connection.spent)} used in {month}. It starts again on the first day of the month. Leave empty for no limit.">
        {#snippet control(a)}<input {...a} type="text" inputmode="decimal" autocomplete="off" bind:value={limit} />{/snippet}
      </Field>
    {/if}
    <div>
      {#if plan}
        <div class={rowClass}>
          <div><b class="font-label">Sign-in</b><span class="block text-sm text-muted">{own ? `Since ${when(connection.key_set_at)}.` : 'Only the person who connected it can sign in again.'}</span></div>
          {#if own}<Button busy={busy === 'sign'} disabled={!!busy} onclick={() => act('sign', () => signIn('chatgpt', connection.id))}>Sign in again</Button>{/if}
        </div>
      {/if}
      {#if connection.key_hint}
        <div class={rowClass}>
          {#if replacing}
            <Field label="New key" hint="It is checked before it replaces the one that ends in {connection.key_hint}.">
              {#snippet control(a)}<input {...a} type="password" autocomplete="off" spellcheck="false" bind:value={key} />{/snippet}
            </Field>
          {:else}
            <div><b class="font-label">Key</b><span class="block text-sm text-muted">Ends in {connection.key_hint}, added {when(connection.key_set_at)}.</span></div>
            <Button aria-label="Replace the key" onclick={() => (replacing = true)}>Replace</Button>
          {/if}
        </div>
      {/if}
      <div class={rowClass}>
        <div>
          <b class="font-label">Connection</b>
          <span class="block text-sm text-muted">Last checked {when(connection.checked_at)}. {connection.trouble ? stateOf(connection).text : 'All fine.'}</span>
        </div>
        <Button busy={busy === 'check'} disabled={!!busy} onclick={check}>Check now</Button>
      </div>
      <div class={rowClass}>
        <div>
          <b class="font-label">Disconnect</b>
          <span class="block text-sm text-muted">{plan ? 'Ends the sign-in. ' : connection.key_hint ? 'Deletes the key here. ' : ''}Conversations stay.</span>
        </div>
        <Button disabled={!!busy} onclick={() => (leaving = true)}>Disconnect</Button>
      </div>
    </div>
  </form>
  {#snippet footer()}
    <Button variant="link" disabled={!!busy} onclick={onclose}>Cancel</Button>
    <Button type="submit" form="manage-ai" variant="primary" busy={busy === 'save'} disabled={!!busy || !name.trim() || (access === 'roles' && !chosen.length)}>Save</Button>
  {/snippet}
</Dialog>

<ConfirmDialog open={leaving} title="Disconnect {connection.name}?" confirmLabel="Disconnect" danger busy={busy === 'leave'} oncancel={() => (leaving = false)} onconfirm={leave}>
  <p>
    The Assistant can no longer answer with its models.
    {#if plan}Contentera also asks OpenAI to end the sign-in. You can check that in your ChatGPT settings.
    {:else if connection.key_hint}The key is deleted here, but it still works elsewhere. To end it, delete it where you created it.{/if}
  </p>
</ConfirmDialog>
