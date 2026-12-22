<script lang="ts">
  import { onMount } from 'svelte';
  import { replaceState } from '$app/navigation';
  import { page } from '$app/state';
  import { Alert, Badge, Button, PageHeader } from '#lib/components/kit/index.ts';
  import { ApiError, describeError, isMock } from '#lib/api/index.ts';
  import { listChannels, omni, type Status, type Channel, type Post } from '#lib/omni.ts';
  import { t } from '#lib/overview.ts';
  import Channels from './Channels.svelte';
  import Compose from './Compose.svelte';
  import Analytics from './Analytics.svelte';
  import Posts from './Posts.svelte';

  let status = $state<Status>();
  let channels = $state<Channel[]>([]);
  let tab = $state('');
  let error = $state('');
  let busy = $state(false);
  let notice = $state('');
  let editing = $state<Post>();
  let selected = $state('');
  const access = $derived(status?.access);
  const source = $derived(page.url.searchParams);

  async function load() {
    busy = true;
    error = '';
    try {
      status = await omni<Status>('status');
      channels = status.access.channels ? await listChannels() : [];
      if (!tab)
        tab =
          status.access.create_posts && channels.some((c) => c.status === 'active')
            ? 'compose'
            : status.access.channels || status.access.create_channels
              ? 'channels'
              : 'posts';
    } catch (e) {
      if (e instanceof ApiError && [401, 403, 503].includes(e.status)) {
        status = undefined;
        channels = [];
        tab = '';
      }
      error =
        e instanceof ApiError && e.code === 'omni_disabled'
          ? t('Omni is disabled. Ask a server administrator to configure CONTENTERA_OMNI_SECRET_KEY.')
          : describeError(e);
    } finally {
      busy = false;
    }
  }
  onMount(() => void load());

  $effect(() => {
    const view = page.url.searchParams.get('view');
    if (
      view &&
      access &&
      (view === 'compose'
        ? access.channels && access.create_posts
        : (view === 'analytics' || view === 'schedule') && access.posts)
    )
      open(view);
  });
  function switchTab(next: string) {
    const url = new URL(page.url.href);
    if (['compose', 'schedule', 'analytics'].includes(next)) url.searchParams.set('view', next);
    else url.searchParams.delete('view');
    replaceState(url, page.state);
    open(next);
  }
  function open(next: string, post?: Post) {
    notice = '';
    editing = post;
    selected = '';
    tab = next;
  }

  function submitted(post: Post) {
    if (access?.posts) {
      switchTab('posts');
      selected = post.id;
    } else open('compose');
    notice = t('Submitted for approval. Nothing has been sent.');
  }
</script>

<svelte:head><title>{t('Omni publishing')} · Contentera</title></svelte:head>
<PageHeader
  title={tab === 'analytics'
    ? 'Analytics'
    : tab === 'schedule'
      ? 'Schedule'
      : tab === 'compose'
        ? 'Compose'
        : t('Omni publishing')}
>
  {#snippet actions()}<Button {busy} onclick={load}>{t('Refresh access')}</Button>{/snippet}
</PageHeader>
{#if isMock}<Alert tone="info">
    {t('Mock mode. Use test credentials only. No posts leave this browser.')}
  </Alert>{/if}
{#if error}<Alert tone="danger">{error}</Alert>{/if}
{#if access}
  <div class="actions" role="group" aria-label={t('Publishing views')}>
    {#each [['compose', t('Compose'), (access.create_posts || !!editing) && access.channels], ['posts', t('Posts and results'), access.posts], ['schedule', t('Schedule'), access.posts], ['analytics', t('Analytics'), access.posts], ['approval', t('Approvals'), access.posts && access.publish], ['channels', t('Channels'), access.channels || access.create_channels]] as [key, label, visible] (key)}
      {#if visible}
        <Button
          aria-pressed={tab === key}
          variant={tab === key ? 'primary' : 'default'}
          onclick={() => switchTab(String(key))}
        >
          {label}
          {#if key === 'channels' && status?.channels_needing_attention}
            <Badge tone="warn">{status.channels_needing_attention} {t('need attention')}</Badge>
          {/if}
        </Button>
      {/if}
    {/each}
  </div>
  {#if notice}<Alert tone="ok">{notice}</Alert>{/if}
  {#if access.create_posts && !access.channels}
    <Alert tone="warn">{t('Request channel read access to select destinations.')}</Alert>
  {/if}
  {#if tab === 'channels' && (access.channels || access.create_channels)}
    <Channels {access} {channels} storedSecrets={status?.stored_secrets ?? false} refresh={load} />
  {:else if tab === 'compose' && access.channels && (access.create_posts || editing)}
    {#key editing?.id}
      <Compose trackingBase={status?.tracking_base} {channels} {editing} {submitted} {source} />
    {/key}
  {:else if tab === 'analytics' && access.posts}
    <Analytics {channels} showChannels={access.channels} />
  {:else if access.posts}
    {#key tab}
      <Posts
        {access}
        {channels}
        scheduleView={tab === 'schedule'}
        approvals={tab === 'approval'}
        initial={selected}
        edit={(p) => open('compose', p)}
      />
    {/key}
  {/if}
{/if}

<style>
  .actions {
    display: flex;
    flex-wrap: wrap;
    gap: 0.5rem;
    margin-bottom: 1rem;
  }
  .actions[role='group'] {
    background: var(--surface);
    width: fit-content;
    gap: 4px;
    padding: 3px;
    border-radius: var(--radius-2);
    margin-bottom: var(--panel-gap);
  }
  .actions :global(button[aria-pressed]) {
    min-height: 38px;
    border: 0;
    border-radius: 9px;
    background: transparent;
  }
  .actions :global(button[aria-pressed='true']) {
    background: var(--selected);
    color: var(--link);
    font-weight: 600;
  }
</style>
