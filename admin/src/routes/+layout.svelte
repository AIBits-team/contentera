<script lang="ts">
  import ContentSetup from '#lib/setup/ContentSetup.svelte';
  import Dialog from '#lib/components/kit/Dialog.svelte';
  import Alert from '#lib/components/kit/Alert.svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { onMount, untrack } from 'svelte';
  import { api, baseUrl, isMock, simulateRemoteChange, expireMockAccessTokens } from '#lib/api/index.ts';
  import ConnectionStatus from '#lib/components/ConnectionStatus.svelte';
  import ThemeToggle from '#lib/components/kit/ThemeToggle.svelte';
  import Toaster from '#lib/components/kit/Toaster.svelte';
  import VersionBanner from '#lib/components/VersionBanner.svelte';
  import type { IconName } from '#lib/components/icons.ts';
  import Logo from '#lib/components/Logo.svelte';
  import Icon from '#lib/components/Icon.svelte';
  import {
    DATA_MODEL_LINK,
    DEVELOPER_GROUPS,
    DEVELOPER_HOME,
    HOME_PATH,
    LOGIN_PATH,
    USER_GROUPS,
    USER_HOME,
    isActivePath,
    loginUrl,
    portalForPath,
    safeNext
  } from '#lib/nav.ts';
  import { displayName, inMenu } from '#lib/collection-name.ts';
  import { clearConversations } from '#lib/agent/history.ts';
  import { isStore, newAnswers, type NewAnswers } from '#lib/website/bell.ts';
  import { startedAt } from '#lib/ai-sign-in.ts';
  import { auth } from '#lib/stores/auth.svelte.ts';
  import { live } from '#lib/stores/live.svelte.ts';
  import '#lib/styles/app.css';
  import '#lib/styles/website.css';

  let { children } = $props();

  // A sign-in at OpenAI comes back to 127.0.0.1. Who started at localhost is signed in only there.
  const elsewhere = startedAt(new URL(location.href));
  if (elsewhere) location.replace(elsewhere);

  let menuOpen = $state(false);
  let signingOut = $state(false);

  const path = $derived(page.url.pathname);
  const publicSite = $derived(page.route.id === '/sites/[id]/[...path]');
  const onLogin = $derived(path === LOGIN_PATH);
  const signedIn = $derived(auth.status === 'authenticated');

  onMount(() => {
    void auth.bootstrap();
    return live.start();
  });

  // The schema (sidebar, forms) needs a session with app access.
  $effect(() => {
    live.setSchemaPolling(signedIn && auth.hasAppAccess);
  });

  // Route guard: anonymous visitors go to the login page, signed-in users leave it.
  $effect(() => {
    if (elsewhere || publicSite || auth.status === 'loading') return;
    if (auth.status === 'anonymous' && !onLogin) {
      void goto(loginUrl(page.url.pathname, page.url.search), { replace: true });
    } else if (signedIn && onLogin) {
      void goto(safeNext(page.url.searchParams.get('next')), { replace: true });
    }
  });

  // The dot on the bell: a change waits for this person's approval. Read again on every page change.
  let waiting = $state(0);
  $effect(() => {
    void path;
    if (!signedIn || !auth.hasAppAccess || publicSite) {
      waiting = 0;
      return;
    }
    let current = true;
    api
      .listChangeSets({ status: 'proposed', limit: 20 })
      .then((sets) => {
        if (current) waiting = sets.filter((s) => s.abilities?.approve.allowed === true).length;
      })
      .catch(() => {
        if (current) waiting = 0; // the Reviews page itself shows what went wrong
      });
    return () => (current = false);
  });

  // New answers from website forms show at the bell too.
  const storeNames = $derived(live.schema?.collections.filter(isStore).map((c) => c.name).join() ?? '');
  let answered = $state.raw<NewAnswers[]>([]);
  $effect(() => {
    void path;
    void storeNames;
    const stores = signedIn && auth.hasAppAccess && !publicSite ? untrack(() => live.schema?.collections.filter(isStore) ?? []) : [];
    let current = true;
    void newAnswers(stores).then((list) => {
      if (current) answered = list;
    });
    return () => (current = false);
  });
  const unread = $derived(answered.reduce((n, a) => n + a.count, 0));
  const bell = $derived(
    ['Reviews', waiting && waiting + ' waiting for you', unread && unread + (unread === 1 ? ' new website answer' : ' new website answers')]
      .filter(Boolean)
      .join(', ')
  );

  // Close the mobile menu after navigating.
  $effect(() => {
    void path;
    menuOpen = false;
  });

  async function signOut() {
    signingOut = true;
    try {
      await auth.logout();
      clearConversations(); // conversations stay in this browser only while the person is signed in
    } finally {
      signingOut = false;
    }
  }

  // Only administrators see the Developer portal; everyone else stays in the User portal.
  const portal = $derived(auth.isAdmin ? portalForPath(path) : 'user');
  let searching = $state(false),
    query = $state('');
  const routes = $derived(
    [...USER_GROUPS.before, ...USER_GROUPS.after, ...(auth.isAdmin ? DEVELOPER_GROUPS : [])]
      .flatMap((g) => g.links)
      .concat(
        (live.schema?.collections ?? []).map((c) => ({
          label: displayName(c),
          href: '/content/' + c.name,
          icon: 'articles' as const
        }))
      )
  );
  const menuCollections = $derived((live.schema?.collections ?? []).filter(inMenu));
  function active(href: string) {
    if (path === '/omni') {
      const view = page.url.searchParams.get('view');
      return href === (view ? '/omni?view=' + view : '/omni');
    }
    return isActivePath(href, path);
  }
  const activeLabel = $derived(routes.find((r) => active(r.href))?.label ?? 'Contentera');
  const results = $derived(routes.filter((r) => r.label.toLowerCase().includes(query.trim().toLowerCase())));

  /** Enter opens the first result, the arrow keys move through the list. */
  function searchKeys(e: KeyboardEvent & { currentTarget: HTMLElement }) {
    const input = e.target instanceof HTMLInputElement;
    if (e.key === 'Enter' && input && !e.isComposing && results.length) {
      e.preventDefault();
      searching = false;
      void goto(results[0].href);
    } else if (e.key === 'ArrowDown' || e.key === 'ArrowUp') {
      e.preventDefault();
      const stops = [...e.currentTarget.querySelectorAll<HTMLElement>('input, a')];
      const next = stops.indexOf(e.target as HTMLElement) + (e.key === 'ArrowDown' ? 1 : -1);
      stops[Math.min(stops.length - 1, Math.max(0, next))]?.focus();
    }
  }
  function search() {
    query = '';
    searching = true;
    menuOpen = false;
  }

  const navTitleClass =
    'mx-4 mt-5 mb-2 font-sans text-sm leading-[normal] font-semibold tracking-normal text-muted';
  const linkClass =
    'mb-1 flex min-h-11 items-center gap-3 rounded-[10px] px-3.5 py-2 text-md leading-[1.25] font-nav tracking-[-0.015em] wrap-anywhere text-fg no-underline hover:bg-line-soft aria-[current=page]:bg-selected aria-[current=page]:font-semibold aria-[current=page]:text-link [&_svg]:text-link';
  const guidedClass = 'm-0 w-full max-w-none min-w-0 p-0 focus:outline-none';
  const bareClass = 'mx-auto my-0 w-full max-w-120 min-w-0 px-page pt-8 pb-12 focus:outline-none max-sm:px-4';
  const linkClass2 =
    'grid min-h-9.5 flex-1 place-items-center rounded-[9px] text-control font-medium text-fg no-underline aria-[current=true]:bg-panel aria-[current=true]:text-link aria-[current=true]:shadow-tab';
  const avatarClass =
    'grid size-10 flex-none place-items-center rounded-full bg-selected text-control font-semibold text-link';
