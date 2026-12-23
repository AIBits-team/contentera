<script lang="ts">
  import { page } from '$app/state';
  import { followReviews } from '#lib/api/events.ts';
  import { takeHandoff } from '#lib/agent/handoff.ts';
  import { getConversation, newConversationId, saveConversation, type StoredEntry } from '#lib/agent/history.ts';
  import { auth } from '#lib/stores/auth.svelte.ts';
  import PageHeader from '#lib/components/kit/PageHeader.svelte';
  import Alert from '#lib/components/kit/Alert.svelte';
  import Button from '#lib/components/kit/Button.svelte';
  import EmptyState from '#lib/components/kit/EmptyState.svelte';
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
        entries.push({ id: nextId++, kind: 'problem', text: 'Stopped. Check Reviews for any proposal already sent.' });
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

  const budgetClass = 'mb-2 grid grid-cols-[6rem_1fr_auto] items-center gap-2';
  const bubbleClass = 'max-w-full rounded-md border border-line bg-panel p-3';
</script>

<svelte:head>
  <title>Assistant · Contentera admin</title>
</svelte:head>

<PageHeader title="Assistant" />
<p class="mt-0 max-w-208 text-muted">
  {t('Ask an agent about your content or propose a change. Its permissions and autonomy determine whether a proposal needs review or takes effect immediately.')}
</p>

