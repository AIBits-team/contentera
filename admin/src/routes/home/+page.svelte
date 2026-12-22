<script lang="ts">
  import Icon from '#lib/components/Icon.svelte';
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
    <span class="lead"><Icon name="spark" /></span>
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
      <button class="go" type="submit" aria-label={t('Ask')} disabled={!prompt.trim()} data-testid="home-send">
        <Icon name="chevron-right" />
      </button>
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
        <Button href="/change-sets" variant="link" data-testid="needs-all">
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
            <span class="avatar"><Icon name="reviews" size={18} /></span>
            <div>
              <a href="/change-sets/{set.id}" data-testid="needs-item"><strong>{set.title}</strong></a>
              <span class="muted small">{authorLabel(set)} · {formatTimestamp(set.created_at)}</span>
            </div>
            <ClassBadge cls={set.risk} />
            <span class="go-on"><Icon name="chevron-right" size={16} /></span>
          </li>
        {/each}
      </ul>
    {/if}
  </section>

  {#if posts}<WeeklyPosts {posts} />{/if}
  <section class="card" aria-labelledby="recent-h">
    <div class="head">
      <h2 id="recent-h">{t('Recent conversations')}</h2>
      <Button href="/agent" variant="link" data-testid="open-assistant">{t('Open the assistant')}</Button>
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
            <span class="avatar"><Icon name="assistant" size={18} /></span>
            <div>
              <a href="/agent?conversation={conversation.id}" data-testid="recent-item">
                <strong>{conversation.title}</strong>
              </a>
              <span class="muted small">{formatTimestamp(conversation.updatedAt)}</span>
            </div>
            <span class="go-on"><Icon name="chevron-right" size={16} /></span>
          </li>
        {/each}
      </ul>
    {/if}
  </section>
  {#if posts}<section class="card rank">
      <div class="head">
        <h2>Top channels by clicks</h2>
        <Button href="/omni?view=analytics" variant="link">Open analytics</Button>
      </div>
      {#each ranked as c (c.id)}<p>{c.name}<b>{c.total}</b></p>{:else}<p class="muted">
          No tracked deliveries to show.
        </p>{/each}
    </section>{/if}
</div>

<style>
  .hero {
    position: relative;
    isolation: isolate;
    overflow: hidden;
    display: flex;
    flex-direction: column;
    align-items: flex-start;
    margin-bottom: var(--panel-gap);
    padding: clamp(28px, 3.5vw, 52px);
    border-radius: var(--radius-hero);
    background: var(--ink);
    color: var(--ink-text);
  }
  .hero h1 {
    margin: 0;
    max-width: 62%;
    font-size: var(--text-hero);
    line-height: 1.08;
    letter-spacing: var(--tracking-hero);
  }
  .hero h1 span {
    display: block;
    margin: 12px 0 24px;
    color: var(--ink-muted);
    font: 400 var(--text-card) / 1.3 var(--font-sans);
    letter-spacing: var(--tracking-body);
  }
  .orbit {
    position: absolute;
    top: 0;
    right: 0;
    width: 48%;
    height: 100%;
    z-index: -1;
    pointer-events: none;
    mask-image: linear-gradient(to right, transparent, #000 38%);
  }
  .orbit :global(svg) {
    transform: scale(1.35);
  }
  .ask {
    display: flex;
    align-items: center;
    gap: 10px;
    width: min(62%, 580px);
    padding: 6px 6px 6px 20px;
    border-radius: var(--radius-pill);
    background: var(--surface);
    color: var(--text);
  }
  .ask:focus-within {
    outline: 2px solid var(--accent);
    outline-offset: 3px;
  }
  .lead {
    color: var(--link);
  }
  .ask label,
  .ask-row span.muted {
    position: absolute;
    clip-path: inset(50%);
    width: 1px;
    height: 1px;
    overflow: hidden;
  }
  .ask textarea {
    flex: 1;
    resize: none;
    padding: 10px 2px;
    border: 0;
    background: transparent;
  }
  .ask textarea:focus-visible {
    outline: none;
  }
  .go {
    display: grid;
    place-items: center;
    width: var(--hit-min);
    height: var(--hit-min);
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: var(--accent);
    color: var(--accent-on);
  }
  .go:hover:not(:disabled) {
    background: var(--accent-active);
  }
  .chips {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-2);
    max-width: 62%;
    margin: var(--space-4) 0 0;
    padding: 0;
    list-style: none;
  }
  .chips .chip {
    border-color: var(--ink-border);
    background: var(--ink-chip);
    color: var(--ink-text);
    font-size: var(--text-sm);
  }
  .chips .chip:hover {
    background: var(--ink-border);
  }

  .columns {
    display: grid;
    grid-template-columns: minmax(0, 1.25fr) minmax(0, 1fr);
    gap: var(--panel-gap);
  }
  .card {
    min-width: 0;
  }
  .head {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-2);
    min-height: var(--hit-min);
    margin-bottom: var(--space-2);
  }
  .head h2 {
    margin: 0;
  }
  .head :global(a.button.link) {
    margin-right: calc(-1 * var(--space-3));
  }
  .rows {
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .rows li {
    position: relative;
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-4) 0;
    border-top: 1px solid var(--border-soft);
    font-size: var(--text-md);
  }
  .rows li:hover {
    background: var(--surface-warm);
  }
  .rows li > div {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .rows a {
    display: block;
    color: var(--text);
    text-decoration: none;
  }
  /* The whole row opens the item. */
  .rows a::after {
    content: '';
    position: absolute;
    inset: 0;
  }
  .rows strong {
    font-weight: var(--weight-medium);
  }
  .avatar {
    display: grid;
    place-items: center;
    flex: none;
    width: 40px;
    height: 40px;
    border-radius: 50%;
    background: var(--selected);
    color: var(--link);
  }
  .go-on {
    color: var(--meta);
    transition: transform var(--duration-normal) var(--ease);
  }
  .rows li:hover .go-on {
    transform: translateX(3px);
  }
  .small {
    font-size: var(--text-sm);
  }
  .rank p {
    display: flex;
    justify-content: space-between;
    margin: 0;
    padding: 10px 0;
  }
  .rank b {
    font-weight: var(--weight-strong);
    font-variant-numeric: tabular-nums;
  }

  @media (max-width: 1080px) {
    .columns {
      grid-template-columns: minmax(0, 1fr);
    }
    .ask {
      width: 100%;
    }
    .chips {
      max-width: none;
    }
  }
  @media (max-width: 640px) {
    .hero h1 {
      max-width: 9em;
    }
    .orbit {
      opacity: 0.4;
    }
    .avatar {
      display: none;
    }
  }
</style>
