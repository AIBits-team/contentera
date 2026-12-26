<script lang="ts">
  import Logo from '#lib/components/Logo.svelte';
  import Icon from '#lib/components/Icon.svelte';
  import Showcase from './Showcase.svelte';
  import { theme } from '#lib/stores/theme.svelte.ts';
  let mode = $state<'member'|'agent'|'recover'>('member');
  function switchMode(next: typeof mode) {
    password = '';
    reveal = false;
    error = null;
    mode = next;
  }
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

  const labelClass = 'mx-0 mt-5 mb-2 block text-control font-label text-fg';
  const controlClass =
    'relative text-muted [&>svg]:pointer-events-none [&>svg]:absolute [&>svg]:top-3.75 [&>svg]:left-3.75';
</script>

<svelte:head>
  <title>Sign in · Contentera admin</title>
</svelte:head>

<div class="relative grid min-h-dvh grid-cols-[50%_50%] bg-panel p-4 text-md text-fg max-[850px]:block max-[850px]:p-0">
  <div class="absolute top-12.25 left-14 z-1 flex items-center gap-2.5 text-[23px] font-semibold tracking-heading text-ink-text max-[850px]:top-6.5 max-[850px]:left-6 max-[850px]:text-lg max-[850px]:text-fg">
    <Logo size={32} />Contentera
  </div>
  <Showcase />
  <div class="relative grid min-h-145 place-items-center px-8 py-19.5 max-[850px]:min-h-dvh max-[850px]:px-6 max-[850px]:pt-27.5 max-[850px]:pb-20">
    <button class="absolute top-5.5 right-6.5 inline-flex size-11 items-center justify-center gap-2.5 rounded-full border border-line-soft p-0 max-[850px]:right-5.5"
      id="theme"
      type="button"
      aria-label={dark ? 'Switch to light theme' : 'Switch to dark theme'}
      onclick={() => theme.set(dark ? 'light' : 'dark')}
    >
      {#if dark}<Icon name="sun" size={18} />{:else}<Icon name="moon" size={18} />{/if}
    </button>
    <section class="w-[min(100%,394px)] min-w-0">
      <h1 class="m-0">{mode==='recover'?'Recover access':mode==='agent'?'Connect an agent':'Welcome back'}</h1>
      <p class="mx-0 mt-2.5 mb-5 text-muted">{mode==='agent'?'Agents use their own token to connect through an API or MCP client.':mode==='recover'?'Your workspace administrator can help you get back in.':'Sign in to your Contentera dashboard.'}</p>
      {#if mode!=='recover'}
        <div class="mb-5 grid grid-cols-2 gap-1 rounded-lg bg-page p-1" role="group" aria-label="Access method">
          <button disabled={busy} aria-pressed={mode==='member'} class="border-0 {mode==='member'?'bg-panel shadow-card':'bg-transparent text-muted'}" onclick={()=>switchMode('member')}>Member</button>
          <button disabled={busy} aria-pressed={mode==='agent'} class="border-0 {mode==='agent'?'bg-panel shadow-card':'bg-transparent text-muted'}" onclick={()=>switchMode('agent')}>Agent token</button>
        </div>
      {/if}
      {#if mode==='agent'}
        <section class="rounded-lg border border-line p-5">
          <h2 class="mt-0 text-lg">Set up a client</h2>
          <ol class="grid gap-3 pl-5">
            <li>Sign in as an administrator and open Developer → Agents.</li>
            <li>Choose an agent and open Tokens. Issue one token per client.</li>
            <li>Store the token in the client’s secret settings. Revoke unused tokens in Agents.</li>
          </ol>
          <small class="text-muted">Never enter an agent token as a dashboard password.</small>
        </section>
        <button class="primary mt-5 w-full" onclick={()=>switchMode('member')}>Sign in as a member</button>
      {:else if mode==='recover'}
        <div class="rounded-lg border border-line p-5">
          <h2 class="mt-0 text-lg">Ask for a password reset</h2>
          <p>Contact your administrator through your usual team channel. Give them your workspace and the email address you use to sign in.</p>
          <p class="mb-0 text-muted">Never share your current password or an agent token.</p>
        </div>
        <button class="primary mt-5 w-full" onclick={()=>switchMode('member')}>Back to sign in</button>
      {:else}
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
          <label class={labelClass} for="login-email">Email</label>
          <div class={controlClass}>
            <Icon name="user" size={18} /><input class="h-12.5 w-full rounded-md bg-page px-11.5 py-0 text-fg placeholder:text-muted"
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
          <label class={labelClass} for="login-password">Password</label>
          <div class={controlClass}>
            <Icon name="lock" size={18} /><input class="placeholder:text-muted [&[type]]:h-12.5 [&[type]]:w-full [&[type]]:rounded-md [&[type]]:bg-page [&[type]]:px-11.5 [&[type]]:py-0 [&[type]]:text-fg"
              placeholder="Enter your password"
              id="login-password"
              type={reveal ? 'text' : 'password'}
              name="password"
              autocomplete="current-password"
              required
              bind:value={password}
              aria-describedby={error ? 'login-error' : undefined}
            />
            <button class="absolute top-1 right-1 inline-flex size-10.5 items-center justify-center gap-2.5 border-0 bg-transparent p-0 text-muted hover:bg-page" id="eye" type="button" onclick={() => (reveal = !reveal)}>
              <span class="absolute size-px overflow-hidden [clip-path:inset(50%)]">{reveal ? 'Hide password' : 'Show password'}</span><Icon name="eye" size={20} />
            </button>
          </div>
        </div>

        <div class="[&:not(:empty)]:mt-3.5" aria-live="polite" id="login-error">
          {#if error}
            <Alert tone="danger" testid="login-error">
              {error}
              {#if locked}
                <span data-testid="login-wait">Try again in {wait} s.</span>
              {/if}
            </Alert>
          {/if}
        </div>

        <button type="submit" class="primary mx-0 mt-6.5 mb-5 inline-flex h-12.5 w-full items-center justify-center gap-2.5 p-0" disabled={busy || locked} data-testid="login-submit">
          {busy ? 'Signing in…' : locked ? `Wait ${wait} s` : 'Sign in'}{#if !busy && !locked}<Icon name="chevron-right" size={18} />{/if}
        </button>
      </form>
      <button class="link w-full" type="button" disabled={busy} onclick={()=>switchMode('recover')}>Forgot password?</button>
      {#if demo}
        <div class="mt-6 text-sm wrap-anywhere" data-testid="mock-credentials">
          <p class="text-muted">Mock mode demo accounts:</p>
          <ul class="mx-0 mt-2 mb-0 list-none p-0">
            <li>
              <button type="button" class="link inline min-h-6 p-0 [font-size:inherit]" onclick={() => fill('admin')}>Administrator</button>
              <code>{demo.admin.email}</code> / <code>{demo.admin.password}</code>
            </li>
            <li>
              <button type="button" class="link inline min-h-6 p-0 [font-size:inherit]" onclick={() => fill('editor')}>Editor</button>
              <code>{demo.editor.email}</code> / <code>{demo.editor.password}</code>
            </li>
            <li>
              <button type="button" class="link inline min-h-6 p-0 [font-size:inherit]" onclick={() => fill('reviewer')}>Reviewer</button>
              <code>{demo.reviewer.email}</code> / <code>{demo.reviewer.password}</code>
            </li>
          </ul>
        </div>
      {/if}
      {/if}
    </section>
  </div>
</div>
