<!--
  An inline message block. `danger` and `warn` are announced at once (role alert); `info` and
  `ok` politely (role status). Give `ondismiss` to show a close button.
-->
<script lang="ts">
  import type { Snippet } from 'svelte';
  import Icon from '../Icon.svelte';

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
  const GLYPH = { info: 'info', ok: 'check-circle', warn: 'warning', danger: 'x-circle' } as const;
</script>

<div
  class="banner alert {tone === 'danger' ? 'err' : tone === 'info' ? '' : tone}"
  class:flush
  role={urgent ? 'alert' : 'status'}
  data-testid={testid}
>
  <span class="glyph"><Icon name={GLYPH[tone]} /></span>
  <div class="content">
    {#if title}<p class="title">{title}</p>{/if}
    {@render children?.()}
  </div>
  {#if actions}<div class="alert-actions">{@render actions()}</div>{/if}
  {#if ondismiss}
    <button type="button" class="close" aria-label="Dismiss" onclick={ondismiss}><Icon name="close" size={16} /></button>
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
  .glyph {
    padding-top: 1px;
    --icon-accent: currentColor;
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
    display: grid;
    place-items: center;
    width: 32px;
    min-height: 32px;
    margin: -4px -8px -4px 0;
    padding: 0;
  }
  .close:hover:not(:disabled) {
    background: none;
    opacity: 0.75;
  }
</style>
