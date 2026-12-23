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

  const headClass =
    'mb-2 flex min-h-11 flex-wrap items-center justify-between gap-2 [&_a.button.link]:mr-[calc(-1_*_12px)]';
  const itemClass =
    'relative flex items-center gap-4 border-t border-line-soft px-0 py-4 text-md hover:bg-row';
  const avatarClass =
    'grid size-10 flex-none place-items-center rounded-full bg-selected text-link max-sm:hidden';
  const linkClass = 'block text-fg no-underline after:absolute after:inset-0';
  const goOnClass = 'text-meta transition-transform duration-220 [.rows_li:hover_&]:translate-x-0.75';
</script>

<svelte:head>
  <title>Home · Contentera admin</title>
</svelte:head>

<section class="hero relative isolate mb-5 flex flex-col items-start overflow-hidden rounded-2xl bg-ink p-[clamp(28px,3.5vw,52px)] text-ink-text" aria-labelledby="home-h">
  <div class="pointer-events-none absolute top-0 right-0 -z-1 h-full w-[48%] [mask-image:linear-gradient(to_right,transparent,#000_38%)] max-sm:opacity-40 [&_svg]:scale-[1.35]"><Orbit /></div>
  <h1 class="m-0 max-w-[62%] text-hero leading-[1.08] tracking-hero max-sm:max-w-[9em]" id="home-h" data-testid="home-greeting">
    {greeting}, {name}. <span class="mt-3 mb-6 block font-sans text-card leading-[1.3] font-normal tracking-body text-ink-muted">{t('What should we do today?')}</span>
  </h1>
  <form
    class="flex w-[min(62%,580px)] items-center gap-2.5 rounded-pill bg-panel py-1.5 pr-1.5 pl-5 text-fg focus-within:outline-2 focus-within:outline-offset-3 focus-within:outline-accent max-xl:w-full"
    onsubmit={(e) => {
      e.preventDefault();
      ask(prompt);
    }}
  >
    <span class="text-link"><Icon name="spark" /></span>
    <label class="absolute size-px overflow-hidden [clip-path:inset(50%)]" for="home-ask">{t('Ask the assistant')}</label>
    <textarea class="flex-1 resize-none border-0 bg-transparent px-0.5 py-2.5 focus-visible:outline-none"
      id="home-ask"
      rows="1"
      bind:value={prompt}
      placeholder={t('Ask the assistant…')}
      data-testid="home-ask"
      onkeydown={(e) => {
        if (e.key === 'Enter' && (e.ctrlKey || e.metaKey)) ask(prompt);
      }}></textarea>
    <div>
      <span class="absolute size-px overflow-hidden text-sm text-muted [clip-path:inset(50%)]">{t('Every change comes back as a proposal for you to review.')}</span>
      <button class="grid size-11 place-items-center rounded-full border-0 bg-accent p-0 text-on-accent hover:not-disabled:bg-accent-active" type="submit" aria-label={t('Ask')} disabled={!prompt.trim()} data-testid="home-send">
        <Icon name="chevron-right" />
      </button>
    </div>
  </form>
  <ul class="mx-0 mt-4 mb-0 flex max-w-[62%] list-none flex-wrap gap-2 p-0 max-xl:max-w-none" aria-label={t('Suggestions')} data-testid="home-suggestions">
    {#each SUGGESTIONS as suggestion (suggestion)}
      <li><button type="button" class="border-ink-line bg-ink-chip text-sm text-ink-text hover:bg-ink-line" onclick={() => ask(suggestion)}>{suggestion}</button></li>
    {/each}
  </ul>
</section>

<div class="grid grid-cols-[minmax(0,1.25fr)_minmax(0,1fr)] gap-5 max-xl:grid-cols-1">
  <section class="card min-w-0" aria-labelledby="needs-h">
    <div class={headClass}>
      <h2 class="m-0" id="needs-h">{t('Needs your review')}</h2>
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
      <p class="text-muted" role="status">{t('Loading…')}</p>
    {:else if needs.length === 0}
      <EmptyState
        title={t('Nothing needs you')}
        description={t('When an agent or a person proposes a change you may approve, it appears here.')}
        testid="needs-empty"
      />
    {:else}
      <ul class="rows m-0 list-none p-0" data-testid="needs-list">
        {#each needs as set (set.id)}
          <li class={itemClass}>
            <span class={avatarClass}><Icon name="reviews" size={18} /></span>
            <div class="min-w-0 flex-1 wrap-anywhere">
              <a class={linkClass} href="/change-sets/{set.id}" data-testid="needs-item"><strong class="font-label">{set.title}</strong></a>
              <span class="text-sm text-muted">{authorLabel(set)} · {formatTimestamp(set.created_at)}</span>
            </div>
            <ClassBadge cls={set.risk} />
            <span class={goOnClass}><Icon name="chevron-right" size={16} /></span>
          </li>
        {/each}
      </ul>
    {/if}
  </section>

  {#if posts}<WeeklyPosts {posts} />{/if}
  <section class="card min-w-0" aria-labelledby="recent-h">
    <div class={headClass}>
      <h2 class="m-0" id="recent-h">{t('Recent conversations')}</h2>
      <Button href="/agent" variant="link" data-testid="open-assistant">{t('Open the assistant')}</Button>
    </div>
    {#if recent.length === 0}
      <EmptyState
        title={t('No conversations yet')}
        description={t('Ask something above and it shows up here, so you can pick it up again.')}
        testid="recent-empty"
      />
    {:else}
      <ul class="rows m-0 list-none p-0" data-testid="recent-list">
        {#each recent as conversation (conversation.id)}
          <li class={itemClass}>
            <span class={avatarClass}><Icon name="assistant" size={18} /></span>
            <div class="min-w-0 flex-1 wrap-anywhere">
              <a class={linkClass} href="/agent?conversation={conversation.id}" data-testid="recent-item">
                <strong class="font-label">{conversation.title}</strong>
              </a>
              <span class="text-sm text-muted">{formatTimestamp(conversation.updatedAt)}</span>
            </div>
            <span class={goOnClass}><Icon name="chevron-right" size={16} /></span>
          </li>
        {/each}
      </ul>
    {/if}
  </section>
  {#if posts}<section class="card min-w-0">
      <div class={headClass}>
        <h2 class="m-0">Top channels by clicks</h2>
        <Button href="/omni?view=analytics" variant="link">Open analytics</Button>
      </div>
      {#each ranked as c (c.id)}<p class="m-0 flex justify-between px-0 py-2.5">{c.name}<b class="font-semibold tabular-nums">{c.total}</b></p>{:else}<p class="m-0 flex justify-between px-0 py-2.5 text-muted">
          No tracked deliveries to show.
        </p>{/each}
    </section>{/if}
</div>
