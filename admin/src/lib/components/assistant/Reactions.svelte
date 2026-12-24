<!-- React to a reply with an emoji. One reaction for each reply; the same one again takes it back. -->
<script lang="ts">
  import { REACTIONS, reactionName } from '#lib/agent/dialogue.ts';
  import { t } from '#lib/overview.ts';

  let { value, onpick }: { value?: string; onpick: (emoji: string) => void } = $props();
  let open = $state(false);
  let toggle = $state<HTMLButtonElement>();

  function pick(emoji: string) {
    open = false;
    onpick(emoji);
    toggle?.focus();
  }
</script>

<svelte:window onkeydown={(e) => { if (open && e.key === 'Escape') { open = false; toggle?.focus(); } }} />

<div class={['mt-1 flex flex-wrap items-center gap-1', !value && '-ml-3']} data-testid="reactions">
  <button
    type="button"
    class={['small min-w-11', value ? 'bg-selected text-card' : 'link']}
    aria-expanded={open}
    aria-label={value ? `${t('Your reaction')}: ${reactionName(value)}. ${t('Change')}` : t('React to this reply')}
    bind:this={toggle}
    onclick={() => (open = !open)}
    data-testid="react">{value ?? t('React')}</button
  >
  {#if open}
    <div class="flex flex-wrap gap-0.5 rounded-pill border border-line-soft bg-panel px-1 shadow-card" role="group" aria-label={t('Choose a reaction')}>
      {#each REACTIONS as r (r.emoji)}
        <button type="button" class="grid size-11 place-items-center border-0 bg-transparent p-0 text-lg" aria-label={r.name} title={r.name} aria-pressed={value === r.emoji} onclick={() => pick(r.emoji)}>{r.emoji}</button>
      {/each}
    </div>
  {/if}
</div>
