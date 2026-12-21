<script lang="ts">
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
    <svg viewBox="0 0 24 24">
      <path d="M19 5a9.5 9.5 0 1 0 0 14" /><circle
        cx="12"
        cy="12"
        r="3.2"
        fill="currentColor"
        stroke="none"
      />
    </svg>Contentera
  </div>
  <Showcase />
  <div class="panel">
    <button
      id="theme"
      type="button"
      aria-label={dark ? 'Switch to light theme' : 'Switch to dark theme'}
      onclick={() => theme.set(dark ? 'light' : 'dark')}
    >
      {#if dark}<svg viewBox="0 0 24 24">
          <circle cx="12" cy="12" r="4" /><path
            d="M12 2V4M12 20V22M2 12H4M20 12H22M5 5L6.5 6.5M17.5 17.5L19 19M19 5L17.5 6.5M6.5 17.5L5 19"
          />
        </svg>{:else}<svg viewBox="0 0 24 24">
          <path d="M20 14A9 9 0 0 1 10 4a9 9 0 1 0 10 10Z" />
        </svg>{/if}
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
            <svg viewBox="0 0 24 24">
              <rect x="2" y="4" width="20" height="16" rx="3" /><path d="M3 6L12 13L21 6" />
            </svg><input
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
            <svg viewBox="0 0 24 24">
              <rect x="4" y="10" width="16" height="12" rx="3" /><path
                d="M7 10V7a5 5 0 0 1 10 0V10M12 15V17"
              />
            </svg><input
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
              <span class="sr">{reveal ? 'Hide password' : 'Show password'}</span><svg
                viewBox="0 0 24 24"
              >
                <path d="M2 12Q12 -3 22 12Q12 27 2 12Z" /><circle cx="12" cy="12" r="3" /><path
                  id="slash"
                  d="M3 3L21 21"
                  opacity={reveal ? 1 : 0}
                />
              </svg>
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
          {busy ? 'Signing in…' : locked ? `Wait ${wait} s` : 'Sign in'}{#if !busy && !locked}<svg
              viewBox="0 0 24 24"
            >
              <path d="M4 12H20M13 5L20 12L13 19" />
            </svg>{/if}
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
    font: 15px/1.5 var(--font-sans);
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
    font-weight: 750;
    letter-spacing: -0.9px;
    color: white;
    z-index: 1;
  }
  svg {
    width: 19px;
    height: 19px;
    fill: none;
    stroke: currentColor;
    stroke-width: 1.8;
    stroke-linecap: round;
    stroke-linejoin: round;
    vertical-align: middle;
  }
  .brand svg {
    width: 32px;
    height: 32px;
    stroke-width: 3.4;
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
    font-size: 36px;
    letter-spacing: -1.55px;
    margin: 0;
    line-height: 1.2;
  }
  .intro {
    color: var(--text-muted);
    margin: 10px 0 32px;
  }
  .control {
    position: relative;
    color: var(--text-muted);
  }
  .control > svg {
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
    border-radius: 10px;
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
    width: 40px;
    height: 40px;
    border: 1px solid var(--border);
    border-radius: 50%;
  }
  label {
    color: var(--text);
    font-size: 14px;
    font-weight: 600;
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
    background: var(--accent);
    color: var(--accent-contrast);
    width: 100%;
    font-weight: 650;
    height: 50px;
    margin: 26px 0 20px;
    border-radius: 10px;
  }
  details {
    text-align: center;
    font-size: 14px;
    color: var(--text-muted);
  }
  summary {
    color: var(--accent);
    cursor: pointer;
    list-style: none;
    font-weight: 550;
  }
  summary::-webkit-details-marker {
    display: none;
  }
  details div {
    padding: 12px;
    background: var(--bg);
    border-radius: 10px;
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
    padding-left: 18px;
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
      color: var(--accent);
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
    h1 {
      font-size: 32px;
    }
  }
</style>
