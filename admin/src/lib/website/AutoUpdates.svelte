<!-- When a live website updates by itself, for one place. -->
<script lang="ts">
  import { untrack } from 'svelte';
  import Alert from '../components/kit/Alert.svelte';
  import Button from '../components/kit/Button.svelte';
  import Dialog from '../components/kit/Dialog.svelte';
  import { rhythmNote, type Automatic, type Rhythm } from './publishing';

  let {
    auto,
    provider,
    where,
    pages,
    busy,
    error,
    save,
    close
  }: {
    auto?: Automatic;
    provider: string;
    where: string;
    /** How many pages are live. */
    pages: number;
    busy: boolean;
    error: string;
    save: (options: { on: boolean; when: Rhythm; zone: string }) => void;
    close: () => void;
  } = $props();

  let on = $state(untrack(() => auto?.on ?? false)),
    when = $state<Rhythm>(untrack(() => auto?.when ?? (provider === 'netlify' ? 'week' : 'soon')));
  const note = $derived(
    on
      ? rhythmNote(when, provider, where, pages)
      : {
          warn: false,
          text:
            'Visitors keep seeing the last version until you publish.' +
            (provider === 'netlify' ? ' Off at the start for Netlify, because every update uses credits.' : '')
        }
  );
  const choices: [Rhythm, string, string][] = [
    ['soon', 'Soon after a change', 'About 2 minutes after the last change, so several edits go out together.'],
    ['hour', 'Once an hour', 'Only if something changed.'],
    ['day', 'Once a day', 'At 06:00, only if something changed.'],
    ['week', 'Once a week', 'On Monday at 06:00, only if something changed.']
  ];
</script>

<Dialog open title="Automatic updates" onclose={close}>
  <div class="flex flex-col gap-4">
    <label class="flex cursor-pointer items-center gap-4 text-control">
      <span class="flex-1">
        <b class="font-label">Update by itself when content changes</b>
        <small class="block text-sm font-normal text-muted">New, changed and removed entries reach the website without a click.</small>
      </span>
      <input
        class="relative h-7.75 w-12.75 flex-none cursor-pointer appearance-none rounded-pill border-0 bg-[light-dark(#8e8e93,#6a6a70)] p-0 transition-[background] after:absolute after:top-0.5 after:left-0.5 after:size-6.75 after:rounded-full after:bg-white after:shadow-[0_1px_2px_rgb(0_0_0_/_0.3)] after:transition-transform checked:bg-accent checked:after:translate-x-5"
        type="checkbox"
        role="switch"
        bind:checked={on}
      />
    </label>
    <fieldset class="m-0 flex flex-col gap-3.5 border-0 border-t border-line-soft p-0 pt-4 disabled:opacity-60" disabled={!on}>
      <legend class="float-left mb-3.5 w-full p-0 font-label">When</legend>
      {#each choices as [key, title, help] (key)}
        <label class="flex gap-3 text-control text-fg">
          <input class="size-5 flex-none" type="radio" name="when" value={key} bind:group={when} />
          <span>{title}<small class="block text-sm font-normal text-muted">{help}</small></span>
        </label>
      {/each}
    </fieldset>
    <div class={['rounded-md px-4 py-3.5 text-sm', note.warn ? 'bg-warn-bg text-warn-fg' : 'bg-page text-fg-2']} aria-live="polite">{note.text}</div>
    <p class="m-0! text-sm text-muted">
      Updates use the design that is live now. Your unpublished edits stay in the draft, and outside code stays as you
      approved it.
    </p>
    {#if error}<Alert tone="danger" flush>{error}</Alert>{/if}
  </div>
  {#snippet footer()}
    <Button variant="link" disabled={busy} onclick={close}>Cancel</Button>
    <Button variant="primary" {busy} onclick={() => save({ on, when, zone: Intl.DateTimeFormat().resolvedOptions().timeZone })}>Save</Button>
  {/snippet}
</Dialog>
