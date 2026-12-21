<script lang="ts">
  import { page } from '$app/state';
  import { followReviews } from '#lib/api/events.ts';
  import { takeHandoff } from '#lib/agent/handoff.ts';
  import { getConversation, newConversationId, saveConversation, type StoredEntry } from '#lib/agent/history.ts';
  import { auth } from '#lib/stores/auth.svelte.ts';
  import PageHeader from '#lib/components/kit/PageHeader.svelte';
  import Alert from '#lib/components/kit/Alert.svelte';
  import { onMount, tick, untrack } from 'svelte';
  import { ApiError, api, describeError, isMock, mcpEndpoint, mockAgentToken, type Agent, type ChangeSet } from '#lib/api/index.ts';
  import { loadAgentToken, looksLikeAgentToken, saveAgentToken } from '#lib/agent/connection.ts';
  import { McpClient, McpError } from '#lib/agent/mcp.ts';
  import { availableModel, localModel } from '#lib/agent/local.ts';
  import { t } from '#lib/overview.ts';
  import { getRunner, McpHttpRunner, type AgentReply } from '#lib/agent/runner.ts';
  import ClassBadge from '#lib/components/ClassBadge.svelte';
  import StatusTag from '#lib/components/StatusTag.svelte';
  import { formatTimestamp } from '#lib/datetime.ts';

  const demo = getRunner();
  const local = new McpHttpRunner({ model: localModel });
  let model = $state<string | null>(null);
  let live = $state(false);
  const runner = $derived(live ? local : demo);
  let active: AbortController | undefined;
  let partial = $state('');

  function resetChat() {
    demo.reset?.();
    local.reset();
    entries = [];
    message = '';
    partial = '';
    sets = {};
    conversationId = newConversationId();
    pendingPrompt = '';
  }
  const EXAMPLES = ['Add a text field called subtitle to articles', 'Add a yes/no field called featured to articles'];

  type Entry =
    | { id: number; kind: 'me'; text: string }
    | { id: number; kind: 'agent'; reply: AgentReply }
    | { id: number; kind: 'problem'; text: string; code?: string };

  let agents = $state<Agent[]>([]);
  let loading = $state(true);
  let loadError = $state<string | null>(null);
  let selectedId = $state('');
  let token = $state('');
  let tokenOpen = $state(false);
  let message = $state('');
  let sending = $state(false);
  let entries = $state<Entry[]>([]);
  /** Live copies of the change sets the agent proposed, by id. */
  let sets = $state<Record<string, { set: ChangeSet } | { failed: string }>>({});
  let nextId = 0;
  /** The conversation this screen is holding; saved in this browser so Home can list and reopen it. */
  let conversationId = newConversationId();
  /** The prompt Home handed over. It stays in the box until it is sent, so adding the token does not lose it. */
  let pendingPrompt = '';
  let log = $state<HTMLElement>();
  let demoToken = $state<string | null>(null);

  const agent = $derived(agents.find((a) => a.id === selectedId) ?? null);
  const connected = $derived(looksLikeAgentToken(token));

  async function loadAgents(quiet = false) {
    if (!quiet) loading = true;
    try {
      agents = await api.listMyAgents();
      loadError = null;
      if (!agents.some((a) => a.id === selectedId)) selectedId = agents[0]?.id ?? '';
    } catch (e) {
      if (!quiet) loadError = describeError(e);
    } finally {
      loading = false;
    }
  }

  // Each agent has its own token; the field follows the selection.
  // Runs when another agent is selected only: typing in the token field must not reload the stored token.
  $effect(() => {
    const stored = selectedId ? loadAgentToken(selectedId) : '';
    untrack(() => {
      resetChat();
      token = stored;
      tokenOpen = !!selectedId && !looksLikeAgentToken(stored);
    });
  });

  onMount(() => {
    void start();
    void mockAgentToken().then((t) => (demoToken = t));
    const discovery = new AbortController();
    if (!isMock) void availableModel(discovery.signal).then(name => model = name).catch(() => {});
    const stop = followReviews(refreshSets);
    return () => {
      discovery.abort();
      active?.abort();
      runner.reset?.();
      stop();
    };
  });

  async function refreshSets() {
    for (const [id, s] of Object.entries(sets)) {
      if ('failed' in s || s.set.status === 'proposed') await watch(id);
    }
  }

  async function watch(id: string) {
    try {
      sets[id] = { set: await api.getChangeSet(id) };
    } catch (e) {
      sets[id] = { failed: e instanceof ApiError && e.status === 404 ? 'You can no longer see this change set.' : describeError(e) };
    }
  }

  function saveToken() {
    if (!agent) return;
    const keep = pendingPrompt;
    resetChat();
    saveAgentToken(agent.id, token);
    tokenOpen = !looksLikeAgentToken(token);
    if (keep) message = keep;
  }

  function useDemoToken() {
    if (!demoToken) return;
    token = demoToken;
    saveToken();
  }

  /** Keep the transcript in this browser: no server stores conversations, and no token is written. */
  function record() {
    const ownerId = auth.user?.id;
    // Without a signed-in person there is nobody to keep the conversation for.
    if (!agent || !ownerId || entries.length === 0) return;
    const stored: StoredEntry[] = entries.map((e) =>
      e.kind === 'me'
        ? { kind: 'me', text: e.text }
        : e.kind === 'problem'
          ? { kind: 'problem', text: e.text, ...(e.code ? { code: e.code } : {}) }
          : { kind: 'agent', reply: e.reply }
    );
    saveConversation({
      id: conversationId,
      ownerId,
      agentId: agent.id,
      title: '',
      updatedAt: new Date().toISOString(),
      entries: stored
    });
  }

  /** Open the conversation Home asked for, or send the prompt Home handed over. */
  async function start() {
    await loadAgents();
    const asked = page.url.searchParams.get('conversation');
    const stored = asked ? getConversation(asked) : null;
    // A conversation belongs to the person who held it: never reopen someone else's.
    if (stored && stored.ownerId === auth.user?.id) {
      if (agents.some((a) => a.id === stored.agentId)) selectedId = stored.agentId;
      await tick(); // the selection effect resets the chat and loads that agent's token
      conversationId = stored.id;
      entries = stored.entries.map((e) =>
        e.kind === 'me'
          ? { id: nextId++, kind: 'me', text: e.text }
          : e.kind === 'problem'
            ? { id: nextId++, kind: 'problem', text: e.text, code: e.code }
            : { id: nextId++, kind: 'agent', reply: e.reply }
      );
      for (const e of stored.entries) if (e.kind === 'agent' && e.reply.changeSet) void watch(e.reply.changeSet.id);
      void scroll();
      return;
    }
    const prompt = takeHandoff();
    if (!prompt) return;
    pendingPrompt = prompt;
    message = prompt;
    await tick();
    await send();
  }

  async function scroll() {
    await tick();
    log?.scrollTo?.({ top: log.scrollHeight });
  }

  async function send(e?: Event) {
    e?.preventDefault();
    const text = message.trim();
    if (!text || !agent || sending) return;
    if (!connected) {
      tokenOpen = true;
      return;
    }
    pendingPrompt = '';
    sending = true;
    active = new AbortController();
    const signal = active.signal;
    message = '';
    entries.push({ id: nextId++, kind: 'me', text });
    void scroll();
    try {
      const mcp = new McpClient({ url: mcpEndpoint.url, token: token.trim(), fetch: mcpEndpoint.fetch });
      const reply = await runner.run(text, {
        mcp, signal,
        onText(delta) {
          partial += delta;
          void scroll();
        }
      });
      signal.throwIfAborted();
      entries.push({ id: nextId++, kind: 'agent', reply });
      if (reply.changeSet) await watch(reply.changeSet.id);
      if (reply.error?.code === 'agent_budget_exceeded') {
        entries.push({ id: nextId++, kind: 'problem', code: 'agent_budget_exceeded', text: budgetText(reply.error.details) });
      }
    } catch (err) {
      if (signal.aborted) {
        entries.push({ id: nextId++, kind: 'problem', text: 'Stopped. Check Change sets for any proposal already sent.' });
        return;
      }
      const refused = err instanceof McpError && (err.status === 401 || err.status === 403);
      entries.push({ id: nextId++, kind: 'problem', code: refused ? 'token' : undefined, text: err instanceof Error ? err.message : String(err) });
      if (refused) tokenOpen = true;
    } finally {
      partial = '';
      active = undefined;
      sending = false;
      record();
      void loadAgents(true);
      void scroll();
    }
  }

  function budgetText(details: unknown): string {
    const d = typeof details === 'object' && details !== null ? (details as Record<string, unknown>) : {};
    const when = typeof d.resets_at === 'string' ? ` It resets at ${formatTimestamp(d.resets_at)}.` : '';
    return `The daily budget of this agent is used up, so nothing was sent.${when} An administrator can raise the budget.`;
  }

  const pct = (used: number, max: number | null) => (max && max > 0 ? Math.min(100, Math.round((used / max) * 100)) : 0);
