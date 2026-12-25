<script lang="ts">
  import { page } from '$app/state';
  import { onMount, tick, untrack } from 'svelte';
  import { followReviews } from '#lib/api/events.ts';
  import { ApiError, api, describeError, isMock, mcpEndpoint, mockAgentToken, mockAssistant, type Agent, type ChangeSet } from '#lib/api/index.ts';
  import { Chat, type WatchedSet } from '#lib/agent/chat.svelte.ts';
  import { loadAgentToken, looksLikeAgentToken, saveAgentToken } from '#lib/agent/connection.ts';
  import { CHAT_TOOLS, reactionName } from '#lib/agent/dialogue.ts';
  import { textTokens } from '#lib/agent/estimate.ts';
  import { takeHandoff } from '#lib/agent/handoff.ts';
  import { getConversation, newConversationId, saveConversation } from '#lib/agent/history.ts';
  import { serverModel } from '#lib/agent/local.ts';
  import { McpClient, McpError } from '#lib/agent/mcp.ts';
  import { PLAN_USAGE } from '#lib/ai-models.ts';
  import { costText, count, loadModels, money, parseModels, requestCost, roughly, usable, type ModelOption } from '#lib/agent/models.ts';
  import { AGENT_SYSTEM_PROMPT, getRunner, McpHttpRunner, type ModelAdapter } from '#lib/agent/runner.ts';
  import { serviceAvailable, ServiceRunner } from '#lib/agent/service.ts';
  import ConfirmDialog from '#lib/components/ConfirmDialog.svelte';
  import Icon from '#lib/components/Icon.svelte';
  import LivingLogo from '#lib/components/assistant/LivingLogo.svelte';
  import PlanCard from '#lib/components/assistant/PlanCard.svelte';
  import ProposalCard from '#lib/components/assistant/ProposalCard.svelte';
  import Questions from '#lib/components/assistant/Questions.svelte';
  import Reactions from '#lib/components/assistant/Reactions.svelte';
  import Alert from '#lib/components/kit/Alert.svelte';
  import Button from '#lib/components/kit/Button.svelte';
  import Dialog from '#lib/components/kit/Dialog.svelte';
  import EmptyState from '#lib/components/kit/EmptyState.svelte';
  import PageHeader from '#lib/components/kit/PageHeader.svelte';
  import { formatTimestamp } from '#lib/datetime.ts';
  import { t } from '#lib/overview.ts';
  import { auth } from '#lib/stores/auth.svelte.ts';

  /** Answers when no AI model is connected. */
  const demo = getRunner();
  const live = new McpHttpRunner({ model: serverModel() });
  /** Stands for the agent service among the models: it brings a model of its own. */
  const SERVICE = 'contentera-agent';
  let mockService: typeof mcpEndpoint.fetch;
  let mockModelFor: ((option: ModelOption) => ModelAdapter) | null = null;
  const adapter = (option: ModelOption) => mockModelFor?.(option) ?? serverModel(option.id);

  const EXAMPLES = ['I want to show our workshops on the website', 'Add a text field called subtitle to articles', 'Add a new field to articles'];
  /** The instructions and tools every request carries: the chat's own, and about as much again for the CMS. */
  const BASE_TOKENS = textTokens(AGENT_SYSTEM_PROMPT + JSON.stringify(CHAT_TOOLS)) + 1700;

  let agents = $state<Agent[]>([]);
  let loading = $state(true);
  let loadError = $state<string | null>(null);
  let selectedId = $state('');
  let token = $state('');
  let tokenOpen = $state(false);
  let detailsOpen = $state(false);
  let message = $state('');
  let models = $state<ModelOption[]>([]);
  let modelsKnown = $state(false);
  let modelId = $state('');
  /** An administrator connected the agent service. */
  let service = $state(false);
  /** Live copies of the change sets the agent proposed, by id. */
  let sets = $state<Record<string, WatchedSet>>({});
  let approving = $state('');
  let approveError = $state<{ id: string; text: string } | null>(null);
  /** The person is writing what should be different about a change that waits for them. */
  let changing = $state(false);
  let undoOpen = $state(false);
  let undoing = $state(false);
  let undoError = $state('');
  /** The conversation this screen is holding; saved in this browser so Home can list and reopen it. */
  let conversationId = newConversationId();
  /** The prompt Home handed over. It stays in the box until it is sent, so adding the token does not lose it. */
  let pendingPrompt = '';
  let log = $state<HTMLElement>();
  let box = $state<HTMLTextAreaElement>();
  let demoToken = $state<string | null>(null);

  const server = mcpEndpoint.url.replace(/\/mcp$/, '');
  const chat = new Chat({
    watch,
    report(tokens) {
      // The agent's own daily token budget is counted by the server; a lost report never stops the work.
      // The agent service, which has no model here, counts its own.
      if (isMock || tokens <= 0 || !chat.model) return;
      void fetch(`${server}/agents/me/usage`, {
        method: 'POST',
        headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${token.trim()}` },
        body: JSON.stringify({ tokens })
      }).catch(() => {});
    },
    added: record,
    moved: (follow) => void scroll(follow)
  });

  const agent = $derived(agents.find((a) => a.id === selectedId) ?? null);
  const connected = $derived(looksLikeAgentToken(token));
  const model = $derived(models.find((m) => m.id === modelId) ?? null);
  const runner = $derived(model ? live : demo);
  const withService = $derived(service && modelId === SERVICE);
  /** The service and the models do not know what was said to the other, so a conversation stays with one of them. */
  const begun = $derived(chat.entries.length > 0);
  const plan = $derived(chat.plan);
  const progress = $derived(plan?.started ? plan.at / plan.steps.length : 0);
  const name = $derived(auth.user?.email.split('@')[0] ?? '');
  const greeting = $derived.by(() => {
    const hour = new Date().getHours();
    return hour < 12 ? t('Good morning') : hour < 18 ? t('Good afternoon') : t('Good evening');
  });

  /** One line on what happens now, beside the logo. */
  const status = $derived.by(() => {
    switch (chat.phase) {
      case 'thinking': return t('Thinking…');
      case 'questions': return t('I need a little more from you.');
      case 'plan': return t('Nothing changes until you press Start.');
      case 'working': return plan && plan.at < plan.steps.length ? `${plan.steps[plan.at].title}…` : t('Finishing…');
      case 'approval': return t('The change is ready for you to look at. I continue as soon as you decide.');
      case 'paused': return chat.paused === 'limit' ? t('This takes more than I expected, so I stopped to ask you.') : t('No problem, I stopped.');
      default: return '';
    }
  });
  /** While the assistant waits with questions or a plan, its last message carries the logo and says why. */
  const speaking = $derived.by(() => {
    if (chat.phase !== 'questions' && chat.phase !== 'plan') return null;
    const last = chat.entries.findLast((e) => e.kind === 'agent' || e.kind === 'me' || e.kind === 'answers');
    return last?.kind === 'agent' ? last : null;
  });
  const hint = $derived(
    changing ? t('What should be different?')
      : chat.phase === 'questions' ? t('Or answer in your own words')
      : chat.phase === 'plan' ? t('What should be different about the plan?')
      : chat.entries.length ? t('Ask or change something') : t('What do you want to do?')
  );
  /** Writing is possible while the assistant waits for the person, not while it works. */
  const writable = $derived(['idle', 'questions', 'plan'].includes(chat.phase) || (chat.phase === 'approval' && changing));
  const spentText = $derived(`${count(chat.run.tokens)} ${t('tokens')}${chat.model ? `, ${costText(chat.model, chat.run.cost).toLowerCase()}` : ''}`);
  const estimateText = $derived.by(() => {
    if (!model) return '';
    const input = (chat.context || BASE_TOKENS) + textTokens(message);
    const cost = model.price ? requestCost(model.price, { input, cached: 0, output: 0 }) : null;
    const used = chat.total.tokens ? ` ${count(chat.total.tokens)} ${t('used so far in this conversation')}, ${costText(model, chat.total.cost).toLowerCase()}.` : '';
    return `${t('About')} ${roughly(input)} ${t('tokens to read this')}, ${costText(model, cost).toLowerCase()}.${used}`;
  });
  /** What the newest plan changed and may be taken back, newest first. */
  const undoable = $derived.by(() => {
    const since = chat.entries.findLastIndex((e) => e.kind === 'me' && !e.aside);
    return chat.entries.slice(since + 1).flatMap((e) => {
      const watched = e.kind === 'proposal' ? sets[e.changeSet] : undefined;
      return watched && 'set' in watched && watched.set.status === 'applied' && watched.set.abilities?.undo.allowed ? [watched.set] : [];
    }).reverse();
  });

  function resetChat() {
    chat.reset();
    demo.reset?.();
    live.reset();
    message = '';
    sets = {};
    changing = false;
    approveError = null;
    undoError = '';
    conversationId = newConversationId();
    pendingPrompt = '';
  }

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

  async function findModels(signal: AbortSignal) {
    try {
      const mock = await mockAssistant();
      if (mock) {
        mockModelFor = mock.mockModel;
        mockService = mock.mockService;
      }
      service = mock ? true : await serviceAvailable(signal).catch(() => false);
      if (service) modelId = SERVICE;
      const found = mock ? parseModels(mock.MOCK_MODELS) : await loadModels(signal);
      if (signal.aborted) return;
      models = found;
      modelId = (found.find((m) => m.preferred && usable(m)) ?? found.find(usable))?.id ?? (service ? SERVICE : '');
    } catch {
      /* no list: the demo agent answers, as it does without a connected model */
    } finally {
      modelsKnown = true;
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
    const discovery = new AbortController();
    void start(findModels(discovery.signal));
    void mockAgentToken().then((demo) => (demoToken = demo));
    const stop = followReviews(refreshSets);
    return () => {
      discovery.abort();
      chat.reset();
      demo.reset?.();
      stop();
    };
  });

  async function refreshSets() {
    for (const [id, s] of Object.entries(sets)) {
      if ('failed' in s || s.set.status === 'proposed') await watch(id);
    }
  }

  async function watch(id: string): Promise<ChangeSet | null> {
    try {
      const set = await api.getChangeSet(id);
      sets[id] = { set };
      if (set.status !== 'proposed' && chat.deciding === id) changing = false;
      chat.settled(set);
      return set;
    } catch (e) {
      sets[id] = { failed: e instanceof ApiError && e.status === 404 ? t('You can no longer see this change set.') : describeError(e) };
      return null;
    }
  }

  function saveToken() {
    if (!agent) return;
    const keep = pendingPrompt || message;
    resetChat();
    saveAgentToken(agent.id, token);
    tokenOpen = !looksLikeAgentToken(token);
    message = keep;
    void tick().then(() => box?.focus());
  }

  function useDemoToken() {
    if (!demoToken) return;
    token = demoToken;
    saveToken();
  }

  /** Keep the transcript in this browser: no server stores conversations. */
  function record() {
    const ownerId = auth.user?.id;
    if (!agent || !ownerId || chat.entries.length === 0) return;
    saveConversation({
      id: conversationId,
      ownerId,
      agentId: agent.id,
      title: '',
      ...(withService ? { service: true } : {}),
      updatedAt: new Date().toISOString(),
      entries: chat.stored()
    });
  }

  /** Open the conversation Home asked for, or send the prompt Home handed over. */
  async function start(found: Promise<void>) {
    await Promise.all([loadAgents(), found]);
    const asked = page.url.searchParams.get('conversation');
    const stored = asked ? getConversation(asked) : null;
    // A conversation belongs to the person who held it: never reopen someone else's.
    if (stored && stored.ownerId === auth.user?.id) {
      if (agents.some((a) => a.id === stored.agentId)) selectedId = stored.agentId;
      await tick(); // the selection effect resets the chat and loads that agent's token
      conversationId = stored.id;
      chat.reset(stored.entries);
      if (service && stored.service) modelId = SERVICE;
      else if (withService) modelId = models.find(usable)?.id ?? SERVICE;
      live.restore(stored.entries.flatMap((e): { role: 'user' | 'assistant'; text: string }[] =>
        e.kind === 'me' ? [{ role: 'user', text: e.text }] : e.kind === 'agent' ? [{ role: 'assistant', text: e.reply.text }] : []
      ));
      for (const e of stored.entries) {
        if (e.kind === 'agent' && e.reply.changeSet) void watch(e.reply.changeSet.id);
        if (e.kind === 'proposal') void watch(e.changeSet);
      }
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

  async function scroll(follow = false) {
    const { documentElement: root } = document;
    const away = root.scrollHeight - window.innerHeight - window.scrollY > 120;
    await tick();
    if (!chat.entries.length || (follow && away)) return;
    // A question or a plan can be taller than the screen: begin at its top.
    if (chat.phase === 'questions' || chat.phase === 'plan') log?.lastElementChild?.scrollIntoView({ block: 'start' });
    else window.scrollTo({ top: root.scrollHeight });
  }

  async function send(e?: Event) {
    e?.preventDefault();
    const text = message.trim();
    if (!text || !agent || !writable) return;
    if (chat.phase === 'questions') {
      message = '';
      chat.write(text);
      chat.next();
      return;
    }
    if (chat.phase === 'plan') {
      message = '';
      chat.changePlan(text);
      return;
    }
    if (chat.phase === 'approval') return askForChanges(text);
    if (!connected) {
      tokenOpen = true;
      return;
    }
    pendingPrompt = '';
    message = '';
    const id = conversationId;
    const mcp = new McpClient({ url: mcpEndpoint.url, token: token.trim(), fetch: mcpEndpoint.fetch });
    const by = withService ? new ServiceRunner({ baseUrl: server, token: token.trim(), thread: id, fetch: mockService }) : runner;
    const { reply, error } = await chat.send(text, { runner: by, mcp, model, adapter });
    // The person moved on to another conversation meanwhile.
    if (id !== conversationId) return;
    if (chat.model && model) modelId = chat.model.id;
    if (reply?.error?.code === 'agent_budget_exceeded') chat.problem(budgetText(reply.error.details), 'agent_budget_exceeded');
    if (error) {
      const refused = error instanceof McpError && (error.status === 401 || error.status === 403);
      chat.problem(error instanceof Error ? error.message : String(error), refused ? 'token' : undefined);
      if (refused) tokenOpen = true;
    }
    record();
    void loadAgents(true);
  }

  async function approve(set: ChangeSet) {
    approving = set.id;
    approveError = null;
    try {
      await api.approveChangeSet(set.id);
      changing = false;
    } catch (e) {
      approveError = { id: set.id, text: describeError(e) };
    } finally {
      // Somebody else may have decided meanwhile: show what is true now.
      await watch(set.id);
      approving = '';
      record();
    }
  }

  async function askForChanges(note: string) {
    const id = chat.deciding;
    if (!id) return;
    approveError = null;
    try {
      const set = await api.rejectChangeSet(id, note);
      message = '';
      changing = false;
      sets[id] = { set };
      chat.settled(set, note);
    } catch (e) {
      approveError = { id, text: describeError(e) };
      await watch(id);
    }
  }

  async function undoAll() {
    undoing = true;
    undoError = '';
    try {
      for (const set of undoable) {
        const { applied } = await api.undoChangeSet(set.id);
        await watch(set.id);
        if (!applied) undoError = t('The undo waits for someone who may approve it. See Reviews.');
      }
    } catch (e) {
      undoError = describeError(e);
    } finally {
      undoing = false;
      undoOpen = false;
    }
  }

  /** Begins a line about one part of a proposed website. Several parts make one note. */
  async function pickPart(part: string) {
    changing = true;
    const lines = message.trimEnd();
    if (!lines.includes(part.trimEnd())) message = (lines && `${lines}\n`) + part;
    await focusBox();
    box?.setSelectionRange(message.length, message.length);
  }

  async function focusBox() {
    await tick();
    box?.focus();
  }

  function budgetText(details: unknown): string {
    const d = typeof details === 'object' && details !== null ? (details as Record<string, unknown>) : {};
    const when = typeof d.resets_at === 'string' ? ` It resets at ${formatTimestamp(d.resets_at)}.` : '';
    return `The daily budget of this agent is used up, so nothing was sent.${when} An administrator can raise the budget.`;
  }

  const pct = (used: number, max: number | null) => (max && max > 0 ? Math.min(100, Math.round((used / max) * 100)) : 0);

  const budgetClass = 'mb-2 grid grid-cols-[6rem_1fr_auto] items-center gap-2';
</script>

<svelte:head>
  <title>Assistant · Contentera admin</title>
</svelte:head>

{#snippet proposal(id: string)}
  <ProposalCard
    watched={sets[id]}
    busy={approving === id}
    error={approveError?.id === id ? approveError.text : ''}
    onapprove={approve}
    onchange={chat.deciding === id ? () => { changing = true; void focusBox(); } : undefined}
    onpick={chat.deciding === id ? pickPart : undefined}
  />
{/snippet}

<PageHeader title="Assistant">
  {#snippet actions()}
    {#if agent}
      <button type="button" class="flex items-center gap-2" aria-haspopup="dialog" onclick={() => (detailsOpen = true)} data-testid="agent-menu"><span data-testid="agent-name">{agent.name}</span><Icon name="chevron-down" size={16} /></button>
      <button type="button" class="link" disabled={chat.entries.length === 0} onclick={() => { resetChat(); void focusBox(); }}>{t('New conversation')}</button>
    {/if}
  {/snippet}
</PageHeader>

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
  <div class="mx-auto flex min-h-[calc(100dvh-14rem)] w-full max-w-190 flex-col gap-4.5">
    {#if chat.entries.length === 0}
      <div class="flex flex-1 flex-col items-center justify-center gap-3 py-8 text-center" data-testid="chat-start">
        <LivingLogo mood="listening" size={88} />
        <h2 class="mx-0 mt-2 mb-0 text-xl">{greeting}{name ? `, ${name}` : ''}</h2>
        <p class="m-0 text-muted">{t('Tell me what you want to do. I ask first, then show you a plan.')}</p>
        <div class="flex flex-wrap justify-center gap-2 pt-2">
          {#each EXAMPLES as example (example)}
            <button type="button" onclick={() => { message = example; void focusBox(); }}>{example}</button>
          {/each}
        </div>
      </div>
    {:else}
      <div class="flex flex-1 flex-col gap-4.5 [&>*]:scroll-mt-36" role="log" bind:this={log} aria-label="Conversation" data-testid="log">
        {#each chat.entries as e, at (e.id)}
          {#if e.kind === 'me'}
            <div class="relative max-w-4/5 self-end rounded-lg bg-info-bg px-4.5 py-3 leading-snug" data-testid="msg-me">
              <span class="sr-only">You:</span>
              <p class="m-0 whitespace-pre-wrap wrap-anywhere">{e.text}</p>
              {#if e.reaction}<span class="absolute -bottom-3 -left-2 grid size-8 place-items-center rounded-pill border border-line-soft bg-panel text-control shadow-card" role="img" aria-label="{agent.name} reacted: {reactionName(e.reaction)}" data-testid="agent-reaction">{e.reaction}</span>{/if}
            </div>
          {:else if e.kind === 'problem'}
            <div class="flex items-start gap-3.5" role="alert" data-testid="msg-problem" data-code={e.code}>
              <LivingLogo mood="stuck" /><p class="mx-0 mt-1.5 mb-0 min-w-0 wrap-anywhere">{e.text}</p>
            </div>
          {:else if e.kind === 'answers'}
            <section class="card grid gap-2.5 px-6 py-4 max-sm:px-4" aria-label={t('Your answers')} data-testid="answers">
              <div class="flex items-center justify-between gap-3">
                <b class="text-md font-label">{t('Your answers')}</b>
                {#if chat.canChangeAnswers}<button type="button" class="link -mr-3" onclick={() => chat.changeAnswers()} data-testid="change-answers">{t('Change')}</button>{/if}
              </div>
              <dl class="m-0 flex flex-wrap gap-2 text-control">
                {#each e.answers as a, i (i)}<div class="rounded-md bg-page px-3 py-1.5"><dt class="text-sm text-muted">{a.question}</dt><dd class="m-0 wrap-anywhere">{a.answer || t('You decide')}</dd></div>{/each}
              </dl>
            </section>
          {:else if e.kind === 'plan'}
            {@const current = e.record === plan}
            {#if !(chat.phase === 'questions' && current)}
              <PlanCard record={e.record} {chat} {current} models={withService ? [] : models} onchange={focusBox} onundo={current && !chat.busy && undoable.length ? () => (undoOpen = true) : undefined} />
              {#if current && undoError}<p class="field-error" role="alert">{undoError}</p>{/if}
            {/if}
          {:else if e.kind === 'proposal'}
            {@render proposal(e.changeSet)}
          {:else}
            {@const r = e.reply}
            {@const next = chat.entries[at + 1]}
            {@const closing = next ? next.kind === 'me' && !next.aside : !chat.busy}
            <div class="flex items-start gap-3.5" data-testid="msg-agent">
              <LivingLogo mood={(closing && !next) || e === speaking ? chat.mood : 'rest'} />
              <div class="min-w-0 flex-1 pt-1.5">
                <span class="sr-only">{agent.name}:</span>
                <p class="m-0 whitespace-pre-wrap wrap-anywhere" data-testid="agent-reply">{r.text}</p>
                {#if r.actions.length}
                  <details class="actions-detail mt-2 text-sm">
                    <summary class="min-h-8 cursor-pointer text-muted">What the agent did ({r.actions.length})</summary>
                    <ol>
                      {#each r.actions as a, i (i)}
                        <li class={a.ok ? '' : 'text-danger-fg'}><code>{a.tool}</code> {a.ok ? 'worked' : 'failed'}{a.summary ? `: ${a.summary}` : ''}</li>
                      {/each}
                    </ol>
                  </details>
                {/if}
                {#if closing}<Reactions value={e.reaction} onpick={(emoji) => { chat.react(e, emoji); record(); }} />{/if}
              </div>
            </div>
            {#if r.changeSet && !chat.entries.some((p) => p.kind === 'proposal' && p.changeSet === r.changeSet?.id)}{@render proposal(r.changeSet.id)}{/if}
          {/if}
        {/each}

        {#if chat.busy && !speaking}
          <div class="flex items-start gap-3.5" data-testid="working">
            <LivingLogo mood={chat.mood} {progress} />
            <div class="min-w-0 pt-1.5">
              {#if chat.partial}<p class="m-0 whitespace-pre-wrap wrap-anywhere" data-testid="streaming">{chat.partial}</p>
              {:else}<p class="m-0" role="status">{status}</p>{/if}
            </div>
          </div>
        {/if}
        {#if chat.phase === 'questions'}<Questions {chat} />{/if}
        {#if chat.phase === 'paused'}
          <section class="card grid gap-3 max-sm:p-4" aria-labelledby="paused-h" data-testid="paused" data-why={chat.paused}>
            <div class="flex flex-wrap items-center gap-x-3 gap-y-2">
              <h2 class="m-0 text-card" id="paused-h">{chat.paused === 'limit' && chat.limit
                ? `Your limit of ${chat.limit.kind === 'money' ? money(chat.limit.value, chat.model?.price?.currency) : `${count(chat.limit.value)} tokens`} is reached`
                : plan?.started ? `Stopped at step ${plan.at + 1}` : t('Stopped')}</h2>
              <span class="tag warn">{t('Paused')}</span>
            </div>
            <p class="m-0 text-md text-fg-2">I used {spentText} so far. {t('Everything already done is kept.')}</p>
            <div class="flex flex-wrap gap-2">
              <button type="button" class="primary" onclick={() => chat.resume()} data-testid="resume">{chat.paused === 'limit' && chat.raised
                ? `Allow up to ${chat.raised.kind === 'money' ? money(chat.raised.value, chat.model?.price?.currency) : `${count(chat.raised.value)} tokens`}`
                : t('Continue')}</button>
              <button type="button" onclick={() => chat.finish()} data-testid="finish">{t('Finish here')}</button>
            </div>
          </section>
        {/if}
      </div>
    {/if}

    {#if tokenOpen || !connected}
      <form class="card grid gap-2 max-sm:p-4" onsubmit={(e) => { e.preventDefault(); saveToken(); }}>
        <h2 class="m-0 text-card">Connect {agent.name}</h2>
        <label for="agent-token">Agent token</label>
        <input class="w-full" id="agent-token" type="password" autocomplete="off" spellcheck="false" bind:value={token} disabled={chat.busy} placeholder="contentera_agt_…" data-testid="agent-token" />
        <p class="m-0 text-sm text-muted">
          An administrator mints it on the Agents page and it is shown once. It stays in this browser tab only and is sent only to this server, to act as the agent.
        </p>
        <div class="actions">
          <button type="submit" class="primary" disabled={!looksLikeAgentToken(token)} data-testid="save-agent-token">Use this token</button>
          {#if isMock && demoToken}<button type="button" onclick={useDemoToken} data-testid="use-demo-token">Use the demo token</button>{/if}
        </div>
      </form>
    {/if}

    <div class="sticky bottom-0 z-1 -mx-2 -mb-12 bg-page px-2 pt-1 pb-4">
      <form class="rounded-xl border border-line bg-panel shadow-card focus-within:border-link" onsubmit={send}>
        {#if writable}
          <div class="flex items-end gap-2.5 pt-2 pr-2 pl-4.5">
            <label class="sr-only" for="agent-message">Your message</label>
            <textarea class="field-sizing-content max-h-48 flex-1 resize-none border-0 bg-transparent px-0 py-2.5 outline-none" id="agent-message" rows="1" bind:this={box} bind:value={message} placeholder={hint} data-testid="agent-message"
              onkeydown={(ev) => { if (ev.key === 'Enter' && !ev.shiftKey && !ev.isComposing) void send(ev); }}></textarea>
            <button type="submit" class="primary grid size-11 flex-none place-items-center p-0" aria-label={t('Send')} disabled={!message.trim() || agent.status !== 'active'} data-testid="send"><Icon name="chevron-up" /></button>
          </div>
          <div class="flex flex-wrap items-center gap-x-2 px-4.5 pb-2 text-sm text-muted">
            {#if chat.phase === 'idle' && (models.length || service)}
              <label class="sr-only" for="model">{t('Answer with')}</label>
              <select class="max-w-full border-0 bg-transparent py-0 pr-1 pl-0 text-sm font-medium text-fg" id="model" bind:value={modelId}>
                {#each models as m (m.id)}<option value={m.id} disabled={!usable(m) || (begun && withService)}>{m.name}{models.some((o) => o !== m && o.name === m.name) ? ` (${m.via})` : ''}</option>{/each}
                {#if service}<option value={SERVICE} disabled={begun && !withService}>{t('Contentera agent')}</option>{/if}
              </select>
              <span data-testid="composer-estimate">{withService && chat.total.tokens ? `${count(chat.total.tokens)} ${t('tokens')} ${t('used so far in this conversation')}` : estimateText}</span>
              {#if chat.model?.billing === 'plan'}<span>{t('Using ChatGPT plan')}. <a href={PLAN_USAGE} target="_blank" rel="noopener noreferrer">{t('Manage usage')}</a></span>{/if}
            {:else if chat.phase === 'idle' && modelsKnown}
              <p class="my-2" data-testid="no-model">{t('No AI model is connected, so a scripted demo answers.')}{#if auth.isAdmin}<a class="ml-1" href="/developer/ai-models">{t('Connect one')}</a>{/if}</p>
            {:else}
              <p class="my-2">{spentText}</p>
            {/if}
            {#if agent.status !== 'active'}<span class="text-warn-fg">This agent is paused.</span>{/if}
          </div>
        {:else}
          <div class="flex min-h-15 items-center gap-3.5 px-4.5 py-2" data-testid="run-strip">
            <div class="min-w-0 flex-1">
              <div class="flex flex-wrap justify-between gap-x-3 text-control">
                <b class="font-label">{plan?.started ? `Step ${Math.min(plan.at + 1, plan.steps.length)} of ${plan.steps.length}` : t('Thinking')}</b>
                <span class="text-muted tabular-nums" data-testid="spent">{spentText}</span>
              </div>
              {#if plan?.started}
                <div class="mt-2 h-1 rounded-xs bg-line-soft" role="progressbar" aria-label="Plan progress" aria-valuenow={Math.round(progress * 100)} aria-valuemin="0" aria-valuemax="100">
                  <div class="h-1 rounded-xs bg-accent transition-[width] duration-500" style:width="{progress * 100}%"></div>
                </div>
              {/if}
            </div>
            {#if chat.phase === 'thinking' || chat.phase === 'working'}<button type="button" class="-mr-2.5" onclick={() => chat.stop()} data-testid="stop">{t('Stop')}</button>{/if}
          </div>
        {/if}
      </form>
    </div>
  </div>

  <Dialog open={detailsOpen} title="Your agent" onclose={() => (detailsOpen = false)}>
    <div data-testid="agent-card">
      {#if agents.length > 1}
        <label for="agent-select">Agent</label>
        <select class="mb-3 w-full" id="agent-select" bind:value={selectedId} disabled={chat.busy} data-testid="agent-select">
          {#each agents as a (a.id)}<option value={a.id}>{a.name}</option>{/each}
        </select>
      {/if}
      {#if agent.description}<p class="text-muted">{agent.description}</p>{/if}
      <dl class="m-0 grid grid-cols-[auto_1fr] gap-x-3 gap-y-1">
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
        <p class="text-sm" data-testid="token-state">Token stored for this tab. <button type="button" class="link" disabled={chat.busy} onclick={() => { tokenOpen = true; detailsOpen = false; }}>Change</button></p>
      {:else}
        <p class="text-sm text-muted">Add the agent token in the conversation.</p>
      {/if}
      <p class="mt-4 text-sm text-muted" data-testid="runner">Answered by: <strong>{model?.name ?? runner.name}</strong>. {model ? t('Your messages and what the agent reads go to this model.') : runner.description}</p>
    </div>
  </Dialog>

  <ConfirmDialog open={undoOpen} title={t('Undo all changes?')} confirmLabel={t('Undo all changes')} danger busy={undoing} onconfirm={undoAll} oncancel={() => (undoOpen = false)}>
    <p>{t('This takes back what the assistant changed with this plan:')}</p>
    <ul>{#each undoable as set (set.id)}<li>{set.title}</li>{/each}</ul>
  </ConfirmDialog>
{/if}
