<!-- Renders the toast store. Mounted once, in the root layout. -->
<script lang="ts">
  import { toasts } from '#lib/stores/toasts.svelte.ts';
</script>

<div class="toaster" aria-live="polite" aria-relevant="additions" data-testid="toaster">
  {#each toasts.items as t (t.id)}
    <div class="toast {t.tone}" role={t.tone === 'danger' ? 'alert' : undefined} data-testid="toast" data-tone={t.tone}>
      <span class="message">{t.message}</span>
      <button type="button" class="close" aria-label="Dismiss notification" onclick={() => toasts.dismiss(t.id)}
        >×</button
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
    border: 1px solid var(--border);
    background: var(--surface);
    color: var(--text);
    box-shadow: var(--shadow);
    border-left: 4px solid var(--info-fg);
  }
  .toast.ok {
    border-left-color: var(--ok-fg);
  }
  .toast.warn {
    border-left-color: var(--warn-fg);
  }
  .toast.danger {
    border-left-color: var(--danger-fg);
  }
  .message {
    flex: 1;
    min-width: 0;
    overflow-wrap: anywhere;
  }
  .close {
    border: 0;
    background: none;
    padding: 0 var(--space-1);
    line-height: 1.5;
    color: var(--text-muted);
  }
</style>
