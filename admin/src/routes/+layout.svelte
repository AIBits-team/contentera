<script lang="ts">
  import ContentSetup from '#lib/setup/ContentSetup.svelte';
  import Dialog from '#lib/components/kit/Dialog.svelte';
  import Alert from '#lib/components/kit/Alert.svelte';
  import { goto } from '$app/navigation';
  import { page } from '$app/state';
  import { onMount } from 'svelte';
  import { baseUrl, isMock, simulateRemoteChange, expireMockAccessTokens } from '#lib/api/index.ts';
  import ConnectionStatus from '#lib/components/ConnectionStatus.svelte';
  import ThemeToggle from '#lib/components/kit/ThemeToggle.svelte';
  import Toaster from '#lib/components/kit/Toaster.svelte';
  import VersionBanner from '#lib/components/VersionBanner.svelte';
  import type { NavIconName } from '#lib/nav.ts';
  import NavIcon from '#lib/components/NavIcon.svelte';
  import {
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
  import { clearConversations } from '#lib/agent/history.ts';
  import { auth } from '#lib/stores/auth.svelte.ts';
  import { live } from '#lib/stores/live.svelte.ts';
  import '#lib/styles/tokens.css';
  import '#lib/styles/base.css';

  let { children } = $props();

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
    if (publicSite || auth.status === 'loading') return;
    if (auth.status === 'anonymous' && !onLogin) {
      void goto(loginUrl(page.url.pathname, page.url.search), { replace: true });
    } else if (signedIn && onLogin) {
      void goto(safeNext(page.url.searchParams.get('next')), { replace: true });
    }
  });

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
      .concat([{ href: '/website', label: 'Website Studio', icon: 'screen' }])
      .concat(
        (live.schema?.collections ?? []).map((c) => ({
          label: c.name,
          href: '/content/' + c.name,
          icon: 'doc' as const
        }))
      )
  );
  function active(href: string) {
    if (path === '/omni') {
      const view = page.url.searchParams.get('view');
      return href === (view ? '/omni?view=' + view : '/omni');
    }
    return isActivePath(href, path);
  }
  const activeLabel = $derived(routes.find((r) => active(r.href))?.label ?? 'Contentera');
  function search() {
    query = '';
    searching = true;
    menuOpen = false;
  }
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

