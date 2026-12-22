<!--
  A modal dialog on the native <dialog> element: focus is trapped and restored by the browser,
  Escape closes it, and the title names it. Put the buttons in `footer`.
-->
<script lang="ts">
  import type { Snippet } from 'svelte';
  import Icon from '../Icon.svelte';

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
      <button type="button" class="close" aria-label="Close" onclick={onclose}><Icon name="close" size={18} /></button>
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
    max-height: 90dvh;
    overflow: auto;
    padding: 0;
    border: 0;
    border-radius: var(--radius-dialog);
    background: var(--surface);
    color: var(--text);
    font-size: var(--text-md);
    box-shadow: var(--shadow-raised);
  }
  dialog.sm {
    max-width: min(24rem, calc(100vw - 2rem));
  }
  dialog.md {
    max-width: min(32.5rem, calc(100vw - 2rem));
  }
  dialog.lg {
    max-width: min(48rem, calc(100vw - 2rem));
  }
  dialog::backdrop {
    background: var(--backdrop);
    backdrop-filter: blur(5px);
  }
  .head {
    display: flex;
    align-items: center;
    gap: var(--space-3);
    padding: var(--space-5) var(--space-5) 0;
    margin-bottom: var(--space-4);
  }
  .head h2 {
    flex: 1;
    margin: 0;
  }
  .close {
    display: grid;
    place-items: center;
    flex: none;
    width: var(--hit-min);
    height: var(--hit-min);
    margin: -8px -8px -8px 0;
    padding: 0;
    border: 0;
    border-radius: 50%;
    background: none;
  }
  .body {
    padding: 0 var(--space-5) var(--space-3);
  }
  .body :global(p) {
    margin: 0 0 var(--space-3);
  }
  .body :global(input),
  .body :global(select),
  .body :global(textarea) {
    max-width: 100%;
  }
  .footer {
    display: flex;
    flex-wrap: wrap;
    justify-content: flex-end;
    gap: var(--space-2);
    padding: var(--space-3) var(--space-5) var(--space-5);
  }
</style>
