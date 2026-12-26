<script lang="ts">
  import AgentDialog from '#lib/components/kit/Dialog.svelte';
  import { PageHeader, Button, Badge } from '#lib/components/kit/index.ts';
  import McpServers from '../developer/McpServers.svelte';
  import EvalRun from '../developer/EvalRun.svelte';
  import { t } from '#lib/overview.ts';
  import { budgetState } from '#lib/developer.ts';
  import Alert from '#lib/components/kit/Alert.svelte';
  import { onMount, tick } from 'svelte';
  import {
    AUTONOMY_LEVELS,
    api,
    describeError,
    type Agent,
    type AgentToken,
    type AutonomyLevel,
    type CreatedAgentToken,
    type Role,
    type User
  } from '#lib/api/index.ts';
  import AdminOnly from '#lib/components/AdminOnly.svelte';
  import ConfirmDialog from '#lib/components/ConfirmDialog.svelte';
  import { formatTimestamp } from '#lib/datetime.ts';
  import { auth } from '#lib/stores/auth.svelte.ts';

  const AUTONOMY_HELP: Record<AutonomyLevel, string> = {
    suggest: 'only proposes changes',
    draft: 'writes drafts for review',
    edit: 'edits directly, no publishing',
    publish: 'edits and publishes'
  };

  let search = $state('');
  let agents = $state<Agent[]>([]);
  let users = $state<User[]>([]);
  let roles = $state<Role[]>([]);
  let loading = $state(true);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let busyRow = $state<string | null>(null);
  let rowError = $state<Record<string, string>>({});

  type FormState = { name: string; description: string; owner_user_id: string; autonomy_level: AutonomyLevel; cap_role_id: string; max_runs: string; max_calls: string; max_tokens: string };
  const emptyForm = (): FormState => ({ name: '', description: '', owner_user_id: auth.user?.id ?? '', autonomy_level: 'suggest', cap_role_id: '', max_runs: '', max_calls: '', max_tokens: '' });
  /** null = form hidden; '' = creating; otherwise the id of the agent being edited. */
  let editing = $state<string | null>(null);
  let form = $state<FormState>(emptyForm());
  let saving = $state(false);
  let formError = $state<string | null>(null);

  /** Agent whose tokens are shown. */
  let tokensOf = $state<Agent | null>(null);
  let tokens = $state<AgentToken[]>([]);
  let tokensLoading = $state(false);
  let tokenName = $state('');
  let tokenExpires = $state('');
  let tokenError = $state<string | null>(null);
  let issuing = $state(false);
  let created = $state<CreatedAgentToken | null>(null);
  let copied = $state(false);
  let copyFailed = $state(false);

  let toRevoke = $state<AgentToken | null>(null);
  let revoking = $state(false);
  let revokeError = $state<string | null>(null);

  let toDelete = $state<Agent | null>(null);
  let deleting = $state(false);
  let deleteError = $state<string | null>(null);

  const emailOf = (id: string) => users.find((u) => u.id === id)?.email ?? id;
  const roleName = (id: string | null) => (id ? (roles.find((r) => r.id === id)?.name ?? 'unknown role') : 'Owner role only');
  /** An admin owner without a cap role gives the agent no content rights (ADR-010). */
  const ownerIsAdmin = (ownerId: string) => {
    const roleId = users.find((u) => u.id === ownerId)?.role_id;
    return !!roleId && !!roles.find((r) => r.id === roleId)?.admin_access;
  };
  const uselessWithoutCap = (ownerId: string, capRoleId: string | null) => !capRoleId && ownerIsAdmin(ownerId);

  async function load() {
    loading = true;
    error = null;
    try {
      const [a, u, r] = await Promise.all([api.listAgents(), api.listUsers({ limit: 1000 }), api.listRoles()]);
      agents = a;
      users = u;
      roles = r;
    } catch (e) {
      error = describeError(e);
    } finally {
      loading = false;
    }
  }

  onMount(() => { if (auth.isAdmin) void load(); });

  let step = $state(0);
  let connected = $state<Agent | null>(null);
  const stages = ['Identity', 'Access', 'Review'];
  const cap = $derived(roles.find(r => r.id === form.cap_role_id));
  const noContent = $derived(uselessWithoutCap(form.owner_user_id, form.cap_role_id || null));
  function go(next: number) {
    formError = null;
    step = next;
    void tick().then(() => document.getElementById('agent-stage')?.focus());
  }
  function startCreate() {
    step = 0;
    connected = null;
    form = emptyForm();
    editing = '';
    formError = null;
  }

  function startEdit(a: Agent) {
    step = 0;
    form = {
      name: a.name,
      description: a.description,
      owner_user_id: a.owner_user_id,
      autonomy_level: a.autonomy_level,
      cap_role_id: a.cap_role_id ?? '',
      max_runs: a.max_runs_per_day === null ? '' : String(a.max_runs_per_day),
      max_tokens: a.max_tokens_per_day == null ? '' : String(a.max_tokens_per_day),
      max_calls: a.max_tool_calls_per_day == null ? '' : String(a.max_tool_calls_per_day)
    };
    editing = a.id;
    formError = null;
  }

  async function save(event: SubmitEvent) {
    event.preventDefault();
    if (saving) return;
    formError = null;
    notice = null;
    if (!form.name.trim()) {
      formError = 'Give the agent a name.';
      return;
    }
    const budget = (text: string): number | null | undefined => {
      if (text == null || String(text).trim() === '') return null;
      const n = Number(text);
      return Number.isSafeInteger(n) && n >= 0 ? n : undefined;
    };
    const runs = budget(form.max_runs);
    const calls = budget(form.max_calls);
    const modelTokens = budget(form.max_tokens);
    if (modelTokens === undefined || runs === undefined || calls === undefined) {
      formError = 'A daily budget is a whole number, or empty for no limit.';
      return;
    }
    if (step < 2) {
      go(step + 1);
      return;
    }
    saving = true;
    const input = {
      name: form.name.trim(),
      description: form.description.trim(),
      owner_user_id: form.owner_user_id || undefined,
      autonomy_level: form.autonomy_level,
      cap_role_id: form.cap_role_id || null,
      max_runs_per_day: runs,
      max_tokens_per_day: modelTokens,
      max_tool_calls_per_day: calls
    };
    try {
      if (editing) {
        const updated = await api.updateAgent(editing, input);
        agents = agents.map((a) => (a.id === updated.id ? updated : a));
        notice = `Agent “${updated.name}” was saved.`;
      } else {
        const agent = await api.createAgent(input);
        connected = agent;
        agents = [...agents, agent].sort((a, b) => a.name.localeCompare(b.name));
        notice = `Agent “${agent.name}” was created. Issue it a token to let it act.`;
      }
      editing = null;
    } catch (e) {
      formError = describeError(e);
    } finally {
      saving = false;
    }
  }

  async function togglePause(a: Agent) {
    busyRow = a.id;
    delete rowError[a.id];
    try {
      const updated = a.status === 'active' ? await api.pauseAgent(a.id) : await api.resumeAgent(a.id);
      agents = agents.map((x) => (x.id === updated.id ? updated : x));
    } catch (e) {
      rowError[a.id] = describeError(e);
    } finally {
      busyRow = null;
    }
  }

  async function loadTokens() {
    if (!tokensOf) return;
    tokensLoading = true;
    tokenError = null;
    try {
      tokens = await api.listAgentTokens(tokensOf.id);
    } catch (e) {
      tokenError = describeError(e);
    } finally {
      tokensLoading = false;
    }
  }

  async function showTokens(a: Agent) {
    tokensOf = a;
    created = null;
    tokenName = '';
    tokenExpires = '';
    await tick();
    document.getElementById('tokens-h')?.focus();
    await loadTokens();
  }

  async function issue(event: SubmitEvent) {
    event.preventDefault();
    if (!tokensOf) return;
    tokenError = null;
    copied = false;
    copyFailed = false;
    if (!tokenName.trim()) {
      tokenError = 'Give the token a name, e.g. the run or host that will use it.';
      return;
    }
    let expiresAt: string | undefined;
    if (tokenExpires) {
      const t = Date.parse(tokenExpires);
      if (Number.isNaN(t) || t <= Date.now()) {
        tokenError = 'The expiry must be a date in the future.';
        return;
      }
      expiresAt = new Date(t).toISOString();
    }
    issuing = true;
    try {
      created = await api.createAgentToken(tokensOf.id, { name: tokenName.trim(), expires_at: expiresAt });
      tokenName = '';
      tokenExpires = '';
      await loadTokens();
    } catch (e) {
      tokenError = describeError(e);
    } finally {
      issuing = false;
    }
  }

  async function copy() {
    if (!created) return;
    try {
      await navigator.clipboard.writeText(created.token);
      copied = true;
      copyFailed = false;
    } catch {
      copyFailed = true;
    }
  }

  async function revoke() {
    if (!toRevoke || !tokensOf) return;
    revoking = true;
    revokeError = null;
    try {
      await api.revokeAgentToken(tokensOf.id, toRevoke.id);
      toRevoke = null;
      await loadTokens();
    } catch (e) {
      revokeError = describeError(e);
    } finally {
      revoking = false;
    }
  }

  async function remove() {
    if (!toDelete) return;
    deleting = true;
    deleteError = null;
    try {
      await api.deleteAgent(toDelete.id);
      agents = agents.filter((a) => a.id !== toDelete?.id);
      if (tokensOf?.id === toDelete.id) tokensOf = null;
      toDelete = null;
    } catch (e) {
      deleteError = describeError(e);
    } finally {
      deleting = false;
    }
  }

  function tokenStatus(t: AgentToken): 'revoked' | 'expired' | 'active' {
    if (t.revoked_at) return 'revoked';
    if (t.expires_at && Date.parse(t.expires_at) <= Date.now()) return 'expired';
    return 'active';
  }

  const cellClass =
    'py-4.5 wrap-anywhere first:min-w-40 max-[1088px]:block max-[1088px]:border-0 max-[1088px]:px-3 max-[1088px]:[&[data-label]]:before:block max-[1088px]:[&[data-label]]:before:text-sm max-[1088px]:[&[data-label]]:before:text-muted max-[1088px]:[&[data-label]]:before:content-[attr(data-label)]';