{#snippet links(title: string, items: { href: string; label: string; icon: NavIconName }[])}
  <h2 class="nav-title">{title || 'Workspace'}</h2>
  <ul>
    {#each items as item (item.href)}
      <li>
        <a href={item.href} aria-current={active(item.href) ? 'page' : undefined}>
          <NavIcon name={item.icon} />{item.label}
        </a>
      </li>
    {/each}
  </ul>
{/snippet}

<a class="skip-link" href="#main">Skip to content</a>

{#if isMock}
  <div class="mock-bar" data-testid="mock-bar" role="region" aria-label="Mock mode">
    <span>Mock mode: in-memory fake backend, nothing is persisted.</span>
    {#if signedIn}
      <button type="button" onclick={() => simulateRemoteChange()}>Simulate remote change</button>
      <button type="button" onclick={() => expireMockAccessTokens()}>Expire access token</button>
    {/if}
  </div>
{:else if live.connection === 'offline'}
  <div class="offline-bar" role="alert">
    Cannot reach the backend at <code>{baseUrl}</code>. Retrying every few seconds.
  </div>
{/if}

{#if publicSite || (path === '/website' && signedIn && auth.hasAppAccess)}
  <main id="main" class="guided" tabindex="-1">{@render children()}</main>
{:else if onLogin}
  <main id="main" class="guided" tabindex="-1">
    {@render children()}
  </main>
{:else if auth.status === 'loading'}
  <main id="main" class="bare" tabindex="-1">
    <p class="muted" role="status">Loading…</p>
  </main>
{:else if auth.status === 'anonymous'}
  <main id="main" class="bare" tabindex="-1">
    <p class="muted" role="status">Redirecting to sign in…</p>
  </main>
{:else if auth.hasAppAccess && auth.isAdmin && ((path === '/' && !page.url.searchParams.has('manage')) || (path === '/collections/new' && !page.url.searchParams.has('advanced')))}
  <main id="main" class="guided" tabindex="-1">
    {#key path}<ContentSetup />{/key}
  </main>
{:else}
  <div class="app" data-portal={portal}>
    <nav id="sidebar" class:open={menuOpen} aria-label="Main">
      <a class="brand" href={HOME_PATH}>
        <svg width="30" height="30" viewBox="0 0 32 32" aria-hidden="true" fill="currentColor">
          <path d="M29 9A15 15 0 1 0 29 23L22 19A7 7 0 1 1 22 13Z" /><circle cx="27" cy="16" r="3" />
        </svg>
        Contentera
      </a>

      {#if auth.isAdmin}
        <div class="switch" role="group" aria-label="Portal">
          <a href={USER_HOME} aria-current={portal === 'user' ? 'true' : undefined}>User</a>
          <a href={DEVELOPER_HOME} aria-current={portal === 'developer' ? 'true' : undefined}>Developer</a>
        </div>
      {/if}

      {#if !auth.hasAppAccess}
        <p class="muted small">No access to the admin app.</p>
      {:else if portal === 'user'}
        {#each USER_GROUPS.before as group (group.title)}
          {@render links(group.title, group.links)}
        {/each}

        <h2 class="nav-title">Content</h2>
        {#if live.schema}
          {#if live.schema.collections.length === 0}
            <p class="muted small">No collections yet.</p>
          {:else}
            <ul data-testid="collection-list">
              {#each live.schema.collections as c (c.name)}
                {@const href = `/content/${c.name}`}
                <li>
                  <a {href} aria-current={isActivePath(href, path) ? 'page' : undefined}>
                    <NavIcon name="doc" />{c.name}
                  </a>
                </li>
              {/each}
            </ul>
          {/if}
        {:else if live.schemaError}
          <p class="muted small" role="alert">Schema unavailable.</p>
        {:else}
          <p class="muted small">Loading…</p>
        {/if}

        <ul><li><a href="/website"><NavIcon name="screen" />Website Studio</a></li></ul>
        {#if auth.isAdmin}<ul>
            <li><a href="/?manage=1" aria-label="Manage data model"><NavIcon name="db" />Data model</a></li>
          </ul>{/if}
        {#each USER_GROUPS.after as group (group.title)}
          {@render links(group.title, group.links)}
        {/each}
      {:else}
        {#each DEVELOPER_GROUPS as group (group.title)}
          {@render links(group.title, group.links)}
        {/each}
      {/if}
      <div class="profile">
        <span class="avatar">
          {(auth.user?.first_name || auth.user?.email || 'C').slice(0, 1).toUpperCase()}
        </span>
        <div>{auth.user?.first_name || auth.user?.email}<small>{auth.user?.role?.name}</small></div>
      </div>
    </nav>

    <div class="content">
      <header>
        <button
          type="button"
          class="menu-toggle"
          aria-expanded={menuOpen}
          aria-controls="sidebar"
          onclick={() => (menuOpen = !menuOpen)}
        >
          Menu
        </button>
        <div class="crumb">
          <span>{portal === 'user' ? 'Workspace' : 'Developer'}</span>&nbsp;›&nbsp;<strong>
            {activeLabel}
          </strong>
        </div>
        <div class="meta">
          <button class="find" aria-keyshortcuts="Control+K Meta+K" onclick={search}>
            Search&nbsp;<kbd aria-hidden="true">⌘ K</kbd>
          </button>
          <span class="muted schema-meta" data-testid="schema-meta">
            {#if live.schema}
              schema v<strong data-testid="schema-version">{live.schema.version}</strong>
              &middot; node <code data-testid="node-id">{live.schema.node_id}</code>
            {:else}
              schema &ndash;
            {/if}
          </span>
          <ConnectionStatus />
          <ThemeToggle />
          <a class="bell" href="/change-sets" aria-label="Review notifications">
            <svg
              width="20"
              height="20"
              viewBox="0 0 24 24"
              fill="none"
              stroke="currentColor"
              stroke-width="1.7"
              aria-hidden="true"
            >
              <path d="M5 16V10a7 7 0 0 1 14 0v6l2 2H3zM10 21h4" />
            </svg>
          </a>
          <span class="user" data-testid="current-user">
            <span class="avatar" aria-hidden="true">
              {(auth.user?.first_name || auth.user?.email || 'C').slice(0, 1).toUpperCase()}
            </span><span class="who">{auth.user?.first_name ?? auth.user?.email}</span>
            {#if auth.user?.role}<span class="tag">{auth.user.role.name}</span>{/if}
          </span>
          <button type="button" onclick={signOut} disabled={signingOut} data-testid="sign-out">
            Sign out
          </button>
        </div>
      </header>

      <main id="main" tabindex="-1">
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
    <label>
      Pages and collections<input type="search" placeholder="Find a workspace page…" bind:value={query} />
    </label>
    <div class="results">
      {#each routes.filter((r) => r.label
          .toLowerCase()
          .includes(query.trim().toLowerCase())) as item (item.href)}
        <a href={item.href} onclick={() => (searching = false)}><NavIcon name={item.icon} />{item.label}</a>
      {:else}<p>No matching pages or collections.</p>{/each}
    </div>
  </Dialog>{/if}

<style>
  .app:has(:global(.writing.focus)),
  .app:has(:global(.writing.live)) {
    grid-template-columns: minmax(0, 1fr);
  }
  .app:has(:global(.writing.focus)) #sidebar,
  .app:has(:global(.writing.live)) #sidebar,
  .app:has(:global(.writing.focus)) header,
  .app:has(:global(.writing.live)) header {
    display: none;
  }

  main.guided {
    padding: 0;
    margin: 0;
    max-width: none;
    width: 100%;
  }
  .app {
    display: grid;
    grid-template-columns: 15rem minmax(0, 1fr);
    min-height: 100vh;
  }
  .content {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }
  header {
    display: flex;
    align-items: center;
    gap: var(--space-4);
    padding: var(--space-3) var(--space-5);
    flex-wrap: wrap;
  }
  .meta {
    margin-left: auto;
    display: flex;
    align-items: center;
    gap: var(--space-4);
    font-size: var(--text-sm);
    flex-wrap: wrap;
  }
  .user {
    display: inline-flex;
    gap: var(--space-2);
    align-items: center;
  }
  .menu-toggle {
    display: none;
  }

  nav {
    position: sticky;
    top: 0;
    align-self: start;
    height: 100vh;
    overflow-y: auto;
    padding: var(--space-5) 0 var(--space-4);
    background: var(--surface);
    border-right: 1px solid var(--border-soft);
    --nav-text: var(--text);
    --nav-muted: var(--text-muted);
    --nav-hover: var(--surface-2);
    --nav-switch-bg: var(--surface-2);
    --nav-switch-on-bg: var(--surface);
    --nav-switch-on-text: var(--accent);
    --nav-brand: var(--text);
    color: var(--nav-text);
  }
  .brand {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: 0 var(--space-5) var(--space-4);
    font-size: var(--text-lg);
    font-weight: var(--weight-bold);
    color: var(--nav-brand);
    text-decoration: none;
  }
  .switch {
    display: flex;
    margin: 0 var(--space-4) var(--space-4);
    padding: 4px;
    border-radius: var(--radius-pill);
    background: var(--nav-switch-bg);
  }
  .switch a {
    flex: 1;
    text-align: center;
    padding: var(--space-1) var(--space-2);
    border-radius: var(--radius-pill);
    color: var(--nav-muted);
    font-size: var(--text-sm);
    font-weight: var(--weight-strong);
    text-decoration: none;
  }
  .switch a[aria-current='true'] {
    background: var(--nav-switch-on-bg);
    color: var(--nav-switch-on-text);
    box-shadow: 0 2px 8px rgb(17 24 39 / 0.14);
  }
  .nav-title {
    font-size: 0.6875rem;
    text-transform: uppercase;
    letter-spacing: 0.08em;
    color: var(--nav-muted);
    margin: var(--space-4) 0 var(--space-1);
    padding: 0 var(--space-5);
  }
  nav ul {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: 2px;
  }
  nav li a {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-height: 2.5rem;
    padding: 0 var(--space-5);
    color: var(--nav-text);
    text-decoration: none;
    font-weight: 500;
    overflow-wrap: anywhere;
  }
  nav li a:hover {
    background: var(--nav-hover);
  }
  nav li a[aria-current='page'] {
    background: var(--selected);
    color: var(--accent);
    font-weight: var(--weight-strong);
  }
  .small {
    font-size: var(--text-sm);
    margin: 0 var(--space-5);
  }
  main {
    max-width: 80rem;
    width: 100%;
    margin: 0 auto;
    padding: var(--space-3) var(--space-5) var(--space-5);
    min-width: 0;
  }
  main:focus {
    outline: none;
  }
  main.bare {
    max-width: 30rem;
    padding-top: var(--space-6);
  }
  .mock-bar,
  .offline-bar {
    padding: var(--space-2) var(--space-5);
    font-size: var(--text-sm);
  }
  .mock-bar {
    background: var(--info-bg);
    color: var(--info-fg);
  }
  .mock-bar button {
    margin-left: var(--space-3);
    padding: 0 var(--space-3);
    font-size: var(--text-sm);
  }
  .offline-bar {
    background: var(--danger-bg);
    color: var(--danger-fg);
  }

  @media (max-width: 52rem) {
    .app {
      grid-template-columns: minmax(0, 1fr);
    }
    header {
      padding: var(--space-3);
    }
    .menu-toggle {
      display: inline-block;
    }
    .schema-meta {
      display: none;
    }
    nav {
      display: none;
      position: static;
      height: auto;
      border-radius: 0;
    }
    nav.open {
      display: block;
    }
    main {
      padding: var(--space-3);
    }
  }
  .brand svg {
    color: var(--accent);
  }
  nav li a {
    margin: 0 12px;
    border-radius: 10px;
    padding: 0 12px;
    font-size: 14px;
  }
  header {
    background: var(--surface);
    border-bottom: 1px solid var(--border-soft);
    min-height: 62px;
  }
  .crumb,
  .find {
    font-size: 14px;
    color: var(--text-muted);
  }
  .crumb strong {
    color: var(--text);
  }
  .meta {
    gap: 12px;
  }
  .find {
    border: 0;
    background: var(--surface-2);
    border-radius: 10px;
    padding: 8px 12px;
  }
  .avatar {
    display: grid;
    place-items: center;
    border-radius: 50%;
    width: 30px;
    height: 30px;
    background: var(--selected);
    color: var(--accent);
    font-weight: 700;
  }
  .results {
    display: grid;
    max-height: 48vh;
    overflow: auto;
  }
  .results a {
    display: flex;
    gap: 12px;
    align-items: center;
    padding: 12px;
    border-radius: 10px;
    text-decoration: none;
    color: var(--text);
  }
  .results a:hover {
    background: var(--selected);
  }
  .content main {
    padding-top: 28px;
  }
  @media (max-width: 1340px) {
    .crumb {
      display: none;
    }
  }
  @media (max-width: 720px) {
    .avatar,
    .find kbd {
      display: none;
    }
    .meta {
      gap: 6px;
    }
    .content main {
      padding: 14px;
    }
  }
  @media (min-width: 52.01rem) {
    nav#sidebar {
      display: flex;
      flex-direction: column;
    }
  }
  nav#sidebar .brand,
  nav#sidebar .brand svg {
    color: var(--text);
  }
  nav#sidebar li a {
    min-height: 40px;
    font-weight: 500;
  }
  nav#sidebar li a :global(svg) {
    color: var(--accent);
  }
  .profile {
    margin: auto 16px 0;
    padding: 18px 0 0;
    border-top: 1px solid var(--border-soft);
    display: flex;
    align-items: center;
    gap: 10px;
    font-size: 14px;
    overflow-wrap: anywhere;
  }
  .profile small {
    display: block;
    color: var(--text-muted);
  }
  .content header {
    background: var(--bg);
    min-height: 68px;
  }
  .meta .find {
    background: var(--surface);
    border-radius: 32px;
    border: 1px solid var(--border-soft);
  }
  .meta .user .who,
  .meta .user .tag {
    display: none;
  }
  .meta .schema-meta {
    font-size: 11px;
  }
  .meta [data-testid='sign-out'] {
    border: none;
    background: transparent;
    font-size: 13px;
  }
  .bell {
    display: grid;
    place-items: center;
    color: var(--text);
    width: 32px;
    height: 34px;
  }
  .meta :global(.status.online) {
    font-size: 0;
    border: 0;
    padding: 0;
    gap: 0;
    background: none;
  }
  .meta .schema-meta {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }
  @media (min-width: 52.01rem) {
    .content .crumb {
      display: block;
    }
  }
  @media (max-width: 720px) {
    .content header {
      gap: 6px;
      padding: 8px;
    }
    .meta .find {
      padding: 7px 10px;
    }
    .meta [data-testid='sign-out'] {
      padding: 6px;
    }
    .meta .user {
      display: none;
    }
    .meta .bell {
      width: 22px;
    }
  }
</style>
