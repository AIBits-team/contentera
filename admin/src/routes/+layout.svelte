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
  import type { IconName } from '#lib/components/icons.ts';
  import Logo from '#lib/components/Logo.svelte';
  import Icon from '#lib/components/Icon.svelte';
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
      .concat([{ href: '/website', label: 'Website Studio', icon: 'website-studio' }])
      .concat(
        (live.schema?.collections ?? []).map((c) => ({
          label: c.name,
          href: '/content/' + c.name,
          icon: 'articles' as const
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

{#snippet links(title: string, items: { href: string; label: string; icon: IconName }[])}
  <h2 class="nav-title">{title || 'Workspace'}</h2>
  <ul>
    {#each items as item (item.href)}
      <li>
        <a href={item.href} aria-current={active(item.href) ? 'page' : undefined}>
          <Icon name={item.icon} active={active(item.href)} />{item.label}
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

{#if publicSite}
  <div id="main" tabindex="-1">{@render children()}</div>
{:else if path === '/website' && signedIn && auth.hasAppAccess}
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
        <Logo />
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
                    <Icon name="articles" active={isActivePath(href, path)} /><span class="name">{c.name}</span>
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

        <ul><li><a href="/website"><Icon name="website-studio" />Website Studio</a></li></ul>
        {#if auth.isAdmin}<ul>
            <li><a href="/?manage=1" aria-label="Manage data model"><Icon name="data-model" />Data model</a></li>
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

    {#if menuOpen}
      <button type="button" class="scrim" aria-label="Close navigation" onclick={() => (menuOpen = false)}></button>
    {/if}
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
          <span>{portal === 'user' ? 'Workspace' : 'Developer'}</span><Icon name="chevron-right" size={16} /><strong>
            {activeLabel}
          </strong>
        </div>
        <div class="meta">
          <button class="find" aria-keyshortcuts="Control+K Meta+K" onclick={search}>
            <Icon name="search" size={18} /><span>Search</span><kbd aria-hidden="true">⌘ K</kbd>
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
            <Icon name="bell" />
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
    <label class="finder">
      Pages and collections<input type="search" placeholder="Find a workspace page…" bind:value={query} />
    </label>
    <div class="results">
      {#each routes.filter((r) => r.label
          .toLowerCase()
          .includes(query.trim().toLowerCase())) as item (item.href)}
        <a href={item.href} onclick={() => (searching = false)}><Icon name={item.icon} />{item.label}</a>
      {:else}<p>No matching pages or collections.</p>{/each}
    </div>
  </Dialog>{/if}

<style>
  .app {
    display: grid;
    grid-template-columns: 15rem minmax(0, 1fr);
    min-height: 100dvh;
  }
  .content {
    display: flex;
    flex-direction: column;
    min-width: 0;
  }

  /* The writing studio takes the whole window in its focus and live modes. */
  .app:has(:global(.writing.focus)),
  .app:has(:global(.writing.live)) {
    grid-template-columns: minmax(0, 1fr);
  }
  .app:has(:global(.writing.focus)) nav,
  .app:has(:global(.writing.live)) nav,
  .app:has(:global(.writing.focus)) header,
  .app:has(:global(.writing.live)) header {
    display: none;
  }

  /* Sidebar */
  nav {
    position: sticky;
    top: 0;
    align-self: start;
    display: flex;
    flex-direction: column;
    height: 100dvh;
    overflow-y: auto;
    padding: 0 var(--space-4) var(--space-4);
    background: var(--surface);
    border-right: 1px solid var(--border-soft);
  }
  .brand {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding: 22px var(--space-2) 20px;
    font: var(--weight-bold) 22px var(--display-font);
    letter-spacing: -0.04em;
    color: var(--text);
    text-decoration: none;
  }
  .switch {
    display: flex;
    flex: none;
    gap: 4px;
    padding: 3px;
    border-radius: var(--radius-2);
    background: var(--surface-2);
  }
  .switch a {
    flex: 1;
    display: grid;
    place-items: center;
    min-height: 38px;
    border-radius: 9px;
    color: var(--text);
    font-size: var(--text-control);
    font-weight: 500;
    text-decoration: none;
  }
  .switch a[aria-current='true'] {
    background: var(--surface);
    color: var(--link);
    box-shadow: 0 1px 4px rgb(0 0 0 / 0.13);
  }
  .nav-title {
    margin: 20px var(--space-4) var(--space-2);
    font: 600 var(--text-sm) var(--font-sans);
    letter-spacing: 0;
    color: var(--text-muted);
  }
  nav ul {
    list-style: none;
    margin: 0;
    padding: 0;
  }
  nav li a {
    display: flex;
    align-items: center;
    gap: 12px;
    min-height: var(--hit-min);
    margin-bottom: 4px;
    padding: var(--space-2) 14px;
    border-radius: 10px;
    color: var(--text);
    font-size: var(--text-md);
    font-weight: 450;
    line-height: 1.25;
    letter-spacing: -0.015em;
    text-decoration: none;
    overflow-wrap: anywhere;
  }
  nav li a :global(svg) {
    color: var(--link);
  }
  nav li a:hover {
    background: var(--border-soft);
  }
  nav li a[aria-current='page'] {
    background: var(--selected);
    color: var(--link);
    font-weight: var(--weight-strong);
  }
  .name {
    display: inline-block;
  }
  .name::first-letter {
    text-transform: uppercase;
  }
  .small {
    margin: 0 var(--space-4);
    font-size: var(--text-sm);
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
    font-size: var(--text-control);
    font-weight: var(--weight-strong);
  }
  .profile {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    margin-top: auto;
    padding: var(--space-4) var(--space-2) 0;
    border-top: 1px solid var(--border-soft);
    font-size: var(--text-control);
    overflow-wrap: anywhere;
  }
  .profile small {
    display: block;
    color: var(--text-muted);
    font-size: var(--text-sm);
  }

  /* Header: the one translucent surface */
  header {
    position: sticky;
    top: 0;
    z-index: var(--z-sticky);
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-height: 68px;
    padding: var(--space-3) var(--page-pad);
    background: color-mix(in srgb, var(--bg) 82%, transparent);
    backdrop-filter: saturate(180%) blur(20px);
    border-bottom: 1px solid var(--border-soft);
    font-size: var(--text-control);
  }
  .menu-toggle {
    display: none;
  }
  .crumb {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    min-width: 0;
    color: var(--text-muted);
  }
  .crumb strong {
    color: var(--text);
    font-weight: var(--weight-strong);
  }
  .crumb strong::first-letter {
    text-transform: uppercase;
  }
  .meta {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    margin-left: auto;
  }
  .find {
    position: relative;
    display: flex;
    align-items: center;
    gap: 10px;
    margin-right: var(--space-2);
    color: var(--text-muted);
    border-radius: var(--radius-pill);
  }
  kbd {
    padding: 1px 5px;
    border: 1px solid var(--border);
    border-radius: 5px;
    font: var(--text-xs) var(--font-mono);
  }
  .bell {
    display: grid;
    place-items: center;
    width: var(--hit-min);
    height: var(--hit-min);
    border-radius: 50%;
    color: var(--text);
  }
  .bell:hover {
    background: var(--border-soft);
  }
  .meta .user .who,
  .meta .user .tag {
    display: none;
  }
  .meta [data-testid='sign-out'] {
    border-color: transparent;
    background: transparent;
    white-space: nowrap;
  }
  .meta [data-testid='sign-out']:hover {
    background: var(--border-soft);
  }
  /* A dot is enough while the server answers; trouble is written out. */
  .meta :global(.status.online) {
    gap: 0;
    padding: 0 var(--space-2);
    border: 0;
    background: none;
    font-size: 0;
  }
  .meta .schema-meta {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }

  main {
    width: 100%;
    min-width: 0;
    max-width: calc(1280px + 2 * var(--page-pad));
    margin: 0 auto;
    padding: var(--space-5) var(--page-pad) 48px;
  }
  main:focus {
    outline: none;
  }
  main.bare {
    max-width: 30rem;
    padding-top: var(--space-6);
  }
  main.guided {
    max-width: none;
    margin: 0;
    padding: 0;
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
    min-height: 0;
    margin-left: var(--space-3);
    padding: 2px var(--space-3);
    font-size: var(--text-sm);
  }
  .offline-bar {
    background: var(--danger-bg);
    color: var(--danger-fg);
  }

  .finder {
    display: grid;
    gap: var(--space-2);
  }
  .finder input {
    width: 100%;
  }
  .results {
    display: grid;
    max-height: 48vh;
    margin-top: var(--space-3);
    overflow: auto;
  }
  .results a {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    min-height: var(--hit-min);
    padding: 0 var(--space-3);
    border-radius: 10px;
    color: var(--text);
    text-decoration: none;
  }
  .results a :global(svg) {
    color: var(--link);
  }
  .results a:hover {
    background: var(--selected);
  }

  @media (max-width: 1000px) {
    .app {
      grid-template-columns: minmax(0, 1fr);
    }
    .menu-toggle {
      display: block;
    }
    nav {
      display: none;
      position: fixed;
      inset: 0 auto 0 0;
      z-index: var(--z-drawer);
      width: 15rem;
      padding-top: 76px;
    }
    nav.open {
      display: flex;
    }
    /* The header, with the button that closes the menu, stays above the open menu. */
    nav.open ~ .content header {
      z-index: calc(var(--z-drawer) + 1);
    }
    .scrim {
      position: fixed;
      inset: 0;
      z-index: calc(var(--z-drawer) - 1);
      width: 100%;
      border: 0;
      border-radius: 0;
      background: var(--backdrop);
    }
    .scrim:hover:not(:disabled),
    .scrim:active:not(:disabled) {
      background: var(--backdrop);
      transform: none;
    }
  }
  @media (min-width: 1000.01px) {
    .scrim {
      display: none;
    }
  }
  @media (max-width: 640px) {
    .crumb,
    .user,
    .find kbd {
      display: none;
    }
    /* Out of sight, still the button's name */
    .find span {
      position: absolute;
      width: 1px;
      height: 1px;
      overflow: hidden;
      clip-path: inset(50%);
    }
    header {
      gap: var(--space-1);
      padding-inline: var(--space-4);
    }
    .meta {
      gap: 0;
    }
    .find {
      margin: 0;
      padding: 0 12px;
      border-color: transparent;
      background: transparent;
      color: var(--text);
    }
    main {
      padding-inline: var(--space-4);
    }
  }
</style>
