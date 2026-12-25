<!-- A theme draft that waits for a person: what it has, and what to do with it. -->
<script lang="ts">
  import { onMount } from 'svelte';
  import Alert from '../components/kit/Alert.svelte';
  import Button from '../components/kit/Button.svelte';
  import Dialog from '../components/kit/Dialog.svelte';
  import Spinner from '../components/kit/Spinner.svelte';
  import { checkDraft, installDraft, openDraft, placeOf, removeDraft, where, type Draft } from './drafts';
  import { hardToRead } from './themeauthor';
  import ThemeFact from './ThemeFact.svelte';
  import { count, dayOf, listed, partsOf, type ThemeCard } from './themes';

  let { draft: first, admin, open, installed, removed, close }: {
    draft: Draft;
    admin: boolean;
    /** Opens the workshop, with the code or only to try the theme. */
    open: (code: boolean) => void;
    installed: (card: ThemeCard) => void;
    removed: () => void;
    close: () => void;
  } = $props();
  // svelte-ignore state_referenced_locally (the dialog is about one draft)
  let draft = $state.raw(first),
    card = $state.raw<ThemeCard>(),
    error = $state(''),
    busy = $state(false),
    sure = $state(false);
  const parts = $derived(card && partsOf(card));
  const hard = $derived(card ? hardToRead(card) : []);
  const scripts = $derived(Object.values(card?.scripts ?? {}));
  const day = $derived(draft.at.slice(0, 10));
  const words = (e: unknown) => {
    const place = placeOf(e);
    return (e instanceof Error ? e.message : String(e)) + (place ? ' ' + where(place) + '.' : '');
  };
  onMount(async () => {
    try {
      // The newest state, because an agent may still work on it.
      draft = (await openDraft(draft.id)).draft;
      card = (await checkDraft(draft.id)).theme;
    } catch (e) {
      error = words(e);
    }
  });
  async function act(job: () => Promise<void>) {
    busy = true;
    error = '';
    try {
      await job();
    } catch (e) {
      error = words(e);
    } finally {
      busy = false;
    }
  }
</script>

{#snippet tag()}<span class="tag ok flex-none">Checked</span>{/snippet}
<Dialog open title={sure ? 'Delete this draft?' : draft.name + ' ' + draft.version} onclose={() => !busy && close()}>
  {#if sure}<p>{draft.name} and its files are gone then. You cannot undo this.</p>
  {:else}
    <p>
      {draft.agent ? draft.agent.name + ' made this theme for ' + (draft.by || 'you') : (draft.by || 'Somebody') + ' works on this theme'}. The last change was on {dayOf(day)}.
      {#if draft.agent}{draft.ready ? 'Look at it before you install it.' : 'The agent did not say yet that it is ready.'}{/if}
    </p>
    {#if draft.ready && draft.ready !== 'Ready'}<blockquote class="mx-0 mt-0 mb-3 rounded-md bg-page px-3.5 py-3 text-sm wrap-anywhere">{draft.ready}</blockquote>{/if}
    {#if parts}
      <ul class="m-0 list-none p-0">
        <ThemeFact
          icon="check" tone="ok"
          title={[parts.drawn.length && count(parts.drawn.length, 'own design'), parts.extra.length && count(parts.extra.length, 'extra section')].filter(Boolean).join(', ') || 'A look for the standard design'}
          text={parts.extra.length ? listed(parts.extra) + ', in your widget library' : parts.drawn.length ? listed(parts.drawn) : 'Colors, fonts and shapes'}
        >{@render tag()}</ThemeFact>
        {#if hard.length}<ThemeFact icon="warning" title="Some colors are hard to read" text={listed(hard) + '.'} />
        {:else}<ThemeFact icon="check" tone="ok" title={'Readable colors' + (card!.colors.dark ? ' in light and dark' : '')} text="Text and main color have enough contrast on the paper">{@render tag()}</ThemeFact>{/if}
        <ThemeFact icon="settings" title={scripts.length ? count(scripts.length, 'script') + ' for visitors' : 'No scripts for visitors'} text={scripts.length ? listed(scripts.map((s) => s.label)) + '. You decide for each website if they may run' : 'Nothing runs in their browser'} />
      </ul>
    {:else if !error}<div class="flex items-center gap-2.5 py-4" role="status"><Spinner />Checking the theme...</div>{/if}
  {/if}
  {#if error}<Alert tone="danger" flush>{error}</Alert>{/if}
  {#if !sure}<Button variant="link" class="mt-1 px-0!" disabled={busy} onclick={() => (sure = true)}>Delete this draft</Button>{/if}
  {#snippet footer()}
    {#if sure}
      <Button variant="link" disabled={busy} onclick={() => (sure = false)}>Cancel</Button>
      <Button variant="danger" {busy} onclick={() => act(async () => { await removeDraft(draft.id); removed(); })}>Delete</Button>
    {:else}
      <Button variant="link" disabled={busy} onclick={() => open(true)}>Open in the workshop</Button>
      <Button disabled={!card || busy} onclick={() => open(false)}>Try on my pages</Button>
      {#if admin}<Button variant="primary" {busy} busyLabel="Installing" disabled={!card} onclick={() => act(async () => installed(await installDraft(draft)))}>Install</Button>{/if}
    {/if}
  {/snippet}
</Dialog>
