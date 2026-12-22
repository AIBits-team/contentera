<script lang="ts">
  import Logo from '#lib/components/Logo.svelte';
  import Icon from '#lib/components/Icon.svelte';
  import Showcase from './Showcase.svelte';
  import { theme } from '#lib/stores/theme.svelte.ts';
  let reveal = $state(false);
  let systemDark = $state(false);
  const dark = $derived(theme.choice === 'dark' || (theme.choice === 'system' && systemDark));
  onMount(() => {
    const media = window.matchMedia('(prefers-color-scheme: dark)');
    const sync = () => {
      systemDark = media.matches;
    };
    sync();
    media.addEventListener('change', sync);
    return () => media.removeEventListener('change', sync);
  });
  import Alert from '#lib/components/kit/Alert.svelte';
  import { onDestroy, onMount } from 'svelte';
  import {
    ApiError,
    RateLimitedError,
    describeError,
    mockCredentials,
    NetworkError
  } from '#lib/api/index.ts';
  import { auth } from '#lib/stores/auth.svelte.ts';

  let email = $state('');
  let password = $state('');
  let busy = $state(false);
  let error = $state<string | null>(null);
  /** Seconds left of a 429 lockout (0 = not locked). */
  let wait = $state(0);
  let timer: ReturnType<typeof setInterval> | null = null;
  let emailInput = $state<HTMLInputElement>();
  let demo = $state<Awaited<ReturnType<typeof mockCredentials>>>(null);

  onMount(async () => {
    demo = await mockCredentials();
    emailInput?.focus();
  });

  const locked = $derived(wait > 0);

  function startCountdown(seconds: number) {
    wait = seconds;
    if (timer) clearInterval(timer);
    timer = setInterval(() => {
      wait -= 1;
      if (wait <= 0) {
        wait = 0;
        if (timer) clearInterval(timer);
        timer = null;
        error = null;
      }
    }, 1000);
  }

  onDestroy(() => {
    if (timer) clearInterval(timer);
  });

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    if (busy || locked) return;
    error = null;
    busy = true;
    try {
      await auth.login(email.trim(), password);
      // The route guard in the layout takes it from here.
    } catch (e) {
      password = '';
      reveal = false;
      if (e instanceof RateLimitedError) {
        startCountdown(e.retryAfter);
        error = 'Too many failed attempts.';
      } else if (e instanceof ApiError && e.status === 401) {
        error = 'Wrong email or password.';
      } else if (e instanceof NetworkError) {
        error = `Cannot reach the server. ${describeError(e)}`;
      } else {
        error = describeError(e);
      }
    } finally {
      busy = false;
    }
  }

  function fill(who: 'admin' | 'editor' | 'reviewer') {
    if (!demo) return;
    reveal = false;
    email = demo[who].email;
    password = demo[who].password;
  }
</script>

<svelte:head>
  <title>Sign in · Contentera admin</title>
</svelte:head>