</script>

<svelte:head>
  <title>{t('Agents and MCP')} · Contentera admin</title>
</svelte:head>

<AdminOnly>
  <PageHeader title={t('Agents and MCP')}>
    {#snippet actions()}
      {#if editing === null}
        <Button onclick={load} busy={loading}>{t('Refresh')}</Button>
        <Button variant="primary" onclick={startCreate} data-testid="new-agent">{t('New agent')}</Button>
      {/if}
    {/snippet}
  </PageHeader>
  {#if notice}<Alert tone="ok">{notice}</Alert>{/if}

  {#if connected && !tokensOf && editing===null && agents.some(a=>a.id===connected?.id)}
    <section class="card mb-4 flex flex-wrap items-center gap-3">
      <div class="min-w-0 flex-1"><strong>Connect {connected.name}</strong>
        <p class="m-0 text-muted">Issue a separate token for each client so you can revoke access independently.</p>
      </div>
      <button onclick={()=>connected=null}>Later</button>
      <button class="primary" onclick={()=>{if(connected)void showTokens(connected);connected=null}}>Connect client</button>
    </section>
  {/if}
  {#if editing !== null}
    <AgentDialog open size="lg" dismissible={!saving} title={editing?'Edit agent':'New agent'} onclose={()=>{if(!saving)editing=null}}>
    <form class="grid gap-3 pb-3" id="agent-setup" onsubmit={save} novalidate data-testid="agent-form">

      <ol class="m-0 flex list-none gap-2 p-0" aria-label="Setup progress">
        {#each stages as stage, i (stage)}
          <li class="flex-1 border-t-3 pt-2 text-sm font-semibold {i <= step ? 'border-accent text-link' : 'border-line text-muted'}" aria-current={step===i?'step':undefined}>
            {i < step ? '✓' : i+1} · {stage}
          </li>
        {/each}
      </ol>
      <h2 class="mt-3 mb-0 text-lg" id="agent-stage" tabindex="-1">{['Who will this agent help?', 'How much can it do?', 'Review this agent'][step]}</h2>
      {#if step === 0}
        <p class="m-0 text-muted">Choose a recognizable name and the person responsible for this agent.</p>
        <div class="grid gap-4 sm:grid-cols-2">
        <div class="grid content-start gap-1">
          <label for="a-name">Name</label>
          <input class="w-full" id="a-name" type="text" bind:value={form.name} autocomplete="off" placeholder="e.g. Newsletter writer" />
        </div>
        <div class="grid content-start gap-1">
          <label for="a-owner">Owner</label>
          <select class="w-full" id="a-owner" bind:value={form.owner_user_id}>
            {#if users.length === 0}<option value={auth.user?.id ?? ''}>{auth.user?.email ?? 'me'}</option>{/if}
            {#each users as u (u.id)}<option value={u.id}>{u.email}</option>{/each}
          </select>
        </div>
        </div>
      <div class="grid content-start gap-1">
        <label for="a-desc">Description</label>
        <textarea class="w-full" id="a-desc" rows="2" bind:value={form.description} placeholder="What it does and who runs it"></textarea>
      </div>
      {:else if step === 1}
        <fieldset class="m-0 min-w-0 border-0 p-0">
          <legend class="mb-2 font-semibold">Autonomy level</legend>
          <div class="grid gap-2 sm:grid-cols-2">
            {#each AUTONOMY_LEVELS as level (level)}
              <label class="flex cursor-pointer items-center gap-3 rounded-lg border p-3 {level===form.autonomy_level?'border-accent bg-info-bg':'border-line'}">
                <input type="radio" name="autonomy" value={level} bind:group={form.autonomy_level} aria-label={level}/>
                <span><strong class="block capitalize">{level}</strong><small class="text-muted">{AUTONOMY_HELP[level]}</small></span>
              </label>
            {/each}
          </div>
        </fieldset>
        <div class="grid gap-1">
          <label for="a-cap">Cap role</label>
          <select class="w-full" id="a-cap" bind:value={form.cap_role_id}>
            <option value="">None (owner's role only)</option>
            {#each roles as r (r.id)}<option value={r.id}>{r.name}</option>{/each}
          </select>
        </div>
      <h3 class="mb-0">Daily limits</h3>
      <div class="grid gap-3 md:grid-cols-3">
        <div class="grid content-start gap-1">
          <label for="a-tokens">{t('Model tokens per day')}</label>
          <input class="w-full" id="a-tokens" type="number" min="0" step="1" bind:value={form.max_tokens} placeholder={t('no limit')} />
          <p class="small text-muted">{t('Reported by the agent runtime. Limits reset at 00:00 UTC.')}</p>
        </div>
        <div class="grid content-start gap-1">
          <label for="a-runs">Proposals per day</label>
          <input class="w-full" id="a-runs" type="number" min="0" step="1" bind:value={form.max_runs} placeholder="no limit" data-testid="budget-runs" />
          <p class="small text-muted">Change sets the agent may propose per UTC day.</p>
        </div>
        <div class="grid content-start gap-1">
          <label for="a-calls">Tool calls per day</label>
          <input class="w-full" id="a-calls" type="number" min="0" step="1" bind:value={form.max_calls} placeholder="no limit" data-testid="budget-calls" />
          <p class="small text-muted">MCP tool calls per UTC day, counted whatever the tool.</p>
        </div>
      </div>
      {:else}
        <dl class="m-0 grid grid-cols-[auto_1fr] gap-x-6 gap-y-3 rounded-lg border border-line p-5 [&_dd]:m-0 [&_dd]:wrap-anywhere [&_dt]:text-muted">
          <dt>Name</dt><dd>{form.name}</dd>
          <dt>Owner</dt><dd>{emailOf(form.owner_user_id)}</dd>
          <dt>Role limit</dt><dd>{roleName(form.cap_role_id || null)}</dd>
          <dt>Daily limits</dt><dd>{form.max_runs === '' || form.max_runs == null ? 'Unlimited' : form.max_runs} proposals · {form.max_calls === '' || form.max_calls == null ? 'Unlimited' : form.max_calls} tool calls · {form.max_tokens === '' || form.max_tokens == null ? 'Unlimited' : form.max_tokens} model tokens</dd>
          {#if form.description}<dt>Purpose</dt><dd>{form.description}</dd>{/if}
        </dl>
        {#if !editing}<small>Creating this agent does not issue a token. Connect a client after creation.</small>{/if}
      {/if}
      {#if step > 0}
        <aside class="rounded-lg bg-page p-4" aria-label="Access preview">
          <strong>Access preview · {form.autonomy_level}</strong>
          <p class="my-1">This agent {AUTONOMY_HELP[form.autonomy_level]}. Its permissions cannot exceed the owner’s access or the chosen role.</p>
          {#if noContent}<strong class="text-danger-fg" data-testid="cap-warning">No content access until you choose a cap role.</strong>
          {:else if cap?.admin_access && ownerIsAdmin(form.owner_user_id)}<strong class="text-danger-fg">Both roles are administrators. This grants administrator access.</strong>
          {:else if cap}<a href={'/roles/'+cap.id} target="_blank" rel="noreferrer">Check {cap.name} permissions ↗</a>{/if}
        </aside>
      {/if}
      {#if formError}<Alert tone="danger">{formError}</Alert>{/if}
    </form>
    {#snippet footer()}
        <button type="button" disabled={saving} onclick={() => (editing = null)}>Cancel</button>
        {#if step > 0}<button type="button" disabled={saving} onclick={()=>go(step-1)}>Back</button>{/if}
        <button type="submit" form="agent-setup" class="primary ml-auto" disabled={saving} data-testid={step===2?'save-agent':'agent-next'}>
          {saving ? 'Saving…' : step===0 ? 'Continue' : step===1 ? 'Review agent' : editing ? 'Save agent' : 'Create agent'}
        </button>
          {/snippet}
    </AgentDialog>
  {/if}

  {#if error}
    <Alert tone="danger">{error}</Alert>
  {:else if loading}
    <p class="text-muted" role="status">Loading agents…</p>
  {:else}
    <section class="card roster">
      <div class="flex flex-wrap items-center justify-between gap-3"><h2 class="m-0 text-lg">{t('Agents')} · {agents.length}</h2>
        <input class="w-[min(100%,22rem)]" type="search" bind:value={search} aria-label="Search agents" placeholder="Search agents…"/>
      </div>
      <p class="text-sm text-muted">{t('Daily usage resets at 00:00 UTC. Near budget starts at 80% of any limit.')}</p>
    <div class="table-wrap" role="region" aria-label={t('Agent budgets and actions')}>
      <table class="data max-[1088px]:block" data-testid="agents-table">
        <caption class="sr-only">Agents</caption>
        <thead class="max-[1088px]:absolute max-[1088px]:w-px max-[1088px]:overflow-hidden max-[1088px]:[clip-path:inset(100%)]">
          <tr class="max-[1088px]:block max-[1088px]:[.roster_tr+&]:border-t max-[1088px]:[.roster_tr+&]:border-t-line-soft"><th>{t('Agent')}</th><th>{t('Cap role')}</th><th>{t('Autonomy')}</th><th>{t('Tokens today')}</th><th>{t('Runs / calls')}</th><th>{t('Status')}</th><th><span class="sr-only">Actions</span></th></tr>
        </thead>
        <tbody class="max-[1088px]:block">
          {#each agents.filter(a=>a.name.toLowerCase().includes(search.trim().toLowerCase())) as a (a.id)}
            {@const state = budgetState(a)}
            <tr class="max-[1088px]:block max-[1088px]:[.roster_tr+&]:border-t max-[1088px]:[.roster_tr+&]:border-t-line-soft" data-testid="agent-row">
              <td class="py-4.5 wrap-anywhere first:min-w-40 max-[1088px]:block max-[1088px]:border-0 max-[1088px]:px-3">
                <strong class="[.roster_td:first-child_&]:text-link">{a.name}</strong>
                <div class="text-[0.875em] text-muted">{emailOf(a.owner_user_id)}</div>
                <div class="text-[0.875em] text-muted">{t('Created ')}{formatTimestamp(a.created_at)}</div>
                {#if a.description}<div class="text-[0.875em] text-muted">{a.description}</div>{/if}
                {#if rowError[a.id]}<div class="field-error" role="alert">{rowError[a.id]}</div>{/if}
              </td>
              <td class={cellClass} data-label={t('Cap role')}>
                {roleName(a.cap_role_id)}
                {#if uselessWithoutCap(a.owner_user_id, a.cap_role_id)}<span class="tag warn" title="Admin owner without a cap role: no content rights">no access</span>{/if}
              </td>
              <td class={cellClass} data-label={t('Autonomy')}><Badge>{a.autonomy_level}</Badge></td>
              <td class={cellClass} data-label={t('Tokens today')}>
                <div class="whitespace-nowrap">{a.usage?.tokens?.toLocaleString() ?? t('No data yet')} / {a.max_tokens_per_day?.toLocaleString() ?? '∞'}</div>
                {#if a.usage?.tokens != null && a.max_tokens_per_day}
                  <progress class="h-[.7rem] w-full accent-accent" aria-label={t('Token usage for ') + a.name} max={a.max_tokens_per_day} value={Math.min(a.usage.tokens,a.max_tokens_per_day)}></progress>
                {/if}
              </td>
              <td data-label={t('Runs / calls')} class="py-4.5 wrap-anywhere whitespace-nowrap first:min-w-40 max-[1088px]:block max-[1088px]:border-0 max-[1088px]:px-3 max-[1088px]:[&[data-label]]:before:block max-[1088px]:[&[data-label]]:before:text-sm max-[1088px]:[&[data-label]]:before:text-muted max-[1088px]:[&[data-label]]:before:content-[attr(data-label)]" data-testid="agent-usage">
                {#if a.usage}
                  {a.usage.proposals}/{a.max_runs_per_day ?? '∞'} proposals<br />
                  {a.usage.tool_calls}/{a.max_tool_calls_per_day ?? '∞'} calls
                {:else}–{/if}
              </td>
              <td class={cellClass} data-label={t('Status')}><Badge tone={state === 'active' ? 'ok' : 'warn'}>{state}</Badge></td>
              <td class="min-w-36 py-4.5 text-right wrap-anywhere first:min-w-40 max-[1088px]:block max-[1088px]:border-0 max-[1088px]:px-3 max-[1088px]:text-left">
                <button type="button" class="small m-0.5" onclick={() => startEdit(a)} aria-label="Edit agent {a.name}">Edit</button>
                <button type="button" class="small m-0.5" disabled={busyRow === a.id} onclick={() => togglePause(a)} aria-label="{a.status === 'active' ? 'Pause' : 'Resume'} agent {a.name}">
                  {a.status === 'active' ? 'Pause' : 'Resume'}
                </button>
                <button type="button" class="small m-0.5" onclick={() => showTokens(a)} aria-label="Tokens of agent {a.name}">Tokens</button>
                <button type="button" class="small danger m-0.5" onclick={() => (toDelete = a)} aria-label="Delete agent {a.name}">Delete</button>
              </td>
            </tr>
          {:else}
            <tr class="max-[1088px]:block max-[1088px]:[.roster_tr+&]:border-t max-[1088px]:[.roster_tr+&]:border-t-line-soft"><td colspan="7" class="px-6 py-4.5 text-center wrap-anywhere text-muted first:min-w-40 max-[1088px]:block max-[1088px]:border-0 max-[1088px]:px-3">{search.trim()?'No matching agents.':t('No agents yet.')}</td></tr>
          {/each}
        </tbody>
      </table>
    </div>
    </section>
  {/if}

  {#if tokensOf}
    <section class="card mt-4 grid gap-3" aria-labelledby="tokens-h" data-testid="agent-tokens">
      <div class="page-title">
        <h2 class="m-0" id="tokens-h" tabindex="-1">Tokens of “{tokensOf.name}”</h2>
        <button type="button" class="small" onclick={() => (tokensOf = null)}>Close</button>
      </div>

      {#if created}
        <div class="banner ok mx-0 mt-0 mb-3 grid gap-2" role="alert" data-testid="agent-token-secret-panel">
          <p class="m-0"><strong>Copy it now.</strong> This is the only time the secret of “{created.name}” is shown.</p>
          <div class="flex flex-wrap items-center gap-3">
            <code class="rounded-md border border-line bg-panel px-3 py-2 wrap-anywhere text-fg select-all" data-testid="agent-token-secret">{created.token}</code>
            <button type="button" onclick={copy}>{copied ? 'Copied' : 'Copy'}</button>
          </div>
          {#if copyFailed}<p class="field-error m-0">Copying failed: select the token above and copy it by hand.</p>{/if}
          <button class="justify-self-start" type="button" onclick={() => (created = null)}>I have stored it, hide it</button>
        </div>
      {/if}

      <form class="mb-4 grid max-w-208 gap-3" onsubmit={issue} novalidate>
        <div class="grid grid grid-cols-[repeat(auto-fit,minmax(13rem,1fr))] gap-3">
          <div class="grid content-start gap-1">
            <label for="at-name">Name</label>
            <input class="w-full" id="at-name" type="text" bind:value={tokenName} autocomplete="off" placeholder="e.g. nightly run" />
          </div>
          <div class="grid content-start gap-1">
            <label for="at-exp">Expires (optional, default 24 h)</label>
            <input class="w-full" id="at-exp" type="datetime-local" bind:value={tokenExpires} />
          </div>
        </div>
        {#if tokenError}<Alert tone="danger">{tokenError}</Alert>{/if}
        <div class="actions">
          <button type="submit" class="primary" disabled={issuing} data-testid="issue-agent-token">{issuing ? 'Issuing…' : 'Issue token'}</button>
        </div>
      </form>

      {#if tokensLoading}
        <p class="text-muted" role="status">Loading tokens…</p>
      {:else}
        <div class="table-wrap">
          <table class="data">
            <caption class="sr-only">Tokens of {tokensOf.name}</caption>
            <thead>
              <tr class="max-[1088px]:[.roster_tr+&]:border-t max-[1088px]:[.roster_tr+&]:border-t-line-soft"><th>Name</th><th>Prefix</th><th>Status</th><th>Created</th><th>Expires</th><th>Last used</th><th><span class="sr-only">Actions</span></th></tr>
            </thead>
            <tbody>
              {#each tokens as t (t.id)}
                {@const s = tokenStatus(t)}
                <tr class="max-[1088px]:[.roster_tr+&]:border-t max-[1088px]:[.roster_tr+&]:border-t-line-soft" data-testid="agent-token-row">
                  <td>{t.name}</td>
                  <td><code>…{t.prefix}…</code></td>
                  <td><span class="tag" class:ok={s === 'active'} class:danger={s === 'revoked'} class:warn={s === 'expired'}>{s}</span></td>
                  <td>{formatTimestamp(t.created_at)}</td>
                  <td>{t.expires_at ? formatTimestamp(t.expires_at) : 'never'}</td>
                  <td>{t.last_used_at ? formatTimestamp(t.last_used_at) : 'never'}</td>
                  <td class="min-w-36 text-right">
                    <button type="button" class="small m-0.5" disabled={s === 'revoked'} onclick={() => (toRevoke = t)} aria-label="Revoke token {t.name}">Revoke</button>
                  </td>
                </tr>
              {:else}
                <tr class="max-[1088px]:[.roster_tr+&]:border-t max-[1088px]:[.roster_tr+&]:border-t-line-soft"><td colspan="7" class="p-6 text-center text-muted">No tokens for this agent.</td></tr>
              {/each}
            </tbody>
          </table>
        </div>
      {/if}
    </section>
  {/if}

  <ConfirmDialog
    open={toRevoke !== null}
    title="Revoke token {toRevoke?.name ?? ''}?"
    confirmLabel="Revoke token"
    danger
    busy={revoking}
    onconfirm={revoke}
    oncancel={() => {
      toRevoke = null;
      revokeError = null;
    }}
  >
    <p>The agent can no longer use this token, from its next request on. This cannot be undone.</p>
    {#if revokeError}<Alert tone="danger">{revokeError}</Alert>{/if}
  </ConfirmDialog>

  <ConfirmDialog
    open={toDelete !== null}
    title="Delete agent {toDelete?.name ?? ''}?"
    confirmLabel="Delete agent"
    danger
    busy={deleting}
    onconfirm={remove}
    oncancel={() => {
      toDelete = null;
      deleteError = null;
    }}
  >
    <p>The agent and all its tokens are deleted. This cannot be undone.</p>
    {#if deleteError}<Alert tone="danger">{deleteError}</Alert>{/if}
  </ConfirmDialog>
  <div class="mt-5 grid grid-cols-[repeat(auto-fit,minmax(min(100%,24rem),1fr))] gap-5">
    <McpServers compact />
    <EvalRun compact />
  </div>
</AdminOnly>
