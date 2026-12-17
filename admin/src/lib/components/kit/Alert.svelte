<!--
  An inline message block. `danger` and `warn` are announced at once (role alert); `info` and
  `ok` politely (role status). Give `ondismiss` to show a close button.
-->
<script lang="ts">
  import type { Snippet } from 'svelte';

  interface Props {
    tone?: 'info' | 'ok' | 'warn' | 'danger';
    title?: string;
    ondismiss?: () => void;
    /** Buttons shown at the end of the alert, e.g. "Retry". */
    actions?: Snippet;
    /** No outer margin, for grids and forms that space their children with gap. */
    flush?: boolean;
    children?: Snippet;
    testid?: string;
  }

  let { tone = 'info', title, ondismiss, actions, flush = false, children, testid }: Props = $props();
  const urgent = $derived(tone === 'danger' || tone === 'warn');
</script>

<div
  class="banner alert {tone === 'danger' ? 'err' : tone === 'info' ? '' : tone}"
  class:flush
  role={urgent ? 'alert' : 'status'}
  data-testid={testid}
>
  <div class="content">
    {#if title}<p class="title">{title}</p>{/if}
    {@render children?.()}
  </div>
  {#if actions}<div class="alert-actions">{@render actions()}</div>{/if}
  {#if ondismiss}
    <button type="button" class="close" aria-label="Dismiss" onclick={ondismiss}>×</button>
  {/if}
</div>

<style>
  .alert {
    display: flex;
    gap: var(--space-3);
    align-items: flex-start;
    flex-wrap: wrap;
  }
  .alert.flush {
    margin: 0;
  }
  .content {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .alert-actions {
    display: flex;
    gap: var(--space-2);
    align-items: center;
    flex-wrap: wrap;
  }
  .content :global(p) {
    margin: 0;
  }
  .content :global(p + p) {
    margin-top: var(--space-2);
  }
  .title {
    font-weight: var(--weight-strong);
  }
  .close {
    background: none;
    border: 0;
    color: inherit;
    padding: 0 var(--space-1);
    font-size: var(--text-lg);
    line-height: 1;
  }
  .close:hover:not(:disabled) {
    background: none;
    opacity: 0.75;
  }
</style>
