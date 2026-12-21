<!--
  A modal dialog on the native <dialog> element: focus is trapped and restored by the browser,
  Escape closes it, and the title names it. Put the buttons in `footer`.
-->
<script lang="ts">
  import type { Snippet } from 'svelte';

  interface Props {
    open: boolean;
    title: string;
    /** Called on Escape, the close button, or `requestClose` from the footer. */
    onclose: () => void;
    size?: 'sm' | 'md' | 'lg';
    /** Hide the × button (for dialogs whose footer already has Cancel). */
    hideClose?: boolean;
    children?: Snippet;
    footer?: Snippet;
    testid?: string;
  }

  let { open, title, onclose, size = 'md', hideClose = false, children, footer, testid }: Props = $props();

  const uid = $props.id();
  let dialog = $state<HTMLDialogElement>();

  $effect(() => {
    if (!dialog) return;
    if (open && !dialog.open) {
      // jsdom (component tests) has no showModal.
      if (typeof dialog.showModal === 'function') dialog.showModal();
      else dialog.setAttribute('open', '');
    } else if (!open && dialog.open) {
      if (typeof dialog.close === 'function') dialog.close();
      else dialog.removeAttribute('open');
    }
  });
</script>

<dialog
  bind:this={dialog}
  class={size}
  aria-labelledby="{uid}-title"
  data-testid={testid}
  onclose={() => {
    if (open) onclose();
  }}
>
  <div class="head">
    <h2 id="{uid}-title">{title}</h2>
    {#if !hideClose}
      <button type="button" class="close" aria-label="Close" onclick={onclose}>×</button>
    {/if}
  </div>
  <div class="body">
    {@render children?.()}
  </div>
  {#if footer}
    <div class="footer">{@render footer()}</div>
  {/if}
</dialog>

<style>
  dialog {
    width: 100%;
    padding: 0;
    border: 1px solid var(--border);
    border-radius: var(--radius-2);
    background: var(--surface);
    color: var(--text);
    box-shadow: var(--shadow);
  }
  dialog.sm {
    max-width: min(24rem, calc(100vw - 2rem));
  }
  dialog.md {
    max-width: min(32rem, calc(100vw - 2rem));
  }
  dialog.lg {
    max-width: min(48rem, calc(100vw - 2rem));
  }
  dialog::backdrop {
    background: var(--backdrop);
  }
  .head {
    display: flex;
    align-items: flex-start;
    gap: var(--space-3);
    padding: var(--space-5) var(--space-5) 0;
  }
  .head h2 {
    flex: 1;
    margin: 0 0 var(--space-3);
  }
  .close {
    border: 0;
    background: none;
    padding: 0 var(--space-1);
    font-size: var(--text-lg);
    line-height: 1;
    color: var(--text-muted);
  }
  .body {
    padding: 0 var(--space-5) var(--space-3);
  }
  .body :global(p) {
    margin: 0 0 var(--space-3);
  }
  .footer {
    display: flex;
    justify-content: flex-end;
    gap: var(--space-3);
    padding: var(--space-3) var(--space-5) var(--space-4);
  }
  dialog {
    border-radius: 22px;
    border: 1px solid var(--border-soft);
    box-shadow: 0 24px 80px #0003;
    max-height: 90dvh;
    overflow: auto;
  }
  dialog::backdrop {
    background: rgb(0 0 0 / 0.36);
    backdrop-filter: blur(4px);
  }
  .head {
    align-items: center;
    margin-bottom: 18px;
  }
  .head h2 {
    margin: 0;
    font-size: 20px;
    letter-spacing: -0.035em;
  }
  .head .close {
    border-radius: 50%;
    background: var(--surface-2);
    width: 32px;
    height: 32px;
    flex: none;
    color: var(--text);
  }
  .body :global(input:not([type='checkbox'], [type='radio'], [type='color'], [type='range'])),
  .body :global(select),
  .body :global(textarea) {
    background: var(--surface-2);
    border-color: var(--border-soft);
    border-radius: 10px;
    max-width: 100%;
  }
</style>
