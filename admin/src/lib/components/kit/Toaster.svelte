<!-- Renders the toast store. Mounted once, in the root layout. -->
<script lang="ts">
  import Icon from '../Icon.svelte';
  import { toasts } from '#lib/stores/toasts.svelte.ts';
  const GLYPH = { info: 'info', ok: 'check-circle', warn: 'warning', danger: 'x-circle' } as const;
</script>

<div class="toaster" aria-live="polite" aria-relevant="additions" data-testid="toaster">
  {#each toasts.items as t (t.id)}
    <div class="toast {t.tone}" role={t.tone === 'danger' ? 'alert' : undefined} data-testid="toast" data-tone={t.tone}>
      <span class="glyph"><Icon name={GLYPH[t.tone]} /></span>
      <span class="message">{t.message}</span>
      <button type="button" class="close" aria-label="Dismiss notification" onclick={() => toasts.dismiss(t.id)}
        ><Icon name="close" size={16} /></button
      >
    </div>
  {/each}
</div>

<style>
  .toaster {
    position: fixed;
    right: var(--space-4);
    bottom: calc(var(--space-4) + var(--bottom-bar, 0px));
    z-index: var(--z-toast);
    display: grid;
    gap: var(--space-2);
    width: min(24rem, calc(100vw - 2 * var(--space-4)));
    pointer-events: none;
  }
  .toast {
    pointer-events: auto;
    display: flex;
    align-items: flex-start;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-4);
    border-radius: var(--radius-2);
    border: 1px solid var(--border-soft);
    background: var(--surface);
    color: var(--text);
    font-size: var(--text-md);
    box-shadow: var(--shadow-raised);
  }
  .glyph {
    padding-top: 1px;
    color: var(--link);
  }
  .ok .glyph {
    color: var(--ok-fg);
  }
  .warn .glyph {
    color: var(--warn-fg);
  }
  .danger .glyph {
    color: var(--danger-fg);
  }
  .message {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .close {
    border: 0;
    background: none;
    display: grid;
    place-items: center;
    width: 32px;
    min-height: 32px;
    margin: -4px -8px -4px 0;
    padding: 0;
    color: var(--text-muted);
  }
</style>
