<script lang="ts">
  import AgentDialog from '#lib/components/kit/Dialog.svelte';
  import { PageHeader, Button, Badge } from '#lib/components/kit/index.ts';
  import McpServers from '../developer/McpServers.svelte';
  import EvalRun from '../developer/EvalRun.svelte';
  import { t } from '#lib/overview.ts';
  import { budgetState } from '#lib/developer.ts';
  import Alert from '#lib/components/kit/Alert.svelte';
  import { onMount } from 'svelte';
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
  const emptyForm = (): FormState => ({ name: '', description: '', owner_user_id: auth.user?.id ?? '', autonomy_level: 'draft', cap_role_id: '', max_runs: '', max_calls: '', max_tokens: '' });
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

  function startCreate() {
    form = emptyForm();
    editing = '';
    formError = null;
  }

  function startEdit(a: Agent) {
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

  {#if editing !== null}
    <AgentDialog open title={editing?'Edit agent':'New agent'} onclose={()=>{if(!saving)editing=null}}>
    <form class="card form" onsubmit={save} novalidate data-testid="agent-form">

      <p class="muted lead">
        {t("An agent can only use permissions shared by its owner and its cap role. Both must be administrators to grant administrator access. Agent tokens expire after 24 hours by default.")}
      </p>
      <div class="grid">
        <div class="field">
          <label for="a-name">Name</label>
          <input id="a-name" type="text" bind:value={form.name} autocomplete="off" placeholder="e.g. Newsletter writer" />
        </div>
        <div class="field">
          <label for="a-owner">Owner</label>
          <select id="a-owner" bind:value={form.owner_user_id}>
            {#if users.length === 0}<option value={auth.user?.id ?? ''}>{auth.user?.email ?? 'me'}</option>{/if}
            {#each users as u (u.id)}<option value={u.id}>{u.email}</option>{/each}
          </select>
        </div>
        <div class="field">
          <label for="a-autonomy">Autonomy level</label>
          <select id="a-autonomy" bind:value={form.autonomy_level}>
            {#each AUTONOMY_LEVELS as level (level)}<option value={level}>{level}: {AUTONOMY_HELP[level]}</option>{/each}
          </select>
        </div>
        <div class="field">
          <label for="a-cap">Cap role</label>
          <select id="a-cap" bind:value={form.cap_role_id}>
            <option value="">None (owner's role only)</option>
            {#each roles as r (r.id)}<option value={r.id}>{r.name}</option>{/each}
          </select>
          {#if uselessWithoutCap(form.owner_user_id, form.cap_role_id || null)}
            <p class="muted" data-testid="cap-warning">The owner is an administrator: without a cap role this agent can do nothing with content. Pick a cap role.</p>
          {/if}
        </div>
      </div>
      <div class="grid">
        <div class="field">
          <label for="a-tokens">{t('Model tokens per day')}</label>
          <input id="a-tokens" type="number" min="0" step="1" bind:value={form.max_tokens} placeholder={t('no limit')} />
          <p class="muted small">{t('Reported by the agent runtime. Limits reset at 00:00 UTC.')}</p>
        </div>
        <div class="field">
          <label for="a-runs">Proposals per day</label>
          <input id="a-runs" type="number" min="0" step="1" bind:value={form.max_runs} placeholder="no limit" data-testid="budget-runs" />
          <p class="muted small">Change sets the agent may propose per UTC day.</p>
        </div>
        <div class="field">
          <label for="a-calls">Tool calls per day</label>
          <input id="a-calls" type="number" min="0" step="1" bind:value={form.max_calls} placeholder="no limit" data-testid="budget-calls" />
          <p class="muted small">MCP tool calls per UTC day, counted whatever the tool.</p>
        </div>
      </div>
      <div class="field">
        <label for="a-desc">Description</label>
        <textarea id="a-desc" rows="2" bind:value={form.description} placeholder="What it does and who runs it"></textarea>
      </div>
      {#if formError}<Alert tone="danger">{formError}</Alert>{/if}
      <div class="actions">
        <button type="submit" class="primary" disabled={saving} data-testid="save-agent">{saving ? 'Saving…' : editing ? 'Save agent' : 'Create agent'}</button>
        <button type="button" onclick={() => (editing = null)}>Cancel</button>
      </div>
    </form>
    </AgentDialog>
  {/if}

  {#if error}
    <Alert tone="danger">{error}</Alert>
  {:else if loading}
    <p class="muted" role="status">Loading agents…</p>
  {:else}
    <section class="card roster">
      <div class="roster-head"><h2>{t('Agents')} · {agents.length}</h2>
        <input type="search" bind:value={search} aria-label="Search agents" placeholder="Search agents…"/>
      </div>
      <p class="muted">{t('Daily usage resets at 00:00 UTC. Near budget starts at 80% of any limit.')}</p>
    <div class="table-wrap" role="region" aria-label={t('Agent budgets and actions')}>
      <table class="data" data-testid="agents-table">
        <caption class="visually-hidden">Agents</caption>
        <thead>
          <tr><th>{t('Agent')}</th><th>{t('Cap role')}</th><th>{t('Autonomy')}</th><th>{t('Tokens today')}</th><th>{t('Runs / calls')}</th><th>{t('Status')}</th><th><span class="visually-hidden">Actions</span></th></tr>
        </thead>
        <tbody>
          {#each agents.filter(a=>a.name.toLowerCase().includes(search.trim().toLowerCase())) as a (a.id)}
            {@const state = budgetState(a)}
            <tr data-testid="agent-row">
              <td>
                <strong>{a.name}</strong>
                <div class="muted desc">{emailOf(a.owner_user_id)}</div>
                <div class="muted desc">{t('Created ')}{formatTimestamp(a.created_at)}</div>
                {#if a.description}<div class="muted desc">{a.description}</div>{/if}
                {#if rowError[a.id]}<div class="field-error" role="alert">{rowError[a.id]}</div>{/if}
              </td>
              <td data-label={t('Cap role')}>
                {roleName(a.cap_role_id)}
                {#if uselessWithoutCap(a.owner_user_id, a.cap_role_id)}<span class="tag warn" title="Admin owner without a cap role: no content rights">no access</span>{/if}
              </td>
              <td data-label={t('Autonomy')}><Badge>{a.autonomy_level}</Badge></td>
              <td data-label={t('Tokens today')}>
                <div class="usage">{a.usage?.tokens?.toLocaleString() ?? t('No data yet')} / {a.max_tokens_per_day?.toLocaleString() ?? '∞'}</div>
                {#if a.usage?.tokens != null && a.max_tokens_per_day}
                  <progress aria-label={t('Token usage for ') + a.name} max={a.max_tokens_per_day} value={Math.min(a.usage.tokens,a.max_tokens_per_day)}></progress>
                {/if}
              </td>
              <td data-label={t('Runs / calls')} class="usage" data-testid="agent-usage">
                {#if a.usage}
                  {a.usage.proposals}/{a.max_runs_per_day ?? '∞'} proposals<br />
                  {a.usage.tool_calls}/{a.max_tool_calls_per_day ?? '∞'} calls
                {:else}–{/if}
              </td>
              <td data-label={t('Status')}><Badge tone={state === 'active' ? 'ok' : 'warn'}>{state}</Badge></td>
              <td class="row-actions">
                <button type="button" class="small" onclick={() => startEdit(a)} aria-label="Edit agent {a.name}">Edit</button>
                <button type="button" class="small" disabled={busyRow === a.id} onclick={() => togglePause(a)} aria-label="{a.status === 'active' ? 'Pause' : 'Resume'} agent {a.name}">
                  {a.status === 'active' ? 'Pause' : 'Resume'}
                </button>
                <button type="button" class="small" onclick={() => showTokens(a)} aria-label="Tokens of agent {a.name}">Tokens</button>
                <button type="button" class="small danger" onclick={() => (toDelete = a)} aria-label="Delete agent {a.name}">Delete</button>
              </td>
            </tr>
          {:else}
            <tr><td colspan="7" class="empty">{search.trim()?'No matching agents.':t('No agents yet.')}</td></tr>
          {/each}
        </tbody>
      </table>
    </div>
    </section>
  {/if}

  {#if tokensOf}
    <section class="card tokens" aria-labelledby="tokens-h" data-testid="agent-tokens">
      <div class="page-title">
        <h2 id="tokens-h">Tokens of “{tokensOf.name}”</h2>
        <button type="button" class="small" onclick={() => (tokensOf = null)}>Close</button>
      </div>

      {#if created}
        <div class="banner ok secret" role="alert" data-testid="agent-token-secret-panel">
          <p><strong>Copy it now.</strong> This is the only time the secret of “{created.name}” is shown.</p>
          <div class="secret-row">
            <code data-testid="agent-token-secret">{created.token}</code>
            <button type="button" onclick={copy}>{copied ? 'Copied' : 'Copy'}</button>
          </div>
          {#if copyFailed}<p class="field-error">Copying failed: select the token above and copy it by hand.</p>{/if}
          <button type="button" onclick={() => (created = null)}>I have stored it, hide it</button>
        </div>
      {/if}

      <form class="form" onsubmit={issue} novalidate>
        <div class="grid">
          <div class="field">
            <label for="at-name">Name</label>
            <input id="at-name" type="text" bind:value={tokenName} autocomplete="off" placeholder="e.g. nightly run" />
          </div>
          <div class="field">
            <label for="at-exp">Expires (optional, default 24 h)</label>
            <input id="at-exp" type="datetime-local" bind:value={tokenExpires} />
          </div>
        </div>
        {#if tokenError}<Alert tone="danger">{tokenError}</Alert>{/if}
        <div class="actions">
          <button type="submit" class="primary" disabled={issuing} data-testid="issue-agent-token">{issuing ? 'Issuing…' : 'Issue token'}</button>
        </div>
      </form>

      {#if tokensLoading}
        <p class="muted" role="status">Loading tokens…</p>
      {:else}
        <div class="table-wrap">
          <table class="data">
            <caption class="visually-hidden">Tokens of {tokensOf.name}</caption>
            <thead>
              <tr><th>Name</th><th>Prefix</th><th>Status</th><th>Created</th><th>Expires</th><th>Last used</th><th><span class="visually-hidden">Actions</span></th></tr>
            </thead>
            <tbody>
              {#each tokens as t (t.id)}
                {@const s = tokenStatus(t)}
                <tr data-testid="agent-token-row">
                  <td>{t.name}</td>
                  <td><code>…{t.prefix}…</code></td>
                  <td><span class="tag" class:ok={s === 'active'} class:danger={s === 'revoked'} class:warn={s === 'expired'}>{s}</span></td>
                  <td>{formatTimestamp(t.created_at)}</td>
                  <td>{t.expires_at ? formatTimestamp(t.expires_at) : 'never'}</td>
                  <td>{t.last_used_at ? formatTimestamp(t.last_used_at) : 'never'}</td>
                  <td class="row-actions">
                    <button type="button" class="small" disabled={s === 'revoked'} onclick={() => (toRevoke = t)} aria-label="Revoke token {t.name}">Revoke</button>
                  </td>
                </tr>
              {:else}
                <tr><td colspan="7" class="empty">No tokens for this agent.</td></tr>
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
  <div class="panels">
    <McpServers compact />
    <EvalRun compact />
  </div>
</AdminOnly>

<style>
  .lead {
    margin-top: 0;
  }
  .form {
    display: grid;
    gap: var(--space-3);
    margin-bottom: var(--space-4);
    max-width: 52rem;
  }
  .grid {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(13rem, 1fr));
    gap: var(--space-3);
  }
  .field {
    display: grid;
    gap: var(--space-1);
    align-content: start;
  }
  .field input,
  .field select,
  .field textarea {
    width: 100%;
  }
  .banner {
    margin: 0 0 var(--space-3);
  }
  .tokens {
    margin-top: var(--space-4);
    display: grid;
    gap: var(--space-3);
  }
  .tokens h2 {
    margin: 0;
  }
  .secret {
    display: grid;
    gap: var(--space-2);
  }
  .secret p {
    margin: 0;
  }
  .secret-row {
    display: flex;
    gap: var(--space-3);
    align-items: center;
    flex-wrap: wrap;
  }
  .secret code {
    padding: var(--space-2) var(--space-3);
    background: var(--surface);
    color: var(--text);
    border: 1px solid var(--border);
    border-radius: var(--radius-1);
    overflow-wrap: anywhere;
    user-select: all;
  }
  .secret > button {
    justify-self: start;
  }
  .row-actions { min-width:9rem; text-align:right; }
  .row-actions button { margin:.125rem; }
  .roster h2 { margin:0; font-size:var(--text-lg); }
  .roster p { font-size:var(--text-sm); }
  .roster .table-wrap { position:relative; }
  .roster td { overflow-wrap:anywhere; }
  .roster td:first-child { min-width:10rem; }
  @media (max-width: 68rem) {
    .roster thead { position:absolute; clip-path:inset(100%); width:1px; overflow:hidden; }
    .roster table, .roster tbody, .roster tr { display:block; }
    .roster tr + tr { border-top:1px solid var(--border); }
    .roster table.data td { display:block; border:0; padding:.4rem .75rem; }
    .roster td[data-label]::before { content:attr(data-label); color:var(--text-muted); display:block; font-size:var(--text-sm); }
    .roster .row-actions { text-align:left; }
  }
  .usage { white-space:nowrap; }
  progress { width:100%; height:.7rem; accent-color:var(--accent); }
  .panels { display:grid; grid-template-columns:repeat(auto-fit,minmax(min(100%,24rem),1fr)); gap:1rem; margin-top:1rem; }
  .desc {
    font-size: 0.875em;
  }
  td.empty {
    text-align: center;
    color: var(--text-muted);
    padding: var(--space-5);
  }
.roster-head {display:flex;align-items:center;justify-content:space-between;flex-wrap:wrap;gap:12px}
.roster-head input {width:min(100%,22rem);border-radius:14px}
.card.roster {border-color:var(--border-soft);padding:22px;border-radius:20px}
.roster table.data td {padding-block:18px}
.roster td:first-child strong {color:var(--accent)}
</style>