</script>

<svelte:head>
  <title>Agent panel · Contentera admin</title>
</svelte:head>

<PageHeader title="Assistant" />
<p class="muted lead">
  {t('Ask an agent about your content or propose a change. Its permissions and autonomy determine whether a proposal needs review or takes effect immediately.')}
</p>

{#if loadError}
  <Alert tone="danger" testid="agents-error">
    <p>Cannot load your agents: {loadError}</p>
    <button type="button" onclick={() => loadAgents()}>Try again</button>
  </Alert>
{:else if loading}
  <p class="muted" role="status">Loading your agents…</p>
{:else if agents.length === 0}
  <Alert tone="warn" testid="no-agents">
    <p>You have no agents yet. An administrator creates an agent for you (Administration, Agents) and gives you its token.</p>
  </Alert>
{:else if agent}
  <div class="layout">
    <section class="card agent" aria-labelledby="agent-h" data-testid="agent-card">
      <h2 id="agent-h">Your agent</h2>
      {#if agents.length > 1}
        <label for="agent-select">Agent</label>
        <select id="agent-select" bind:value={selectedId} disabled={sending} data-testid="agent-select">
          {#each agents as a (a.id)}<option value={a.id}>{a.name}</option>{/each}
        </select>
      {:else}
        <p class="name" data-testid="agent-name">{agent.name}</p>
      {/if}
      {#if agent.description}<p class="muted">{agent.description}</p>{/if}
      <dl>
        <dt>Autonomy</dt>
        <dd><span class="tag" data-testid="agent-autonomy">{agent.autonomy_level}</span></dd>
        <dt>Status</dt>
        <dd><span class="tag" class:ok={agent.status === 'active'} class:warn={agent.status === 'paused'}>{agent.status}</span></dd>
      </dl>

      <h3>Today's budget</h3>
      <div class="budgets" data-testid="budgets">
        {#if agent.usage}
          {@const u = agent.usage}
          <div class="budget" data-testid="budget-proposals">
            <label for="b-prop">Proposals</label>
            <progress id="b-prop" value={pct(u.proposals, agent.max_runs_per_day)} max="100" aria-label="Proposals used today"></progress>
            <span>{u.proposals} of {agent.max_runs_per_day ?? 'no limit'}</span>
          </div>
          <div class="budget" data-testid="budget-calls">
            <label for="b-calls">Tool calls</label>
            <progress id="b-calls" value={pct(u.tool_calls, agent.max_tool_calls_per_day ?? null)} max="100" aria-label="Tool calls used today"></progress>
            <span>{u.tool_calls} of {agent.max_tool_calls_per_day ?? 'no limit'}</span>
          </div>
          <p class="muted small">Resets at {formatTimestamp(u.resets_at)} (00:00 UTC).</p>
          {#if u.proposals_denied + u.tool_calls_denied > 0}
            <p class="warn-text small">Refused today for lack of budget: {u.proposals_denied + u.tool_calls_denied}.</p>
          {/if}
        {:else}
          <p class="muted small">This server does not report usage.</p>
        {/if}
      </div>

      <h3>Connection</h3>
      {#if connected && !tokenOpen}
        <p class="small" data-testid="token-state">Token stored for this tab. <button type="button" class="link" disabled={sending} onclick={() => (tokenOpen = true)}>Change</button></p>
      {:else}
        <form class="token" onsubmit={(e) => { e.preventDefault(); saveToken(); }}>
          <label for="agent-token">Agent token</label>
          <input id="agent-token" type="password" autocomplete="off" spellcheck="false" bind:value={token} disabled={sending} placeholder="contentera_agt_…" data-testid="agent-token" />
          <p class="muted small">
            An administrator mints it on the Agents page and it is shown once. It stays in this browser tab only and is sent only to <code>/mcp</code> of this server.
          </p>
          <div class="actions">
            <button type="submit" disabled={!looksLikeAgentToken(token)} data-testid="save-agent-token">Use this token</button>
            {#if isMock && demoToken}<button type="button" onclick={useDemoToken} data-testid="use-demo-token">Use the demo token</button>{/if}
          </div>
        </form>
      {/if}
      {#if model}
        <label for="model">{t('Answer with')}</label>
        <select id="model" disabled={sending} bind:value={live} onchange={resetChat}>
          <option value={false}>{demo.name}</option>
          <option value={true}>{t('Local model')} · {model}</option>
        </select>
        {#if live}<p class="small">{t('Messages and tool results go to Ollama on this server. Switching models clears this conversation.')}</p>{/if}
      {/if}
      <p class="muted small runner" data-testid="runner">Answered by: <strong>{runner.name}</strong>. {runner.description}</p>
    </section>

    <section class="card chat" aria-labelledby="chat-h">
      <div class="actions">
        <h2 id="chat-h">Ask {agent.name}</h2>
        <button type="button" disabled={sending} onclick={resetChat}>{t('New conversation')}</button>
      </div>
      <div class="log" bind:this={log} role="log" aria-live="polite" aria-label="Conversation" data-testid="log">
        {#if entries.length === 0}
          <p class="muted">Nothing yet. Describe what you want, for example:</p>
          <ul class="examples">
            {#each EXAMPLES as ex (ex)}
              <li><button type="button" class="link" onclick={() => (message = ex)}>{ex}</button></li>
            {/each}
          </ul>
        {/if}
        {#each entries as e (e.id)}
          {#if e.kind === 'me'}
            <div class="bubble me" data-testid="msg-me"><span class="who">You</span><p>{e.text}</p></div>
          {:else if e.kind === 'problem'}
            <div class="banner err" role="alert" data-testid="msg-problem" data-code={e.code}><p>{e.text}</p></div>
          {:else}
            {@const r = e.reply}
            <div class="bubble agent" data-testid="msg-agent">
              <span class="who">{agent.name}</span>
              <p data-testid="agent-reply">{r.text}</p>
              {#if r.actions.length}
                <details class="actions-detail">
                  <summary>What the agent did ({r.actions.length})</summary>
                  <ol>
                    {#each r.actions as a, i (i)}
                      <li class:failed={!a.ok}><code>{a.tool}</code> {a.ok ? 'worked' : 'failed'}{a.summary ? `: ${a.summary}` : ''}</li>
                    {/each}
                  </ol>
                </details>
              {/if}
              {#if r.changeSet}
                {@const cs = sets[r.changeSet.id]}
                <div class="proposal" data-testid="proposal">
                  {#if !cs}
                    <p class="muted">Loading the change set…</p>
                  {:else if 'failed' in cs}
                    <p class="warn-text">{cs.failed}</p>
                  {:else}
                    {@const set = cs.set}
                    <p class="proposal-head">
                      <strong data-testid="proposal-title">{set.title}</strong>
                      <ClassBadge cls={set.risk} />
                      <StatusTag {set} />
                    </p>
                    <a class="button primary small" href="/change-sets/{set.id}" data-testid="review-link">Review this change set</a>
                  {/if}
                </div>
              {/if}
            </div>
          {/if}
        {/each}
        {#if partial}<div class="bubble agent" data-testid="streaming">{partial}</div>{/if}
        {#if sending}<p class="muted" role="status" data-testid="working">The agent is working…</p>{/if}
      </div>

      <form class="send" onsubmit={send}>
        <label for="agent-message">Your message</label>
        <textarea id="agent-message" rows="3" bind:value={message} placeholder="Add a text field called subtitle to articles" disabled={sending} data-testid="agent-message"
          onkeydown={(ev) => { if (ev.key === 'Enter' && (ev.ctrlKey || ev.metaKey)) void send(ev); }}></textarea>
        <div class="actions">
          <button type="submit" class="primary" disabled={sending || !message.trim() || agent.status !== 'active'} data-testid="send">{sending ? 'Sending…' : 'Send'}</button>
          {#if sending}<button type="button" onclick={() => active?.abort()}>{t('Stop')}</button>{/if}
          <span class="muted small">Ctrl+Enter sends.</span>
          {#if agent.status !== 'active'}<span class="warn-text small">This agent is paused.</span>{/if}
          {#if !connected}<span class="muted small">Add the agent token first.</span>{/if}
        </div>
      </form>
    </section>
  </div>
{/if}

<style>
  .lead {
    margin-top: 0;
    max-width: 52rem;
  }
  .layout {
    display: grid;
    grid-template-columns: minmax(16rem, 22rem) minmax(0, 1fr);
    gap: var(--space-4);
    align-items: start;
  }
  @media (max-width: 52rem) {
    .layout {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  h2 {
    margin: 0 0 var(--space-3);
    font-size: var(--text-lg);
  }
  h3 {
    margin: var(--space-4) 0 var(--space-2);
    font-size: var(--text-md);
  }
  .name {
    font-weight: 700;
    margin: 0;
  }
  dl {
    display: grid;
    grid-template-columns: auto 1fr;
    gap: var(--space-1) var(--space-3);
    margin: var(--space-3) 0 0;
  }
  dd {
    margin: 0;
  }
  .budget {
    display: grid;
    grid-template-columns: 6rem 1fr auto;
    gap: var(--space-2);
    align-items: center;
    margin-bottom: var(--space-2);
  }
  progress {
    width: 100%;
  }
  .small {
    font-size: var(--text-sm);
  }
  .warn-text {
    color: var(--warn-fg);
  }
  .token {
    display: grid;
    gap: var(--space-2);
  }
  .token input {
    width: 100%;
  }
  .runner {
    margin-top: var(--space-4);
  }
  .log {
    display: grid;
    gap: var(--space-3);
    max-height: 32rem;
    overflow-y: auto;
    padding: var(--space-2);
    border: 1px solid var(--border);
    border-radius: var(--radius-2);
    background: var(--surface-2);
    min-height: 8rem;
    align-content: start;
  }
  .examples {
    margin: 0;
    padding-left: var(--space-5);
  }
  .bubble {
    padding: var(--space-3);
    border-radius: var(--radius-2);
    background: var(--surface);
    border: 1px solid var(--border);
    max-width: 100%;
  }
  .bubble.me {
    justify-self: end;
    background: var(--info-bg);
    color: var(--info-fg);
    border-color: transparent;
  }
  .bubble p {
    margin: var(--space-1) 0 0;
    overflow-wrap: anywhere;
  }
  .who {
    font-size: var(--text-sm);
    font-weight: 700;
  }
  .actions-detail {
    margin-top: var(--space-2);
    font-size: var(--text-sm);
  }
  .actions-detail .failed {
    color: var(--danger-fg);
  }
  .proposal {
    margin-top: var(--space-3);
    padding: var(--space-3);
    border: 1px solid var(--border);
    border-left: 4px solid var(--accent);
    border-radius: var(--radius-2);
    background: var(--surface-2);
  }
  .proposal-head {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    align-items: center;
    margin: 0 0 var(--space-2);
  }
  .send {
    display: grid;
    gap: var(--space-2);
    margin-top: var(--space-3);
  }
  .send textarea {
    width: 100%;
  }
  .actions {
    display: flex;
    gap: var(--space-3);
    align-items: center;
    flex-wrap: wrap;
  }
.chat .send {background:#06080d;padding:22px;border-radius:22px;color:white}
.chat .send label {color:white}
.chat .send .muted {color:#ccc}
.chat .send textarea {border-radius:20px;padding:14px;color:var(--text);background:var(--surface)}
.layout section.card{border-color:var(--border-soft);border-radius:20px}
</style>
