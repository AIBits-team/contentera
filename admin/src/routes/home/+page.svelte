<script lang="ts">
  import WeeklyPosts from '#lib/components/WeeklyPosts.svelte';
  import { omni, listChannels, type ClickReport, type Status, type Post, type Channel } from '#lib/omni.ts';
  let clicks = $state<ClickReport>();
  let posts = $state<Post[] | null>(null),
    destinations = $state<Channel[]>([]);
  onMount(() => {
    void (async () => {
      try {
        const { access } = await omni<Status>('status');
        if (!access.posts) return;
        posts = await omni<Post[]>('posts', 'GET', undefined, { limit: '20', offset: '0' });
        if (access.channels) {
          [destinations, clicks] = await Promise.all([listChannels(), omni<ClickReport>('clicks')]);
        }
      } catch {
        /* Publishing is optional. */
      }
    })();
  });
  const ranked = $derived(
    (clicks?.report.channels ?? []).slice(0, 5).map((c) => ({
      id: c.id,
      name: destinations.find((d) => d.id === c.id)?.name ?? 'Unavailable channel',
      total: c.clicks
    }))
  );
  import Orbit from '#lib/components/Orbit.svelte';
  import { goto } from '$app/navigation';
  import { onMount } from 'svelte';
  import Alert from '#lib/components/kit/Alert.svelte';
  import Button from '#lib/components/kit/Button.svelte';
  import EmptyState from '#lib/components/kit/EmptyState.svelte';
  import ClassBadge from '#lib/components/ClassBadge.svelte';
  import { api, describeError, type ChangeSet } from '#lib/api/index.ts';
  import { followReviews } from '#lib/api/events.ts';
  import { authorLabel } from '#lib/changesets/summary.ts';
  import { formatTimestamp } from '#lib/datetime.ts';
  import { saveHandoff } from '#lib/agent/handoff.ts';
  import { loadConversations, type Conversation } from '#lib/agent/history.ts';
  import { t } from '#lib/overview.ts';
  import { auth } from '#lib/stores/auth.svelte.ts';

  /** Starting points a person can pick instead of typing; each is something the agent that ships with the admin can do. */
  const SUGGESTIONS = [
    t('Add a text field called subtitle to articles'),
    t('Add a yes/no field called featured to articles')
  ];

  let prompt = $state('');
  let needs = $state<ChangeSet[]>([]);
  let loadingNeeds = $state(true);
  let needsError = $state<string | null>(null);
  let recent = $state<Conversation[]>([]);

  const name = $derived(auth.user?.first_name?.trim() || auth.user?.email?.split('@')[0] || t('there'));
  const greeting = $derived.by(() => {
    const hour = new Date().getHours();
    return hour < 12 ? t('Good morning') : hour < 18 ? t('Good afternoon') : t('Good evening');
  });

  /** Hand the prompt to the Assistant, which sends it as a new conversation. */
  function ask(text: string) {
    const value = text.trim();
    if (!value) return;
    saveHandoff(value);
    void goto('/agent');
  }

  async function loadNeeds(quiet = false) {
    if (!quiet) loadingNeeds = true;
    try {
      const proposed = await api.listChangeSets({ status: 'proposed', limit: 20 });
      // Only what this person may approve: a set proposed by their own agent waits for someone else.
      needs = proposed.filter((set) => set.abilities?.approve.allowed === true);
      needsError = null;
    } catch (e) {
      needsError = describeError(e);
    } finally {
      loadingNeeds = false;
    }
  }

  onMount(() => {
    // Only this person's conversations: a shared browser profile must not show someone else's.
    recent = auth.user?.id ? loadConversations(auth.user.id).slice(0, 5) : [];
    void loadNeeds();
    return followReviews(() => loadNeeds(true));
  });
</script>

<svelte:head>
  <title>Home · Contentera admin</title>
</svelte:head>