<div class="login">
  <div class="brand">
    <Logo size={32} />Contentera
  </div>
  <Showcase />
  <div class="panel">
    <button
      id="theme"
      type="button"
      aria-label={dark ? 'Switch to light theme' : 'Switch to dark theme'}
      onclick={() => theme.set(dark ? 'light' : 'dark')}
    >
      {#if dark}<Icon name="sun" size={18} />{:else}<Icon name="moon" size={18} />{/if}
    </button>
    <section>
      <h1>Welcome back</h1>
      <p class="intro">Sign in to your Contentera dashboard.</p>

      {#if auth.notice}
        <Alert tone="warn" testid="login-notice">{auth.notice}</Alert>
      {/if}
      {#if auth.bootError}
        <Alert tone="danger">
          <p>Could not reach the backend to resume your session: {auth.bootError}</p>
          <button type="button" onclick={() => auth.bootstrap(true)}>Try again</button>
        </Alert>
      {/if}

      <form onsubmit={submit}>
        <div class="field">
          <label for="login-email">Email</label>
          <div class="control">
            <Icon name="user" size={18} /><input
              placeholder="you@example.com"
              id="login-email"
              type="email"
              name="email"
              autocomplete="username"
              required
              bind:value={email}
              bind:this={emailInput}
            />
          </div>
        </div>
        <div class="field">
          <label for="login-password">Password</label>
          <div class="control">
            <Icon name="lock" size={18} /><input
              placeholder="Enter your password"
              id="login-password"
              type={reveal ? 'text' : 'password'}
              name="password"
              autocomplete="current-password"
              required
              bind:value={password}
              aria-describedby={error ? 'login-error' : undefined}
            />
            <button id="eye" type="button" onclick={() => (reveal = !reveal)}>
              <span class="sr">{reveal ? 'Hide password' : 'Show password'}</span><Icon name="eye" size={20} />
            </button>
          </div>
        </div>

        <div aria-live="polite" id="login-error">
          {#if error}
            <Alert tone="danger" testid="login-error">
              {error}
              {#if locked}
                <span data-testid="login-wait">Try again in {wait} s.</span>
              {/if}
            </Alert>
          {/if}
        </div>

        <button type="submit" class="primary" disabled={busy || locked} data-testid="login-submit">
          {busy ? 'Signing in…' : locked ? `Wait ${wait} s` : 'Sign in'}{#if !busy && !locked}<Icon name="chevron-right" size={18} />{/if}
        </button>
      </form>
      <details>
        <summary>Need help signing in?</summary>
        <div>
          Use the email your team invited you with. If you forgot your password, contact your workspace
          administrator.
        </div>
      </details>

      {#if demo}
        <div class="demo" data-testid="mock-credentials">
          <p class="muted">Mock mode demo accounts:</p>
          <ul>
            <li>
              <button type="button" class="link" onclick={() => fill('admin')}>Administrator</button>
              <code>{demo.admin.email}</code> / <code>{demo.admin.password}</code>
            </li>
            <li>
              <button type="button" class="link" onclick={() => fill('editor')}>Editor</button>
              <code>{demo.editor.email}</code> / <code>{demo.editor.password}</code>
            </li>
            <li>
              <button type="button" class="link" onclick={() => fill('reviewer')}>Reviewer</button>
              <code>{demo.reviewer.email}</code> / <code>{demo.reviewer.password}</code>
            </li>
          </ul>
        </div>
      {/if}
    </section>
  </div>
</div>

<style>
  .login {
    margin: 0;
    background: var(--surface);
    color: var(--text);
    font-size: var(--text-md);
    position: relative;
    min-height: 100dvh;
    display: grid;
    grid-template-columns: 50% 50%;
    padding: 16px;
  }

  .brand {
    display: flex;
    align-items: center;
    gap: 10px;
    position: absolute;
    left: 56px;
    top: 49px;
    font-size: 23px;
    font-weight: var(--weight-strong);
    letter-spacing: var(--tracking-heading);
    color: var(--ink-text);
    z-index: 1;
  }
  .panel {
    display: grid;
    place-items: center;
    position: relative;
    min-height: 580px;
    padding: 78px 32px;
  }
  section {
    width: min(100%, 394px);
  }
  h1 {
    margin: 0;
  }
  .intro {
    color: var(--text-muted);
    margin: 10px 0 32px;
  }
  .control {
    position: relative;
    color: var(--text-muted);
  }
  .control > :global(svg) {
    position: absolute;
    left: 15px;
    top: 15px;
    pointer-events: none;
  }
  .control input[type][id] {
    background: var(--bg);
    color: var(--text);
    width: 100%;
    height: 50px;
    padding: 0 46px;
    border-radius: var(--radius-2);
  }
  input::placeholder {
    color: var(--text-muted);
  }
  #eye,
  #theme,
  .primary {
    display: inline-flex;
    align-items: center;
    justify-content: center;
    gap: 10px;
    padding: 0;
  }
  #eye {
    background: transparent;
    border: 0;
    color: var(--text-muted);
  }
  #eye:hover {
    background: var(--surface-2);
  }
  .sr {
    position: absolute;
    width: 1px;
    height: 1px;
    overflow: hidden;
    clip-path: inset(50%);
  }
  #theme {
    position: absolute;
    top: 22px;
    right: 26px;
    width: var(--hit-min);
    height: var(--hit-min);
    border: 1px solid var(--border-soft);
    border-radius: 50%;
  }
  label {
    color: var(--text);
    font-size: 14px;
    font-weight: var(--weight-medium);
    display: block;
    margin: 20px 0 8px;
  }
  #eye {
    position: absolute;
    right: 4px;
    top: 4px;
    width: 42px;
    height: 42px;
  }
  .primary {
    width: 100%;
    height: 50px;
    margin: 26px 0 20px;
  }
  details {
    text-align: center;
    font-size: 14px;
    color: var(--text-muted);
  }
  summary {
    color: var(--link);
    cursor: pointer;
    list-style: none;
    font-weight: var(--weight-medium);
  }
  summary::-webkit-details-marker {
    display: none;
  }
  details div {
    padding: 12px;
    background: var(--bg);
    border-radius: var(--radius-2);
    margin-top: 12px;
  }

  #login-error:not(:empty) {
    margin-top: 14px;
  }
  .demo {
    margin-top: 24px;
    font-size: 13px;
    overflow-wrap: anywhere;
  }
  .demo ul {
    list-style: none;
    margin: 8px 0 0;
    padding: 0;
  }
  .demo .link {
    display: inline;
    min-height: 24px;
    padding: 0;
    font-size: inherit;
  }
  section {
    min-width: 0;
  }
  @media (max-width: 850px) {
    .login {
      display: block;
      padding: 0;
    }
    .brand {
      color: var(--text);
      left: 24px;
      top: 26px;
      font-size: 21px;
    }
    .panel {
      min-height: 100dvh;
      padding: 110px 24px 80px;
    }
    #theme {
      right: 22px;
    }
  }
</style>