{#if loadError}
  <Alert tone="danger" testid="agents-error">
    <p>Cannot load your agents: {loadError}</p>
    <button type="button" onclick={() => loadAgents()}>Try again</button>
  </Alert>
{:else if loading}
  <p class="text-muted" role="status">Loading your agents…</p>
{:else if agents.length === 0}
  <div class="card">
    <EmptyState
      title="You have no agents yet"
      description={auth.isAdmin
        ? 'The assistant works through an agent. Create one, then issue its token.'
        : 'The assistant works through an agent. Ask an administrator to create one for you and give you its token.'}
      testid="no-agents"
    >
      {#snippet action()}{#if auth.isAdmin}<Button href="/agents" variant="primary">Create an agent</Button>{/if}{/snippet}
    </EmptyState>
  </div>
{:else if agent}
  <div class="grid grid-cols-[minmax(16rem,22rem)_minmax(0,1fr)] items-start gap-5 max-[832px]:grid-cols-1">
    <section class="card agent" aria-labelledby="agent-h" data-testid="agent-card">
      <h2 class="mx-0 mt-0 mb-3 text-lg" id="agent-h">Your agent</h2>
      {#if agents.length > 1}
        <label for="agent-select">Agent</label>
        <select id="agent-select" bind:value={selectedId} disabled={sending} data-testid="agent-select">
          {#each agents as a (a.id)}<option value={a.id}>{a.name}</option>{/each}
        </select>
      {:else}
        <p class="m-0 font-semibold" data-testid="agent-name">{agent.name}</p>
      {/if}
      {#if agent.description}<p class="text-muted">{agent.description}</p>{/if}
      <dl class="mx-0 mt-3 mb-0 grid grid-cols-[auto_1fr] gap-x-3 gap-y-1">
        <dt>Autonomy</dt>
        <dd class="m-0"><span class="tag" data-testid="agent-autonomy">{agent.autonomy_level}</span></dd>
        <dt>Status</dt>
        <dd class="m-0"><span class="tag" class:ok={agent.status === 'active'} class:warn={agent.status === 'paused'}>{agent.status}</span></dd>
      </dl>

      <h3 class="mx-0 mt-4 mb-2 text-md">Today's budget</h3>
      <div class="budgets" data-testid="budgets">
        {#if agent.usage}
          {@const u = agent.usage}
          <div class={budgetClass} data-testid="budget-proposals">
            <label for="b-prop">Proposals</label>
            <progress class="w-full" id="b-prop" value={pct(u.proposals, agent.max_runs_per_day)} max="100" aria-label="Proposals used today"></progress>
            <span>{u.proposals} of {agent.max_runs_per_day ?? 'no limit'}</span>
          </div>
          <div class={budgetClass} data-testid="budget-calls">
            <label for="b-calls">Tool calls</label>
            <progress class="w-full" id="b-calls" value={pct(u.tool_calls, agent.max_tool_calls_per_day ?? null)} max="100" aria-label="Tool calls used today"></progress>
            <span>{u.tool_calls} of {agent.max_tool_calls_per_day ?? 'no limit'}</span>
          </div>
          <p class="text-sm text-muted">Resets at {formatTimestamp(u.resets_at)} (00:00 UTC).</p>
          {#if u.proposals_denied + u.tool_calls_denied > 0}
            <p class="text-sm text-warn-fg">Refused today for lack of budget: {u.proposals_denied + u.tool_calls_denied}.</p>
          {/if}
        {:else}
          <p class="text-sm text-muted">This server does not report usage.</p>
        {/if}
      </div>

      <h3 class="mx-0 mt-4 mb-2 text-md">Connection</h3>
      {#if connected && !tokenOpen}
        <p class="text-sm" data-testid="token-state">Token stored for this tab. <button type="button" class="link" disabled={sending} onclick={() => (tokenOpen = true)}>Change</button></p>
      {:else}
        <form class="grid gap-2" onsubmit={(e) => { e.preventDefault(); saveToken(); }}>
          <label for="agent-token">Agent token</label>
          <input class="w-full" id="agent-token" type="password" autocomplete="off" spellcheck="false" bind:value={token} disabled={sending} placeholder="contentera_agt_…" data-testid="agent-token" />
          <p class="text-sm text-muted">
            An administrator mints it on the Agents page and it is shown once. It stays in this browser tab only and is sent only to <code>/mcp</code> of this server.
          </p>
          <div class="actions flex flex-wrap items-center gap-3">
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
        {#if live}<p class="text-sm">{t('Messages and tool results go to Ollama on this server. Switching models clears this conversation.')}</p>{/if}
      {/if}
      <p class="mt-4 text-sm text-muted" data-testid="runner">Answered by: <strong>{runner.name}</strong>. {runner.description}</p>
    </section>

    <section class="card" aria-labelledby="chat-h">
      <div class="actions flex flex-wrap items-center gap-3">
        <h2 class="mx-0 mt-0 mb-3 text-lg" id="chat-h">Ask {agent.name}</h2>
        <button type="button" disabled={sending} onclick={resetChat}>{t('New conversation')}</button>
      </div>
      <div class="grid max-h-128 min-h-32 content-start gap-3 overflow-y-auto rounded-md border border-line bg-page p-2" bind:this={log} role="log" aria-live="polite" aria-label="Conversation" data-testid="log">
        {#if entries.length === 0}
          <p class="text-muted">Nothing yet. Describe what you want, for example:</p>
          <ul class="m-0 pl-6">
            {#each EXAMPLES as ex (ex)}
              <li><button type="button" class="link" onclick={() => (message = ex)}>{ex}</button></li>
            {/each}
          </ul>
        {/if}
        {#each entries as e (e.id)}
          {#if e.kind === 'me'}
            <div class="max-w-full justify-self-end rounded-md border border-transparent bg-info-bg p-3 text-info-fg" data-testid="msg-me"><span class="text-sm font-semibold">You</span><p class="mx-0 mt-1 mb-0 wrap-anywhere">{e.text}</p></div>
          {:else if e.kind === 'problem'}
            <div class="banner err" role="alert" data-testid="msg-problem" data-code={e.code}><p>{e.text}</p></div>
          {:else}
            {@const r = e.reply}
            <div class={['agent', bubbleClass]} data-testid="msg-agent">
              <span class="text-sm font-semibold">{agent.name}</span>
              <p class="mx-0 mt-1 mb-0 wrap-anywhere" data-testid="agent-reply">{r.text}</p>
              {#if r.actions.length}
                <details class="actions-detail mt-2 text-sm">
                  <summary>What the agent did ({r.actions.length})</summary>
                  <ol>
                    {#each r.actions as a, i (i)}
                      <li class="[&.failed]:text-danger-fg" class:failed={!a.ok}><code>{a.tool}</code> {a.ok ? 'worked' : 'failed'}{a.summary ? `: ${a.summary}` : ''}</li>
                    {/each}
                  </ol>
                </details>
              {/if}
              {#if r.changeSet}
                {@const cs = sets[r.changeSet.id]}
                <div class="mt-3 rounded-md border border-line-soft bg-page p-3" data-testid="proposal">
                  {#if !cs}
                    <p class="mx-0 mt-1 mb-0 wrap-anywhere text-muted">Loading the change set…</p>
                  {:else if 'failed' in cs}
                    <p class="mx-0 mt-1 mb-0 wrap-anywhere text-warn-fg">{cs.failed}</p>
                  {:else}
                    {@const set = cs.set}
                    <p class="mx-0 mt-1 mb-0 flex flex-wrap items-center gap-2 wrap-anywhere">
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
        {#if partial}<div class={['agent', bubbleClass]} data-testid="streaming">{partial}</div>{/if}
        {#if sending}<p class="text-muted" role="status" data-testid="working">The agent is working…</p>{/if}
      </div>

      <form class="mt-3 grid gap-2 rounded-lg bg-ink p-6 text-ink-text" onsubmit={send}>
        <label class="text-ink-text" for="agent-message">Your message</label>
        <textarea class="w-full border-transparent bg-panel text-fg" id="agent-message" rows="3" bind:value={message} placeholder="Add a text field called subtitle to articles" disabled={sending} data-testid="agent-message"
          onkeydown={(ev) => { if (ev.key === 'Enter' && (ev.ctrlKey || ev.metaKey)) void send(ev); }}></textarea>
        <div class="actions flex flex-wrap items-center gap-3">
          <button type="submit" class="primary" disabled={sending || !message.trim() || agent.status !== 'active'} data-testid="send">{sending ? 'Sending…' : 'Send'}</button>
          {#if sending}<button type="button" onclick={() => active?.abort()}>{t('Stop')}</button>{/if}
          <span class="text-sm text-ink-muted">Ctrl+Enter sends.</span>
          {#if agent.status !== 'active'}<span class="text-sm text-warn-fg">This agent is paused.</span>{/if}
          {#if !connected}<span class="text-sm text-ink-muted">Add the agent token first.</span>{/if}
        </div>
      </form>
    </section>
  </div>
{/if}