<section class="hero" aria-labelledby="home-h">
  <div class="orbit"><Orbit /></div>
  <h1 id="home-h" data-testid="home-greeting">
    {greeting}, {name}. <span>{t('What should we do today?')}</span>
  </h1>
  <form
    class="ask"
    onsubmit={(e) => {
      e.preventDefault();
      ask(prompt);
    }}
  >
    <label for="home-ask">{t('Ask the assistant')}</label>
    <textarea
      id="home-ask"
      rows="1"
      bind:value={prompt}
      placeholder={t('Ask the assistant…')}
      data-testid="home-ask"
      onkeydown={(e) => {
        if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) ask(prompt);
      }}></textarea>
    <div class="ask-row">
      <span class="muted small">{t('Every change comes back as a proposal for you to review.')}</span>
      <Button variant="primary" type="submit" disabled={!prompt.trim()} data-testid="home-send">
        {t('Ask')}
      </Button>
    </div>
  </form>
  <ul class="chips" aria-label={t('Suggestions')} data-testid="home-suggestions">
    {#each SUGGESTIONS as suggestion (suggestion)}
      <li><button type="button" class="chip" onclick={() => ask(suggestion)}>{suggestion}</button></li>
    {/each}
  </ul>
</section>

<div class="columns">
  <section class="card" aria-labelledby="needs-h">
    <div class="head">
      <h2 id="needs-h">{t('Needs your review')}</h2>
      {#if needs.length}
        <Button href="/change-sets" variant="link" size="sm" data-testid="needs-all">
          {t('Review')}
          {needs.length}
          {needs.length === 1 ? t('change set') : t('change sets')}
        </Button>
      {/if}
    </div>
    {#if needsError}
      <Alert tone="danger" testid="needs-error">
        <p>{t('Cannot load what needs you:')} {needsError}</p>
        <button type="button" onclick={() => loadNeeds()}>{t('Try again')}</button>
      </Alert>
    {:else if loadingNeeds}
      <p class="muted" role="status">{t('Loading…')}</p>
    {:else if needs.length === 0}
      <EmptyState
        title={t('Nothing needs you')}
        description={t('When an agent or a person proposes a change you may approve, it appears here.')}
        testid="needs-empty"
      />
    {:else}
      <ul class="rows" data-testid="needs-list">
        {#each needs as set (set.id)}
          <li>
            <a href="/change-sets/{set.id}" data-testid="needs-item"><strong>{set.title}</strong></a>
            <span class="muted small">{authorLabel(set)} · {formatTimestamp(set.created_at)}</span>
            <ClassBadge cls={set.risk} />
          </li>
        {/each}
      </ul>
    {/if}
  </section>

  {#if posts}<WeeklyPosts {posts} />{/if}
  <section class="card" aria-labelledby="recent-h">
    <div class="head">
      <h2 id="recent-h">{t('Recent conversations')}</h2>
    </div>
    {#if recent.length === 0}
      <EmptyState
        title={t('No conversations yet')}
        description={t('Ask something above and it shows up here, so you can pick it up again.')}
        testid="recent-empty"
      />
    {:else}
      <ul class="rows" data-testid="recent-list">
        {#each recent as conversation (conversation.id)}
          <li>
            <a href="/agent?conversation={conversation.id}" data-testid="recent-item">
              <strong>{conversation.title}</strong>
            </a>
            <span class="muted small">{formatTimestamp(conversation.updatedAt)}</span>
          </li>
        {/each}
      </ul>
    {/if}
    <Button href="/agent" data-testid="open-assistant">{t('Open the assistant')}</Button>
  </section>
  {#if posts}<section class="card rank">
      <h2>Top channels by clicks</h2>
      {#each ranked as c (c.id)}<p>{c.name}<b>{c.total}</b></p>{:else}<p class="muted">
          No tracked deliveries to show.
        </p>{/each}
      <a href="/omni?view=analytics">Open analytics</a>
    </section>{/if}
</div>

<style>
  .hero {
    display: flex;
    flex-direction: column;
    align-items: center;
    gap: var(--space-4);
    margin-bottom: var(--space-5);
  }
  h1 {
    margin: 0;
    text-align: center;
    font-size: var(--text-2xl, 1.75rem);
  }
  h2 {
    margin: 0;
    font-size: var(--text-lg);
  }
  .ask {
    display: grid;
    gap: var(--space-2);
    width: 100%;
    max-width: 54rem;
    padding: var(--space-4);
    background: var(--surface);
    border: 1px solid var(--border);
    border-radius: var(--radius-card);
  }
  .ask textarea {
    width: 100%;
    resize: vertical;
  }
  .ask-row {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    justify-content: center;
    gap: var(--space-2);
    margin: 0;
    padding: 0;
    list-style: none;
    max-width: 54rem;
  }
  .chip {
    border-radius: 999px;
  }
  .columns {
    display: grid;
    grid-template-columns: minmax(0, 3fr) minmax(0, 2fr);
    gap: var(--space-4);
    align-items: start;
  }
  @media (max-width: 60rem) {
    .columns {
      grid-template-columns: minmax(0, 1fr);
    }
  }
  .card {
    display: grid;
    gap: var(--space-3);
  }
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: baseline;
    justify-content: space-between;
    gap: var(--space-2);
  }
  .rows {
    display: grid;
    gap: var(--space-3);
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .rows li {
    display: grid;
    gap: var(--space-1);
    justify-items: start;
  }
  .small {
    font-size: var(--text-sm);
  }
  .orbit {
    display: none;
  }
  .hero {
    background: linear-gradient(115deg, var(--surface) 50%, var(--selected));
    border: 1px solid var(--border-soft);
    border-radius: var(--radius-card);
    isolation: isolate;
    overflow: hidden;
    position: relative;
    padding: clamp(16px, 3vw, 40px);
  }
  .ask {
    box-shadow: var(--shadow);
  }
  .ask textarea {
    background: transparent;
    border: 0;
  }
  @media (min-width: 1100px) {
    .hero {
      padding-right: 32%;
      align-items: flex-start;
    }
    .hero h1 {
      text-align: left;
      font-size: clamp(28px, 2.7vw, 40px);
      line-height: 1.1;
    }
    .chips {
      justify-content: start;
    }
    .orbit {
      position: absolute;
      display: block;
      top: 0;
      bottom: 0;
      right: 0;
      width: 30%;
      z-index: -1;
    }
  }
  .hero {
    background: #030405;
    color: white;
    border-radius: 28px;
    align-items: flex-start;
    gap: 20px;
  }
  .hero h1 {
    letter-spacing: -0.05em;
    text-align: left;
    color: white;
  }
  .hero h1 span {
    display: block;
    font-weight: 400;
    font-size: 18px;
    letter-spacing: 0;
    margin-top: 12px;
    color: #ddd;
  }
  .hero .orbit {
    width: 46%;
    transform: scale(1.35);
    right: 0;
    pointer-events: none;
  }
  .hero .ask {
    display: flex;
    align-items: center;
    padding: 6px 8px 6px 22px;
    border-radius: 36px;
    color: var(--text);
    background: var(--surface);
    gap: 8px;
  }
  .hero .ask label,
  .ask-row span {
    position: absolute;
    clip-path: inset(50%);
    width: 1px;
    height: 1px;
    overflow: hidden;
  }
  .hero .ask textarea {
    resize: none;
    min-height: 0;
    padding: 9px 2px;
  }
  .ask-row {
    flex: none;
  }
  .chips .chip {
    color: #fff;
    background: #14171d;
    border-color: #42444b;
    font-size: 12px;
  }
  .rank p {
    display: flex;
    justify-content: space-between;
  }
  .columns .card {
    padding: 22px;
    min-width: 0;
    border-color: var(--border-soft);
  }
  .rows li {
    border-bottom: 1px solid var(--border-soft);
    padding: 12px 0;
  }
  .rows li a {
    color: var(--text);
    text-decoration: none;
  }
  @media (min-width: 1100px) {
    .hero {
      padding-right: 43%;
    }
    .hero h1 {
      font-size: clamp(32px, 3.2vw, 48px);
    }
  }
  @media (min-width: 961px) {
    .columns {
      grid-template-columns: minmax(0, 1.2fr) minmax(0, 1fr);
    }
  }
</style>