</script>

<svelte:head>
  <title>Contentera admin</title>
</svelte:head>

<svelte:window
  onkeydown={(e) => {
    if (
      signedIn &&
      !publicSite &&
      path !== '/website' &&
      (e.metaKey || e.ctrlKey) &&
      e.key.toLowerCase() === 'k'
    ) {
      e.preventDefault();
      search();
    }
    if (e.key === 'Escape' && menuOpen) menuOpen = false;
  }}
/>

{#snippet links(title: string, items: { href: string; label: string; icon: IconName }[])}
  <h2 class={navTitleClass}>{title || 'Workspace'}</h2>
  <ul class="m-0 list-none p-0">
    {#each items as item (item.href)}
      <li>
        <a class={linkClass} href={item.href} aria-current={active(item.href) ? 'page' : undefined}>
          <Icon name={item.icon} active={active(item.href)} />{item.label}
        </a>
      </li>
    {/each}
  </ul>
{/snippet}

<a class="absolute -top-16 left-3 z-100 rounded-sm border border-line bg-panel px-3 py-2 focus:top-3" href="#main">Skip to content</a>

{#if isMock}
  <div class="bg-info-bg px-6 py-2 text-sm text-info-fg" data-testid="mock-bar" role="region" aria-label="Mock mode">
    <span>Mock mode: in-memory fake backend, nothing is persisted.</span>
    {#if signedIn}
      <button class="ml-3 min-h-0 px-3 py-0.5 text-sm" type="button" onclick={() => simulateRemoteChange()}>Simulate remote change</button>
      <button class="ml-3 min-h-0 px-3 py-0.5 text-sm" type="button" onclick={() => expireMockAccessTokens()}>Expire access token</button>
    {/if}
  </div>
{:else if live.connection === 'offline'}
  <div class="bg-danger-bg px-6 py-2 text-sm text-danger-fg" role="alert">
    Cannot reach the backend at <code>{baseUrl}</code>. Retrying every few seconds.
  </div>
{/if}

{#if publicSite}
  <div id="main" tabindex="-1">{@render children()}</div>
{:else if path === '/website' && signedIn && auth.hasAppAccess}
  <main id="main" class={guidedClass} tabindex="-1">{@render children()}</main>
{:else if onLogin}
  <main id="main" class={guidedClass} tabindex="-1">
    {@render children()}
  </main>
{:else if auth.status === 'loading'}
  <main id="main" class={bareClass} tabindex="-1">
    <p class="text-muted" role="status">Loading…</p>
  </main>
{:else if auth.status === 'anonymous'}
  <main id="main" class={bareClass} tabindex="-1">
    <p class="text-muted" role="status">Redirecting to sign in…</p>
  </main>
{:else if auth.hasAppAccess && auth.isAdmin && path === '/collections/new' && !page.url.searchParams.has('advanced')}
  <main id="main" class={guidedClass} tabindex="-1">
    <ContentSetup />
  </main>
{:else}
  <div class="app grid min-h-dvh grid-cols-[15rem_minmax(0,1fr)] has-[.writing.focus]:grid-cols-1 has-[.writing.live]:grid-cols-1 max-lg:grid-cols-1" data-portal={portal}>
    <nav class="sticky top-0 flex h-dvh flex-col self-start overflow-y-auto border-r border-line-soft bg-panel px-3 pb-4 [scrollbar-width:thin] max-lg:fixed max-lg:inset-y-0 max-lg:right-auto max-lg:left-0 max-lg:z-20 max-lg:hidden max-lg:w-60 max-lg:pt-19 max-lg:[&.open]:flex [.app:has(.writing.focus)_&]:hidden [.app:has(.writing.live)_&]:hidden" id="sidebar" class:open={menuOpen} aria-label="Main">
      <a class="flex items-center gap-2 px-2 pt-5.5 pb-5 font-display text-[22px] leading-[normal] font-bold tracking-[-0.04em] text-fg no-underline" href={HOME_PATH}>
        <Logo />
        Contentera
      </a>

      {#if auth.isAdmin}
        <div class="flex flex-none gap-1 rounded-md bg-page p-0.75" role="group" aria-label="Portal">
          <a class={linkClass2} href={USER_HOME} aria-current={portal === 'user' ? 'true' : undefined}>User</a>
          <a class={linkClass2} href={DEVELOPER_HOME} aria-current={portal === 'developer' ? 'true' : undefined}>Developer</a>
        </div>
      {/if}

      {#if !auth.hasAppAccess}
        <p class="mx-4 my-0 text-sm text-muted">No access to the admin app.</p>
      {:else if portal === 'user'}
        {#each USER_GROUPS.before as group (group.title)}
          {@render links(group.title, auth.isAdmin ? [...group.links, DATA_MODEL_LINK] : group.links)}
        {/each}

        <h2 class={navTitleClass}>Content</h2>
        {#if live.schema}
          {#if menuCollections.length === 0}
            <p class="mx-4 my-0 text-sm text-muted">
              {live.schema.collections.length ? 'All collections are hidden.' : 'No collections yet.'}
            </p>
          {:else}
            <ul class="m-0 list-none p-0" data-testid="collection-list">
              {#each menuCollections as c (c.name)}
                {@const href = `/content/${c.name}`}
                <li>
                  <a class={linkClass} {href} aria-current={isActivePath(href, path) ? 'page' : undefined}>
                    <Icon name="articles" active={isActivePath(href, path)} /><span class="inline-block">{displayName(c)}</span>
                  </a>
                </li>
              {/each}
            </ul>
          {/if}
        {:else if live.schemaError}
          <p class="mx-4 my-0 text-sm text-muted" role="alert">Schema unavailable.</p>
        {:else}
          <p class="mx-4 my-0 text-sm text-muted">Loading…</p>
        {/if}

        {#each USER_GROUPS.after as group (group.title)}
          {@render links(group.title, group.links)}
        {/each}
      {:else}
        {#each DEVELOPER_GROUPS as group (group.title)}
          {@render links(group.title, group.links)}
        {/each}
      {/if}
      <div class="mt-auto flex items-center gap-3 border-t border-line-soft px-2 pt-4 text-control wrap-anywhere">
        <span class={avatarClass}>
          {(auth.user?.first_name || auth.user?.email || 'C').slice(0, 1).toUpperCase()}
        </span>
        <div>{auth.user?.first_name || auth.user?.email}<small class="block text-sm text-muted">{auth.user?.role?.name}</small></div>
      </div>
    </nav>

    {#if menuOpen}
      <button type="button" class="hover:not-disabled:bg-line-soft max-lg:fixed max-lg:inset-0 max-lg:z-19 max-lg:w-full max-lg:rounded-none max-lg:border-0 max-lg:bg-scrim max-lg:hover:not-disabled:transform-none max-lg:hover:not-disabled:bg-scrim max-lg:active:not-disabled:transform-none max-lg:active:not-disabled:bg-scrim lg:hidden" aria-label="Close navigation" onclick={() => (menuOpen = false)}></button>
    {/if}
    <div class="content flex min-w-0 flex-col">
      <header class="sticky top-0 z-10 flex min-h-17 items-center gap-3 border-b border-line-soft bg-page/82 px-page py-3 text-control [backdrop-filter:saturate(180%)_blur(20px)] max-sm:gap-1 max-sm:px-4 [.app:has(.writing.focus)_&]:hidden [.app:has(.writing.live)_&]:hidden max-lg:[nav.open~.content_&]:z-21">
        <button
          type="button"
          class="hidden max-lg:block"
          aria-expanded={menuOpen}
          aria-controls="sidebar"
          onclick={() => (menuOpen = !menuOpen)}
        >
          Menu
        </button>
        <div class="flex min-w-0 items-center gap-2 text-muted max-sm:hidden">
          <span>{portal === 'user' ? 'Workspace' : 'Developer'}</span><Icon name="chevron-right" size={16} /><strong class="font-semibold text-fg">
            {activeLabel}
          </strong>
        </div>
        <div class="ml-auto flex items-center gap-2 max-sm:gap-0 [&_.status.online]:gap-0 [&_.status.online]:border-0 [&_.status.online]:bg-transparent [&_.status.online]:px-2 [&_.status.online]:py-0 [&_.status.online]:text-[length:0]">
          <button class="relative mr-2 flex items-center gap-2.5 rounded-pill text-muted hover:not-disabled:bg-line-soft max-sm:m-0 max-sm:border-transparent max-sm:bg-transparent max-sm:px-3 max-sm:py-0 max-sm:text-fg" aria-keyshortcuts="Control+K Meta+K" onclick={search}>
            <Icon name="search" size={18} /><span class="max-sm:absolute max-sm:size-px max-sm:overflow-hidden max-sm:[clip-path:inset(50%)]">Search</span><kbd class="rounded-xs border border-line px-1.25 py-px font-mono text-xs leading-[normal] font-normal max-sm:hidden" aria-hidden="true">⌘ K</kbd>
          </button>
          <span class="absolute size-px overflow-hidden text-muted [clip-path:inset(50%)]" data-testid="schema-meta">
            {#if live.schema}
              schema v<strong data-testid="schema-version">{live.schema.version}</strong>
              &middot; node <code data-testid="node-id">{live.schema.node_id}</code>
            {:else}
              schema &ndash;
            {/if}
          </span>
          <ConnectionStatus />
          <ThemeToggle />
          <a class="grid size-11 place-items-center rounded-full text-fg hover:bg-line-soft" href="/change-sets" aria-label={bell}>
            <span class="relative grid"><Icon name="bell" />{#if waiting || unread}<span class="absolute -top-0.5 -right-0.5 size-2 rounded-full bg-accent" data-testid="reviews-waiting"></span>{/if}</span>
          </a>
          <span class="max-sm:hidden" data-testid="current-user">
            <span class={avatarClass} aria-hidden="true">
              {(auth.user?.first_name || auth.user?.email || 'C').slice(0, 1).toUpperCase()}
            </span><span class="hidden">{auth.user?.first_name ?? auth.user?.email}</span>
            {#if auth.user?.role}<span class="tag hidden">{auth.user.role.name}</span>{/if}
          </span>
          <button class="border-transparent bg-transparent whitespace-nowrap hover:bg-line-soft" type="button" onclick={signOut} disabled={signingOut} data-testid="sign-out">
            Sign out
          </button>
        </div>
      </header>

      <main class="mx-auto w-full max-w-[calc(1280px_+_2_*_var(--spacing-page))] min-w-0 px-page pt-6 pb-12 focus:outline-none max-sm:px-4" id="main" tabindex="-1">
        {#if !auth.hasAppAccess}
          <Alert tone="warn">
            <p>Your role has no access to the admin app. Ask an administrator to grant it.</p>
          </Alert>
        {:else}
          {@render children()}
        {/if}
      </main>
    </div>
  </div>
{/if}

<VersionBanner />
<Toaster />

{#if searching && signedIn}
  <Dialog open title="Search workspace" onclose={() => (searching = false)}>
    <!-- svelte-ignore a11y_no_noninteractive_element_interactions (the keys act on the field and links inside) -->
    <div role="search" onkeydown={searchKeys}>
    <label class="grid gap-2">
      <!-- svelte-ignore a11y_autofocus (the person opened this dialog to type) -->
      Pages and collections<input class="w-full" type="search" placeholder="Find a page or collection…" autofocus bind:value={query} />
    </label>
    <div class="mt-3 grid max-h-[48vh] overflow-auto">
      {#each results as item (item.href)}
        <a class="flex min-h-11 items-center gap-3 rounded-[10px] px-3 py-0 text-fg no-underline hover:bg-selected [&_svg]:text-link" href={item.href} onclick={() => (searching = false)}><Icon name={item.icon} />{item.label}</a>
      {:else}<p>No matching pages or collections.</p>{/each}
    </div>
    </div>
  </Dialog>{/if}
