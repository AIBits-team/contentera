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

  const WIDTH = {
    sm: 'max-w-[min(24rem,calc(100vw_-_2rem))]',
    md: 'max-w-[min(32.5rem,calc(100vw_-_2rem))]',
    lg: 'max-w-[min(48rem,calc(100vw_-_2rem))]'
  };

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
  class={['max-h-[90dvh] w-full flex-col overflow-hidden rounded-xl open:flex border-0 bg-panel p-0 text-md text-fg shadow-raised backdrop:bg-scrim backdrop:[backdrop-filter:blur(5px)]', WIDTH[size]]}
  aria-labelledby="{uid}-title"
  data-testid={testid}
  onclose={() => {
    if (open) onclose();
  }}
>
  <div class="flex flex-none items-center gap-3 px-6 pt-6 pb-4">
    <h2 class="m-0 flex-1" id="{uid}-title">{title}</h2>
    {#if !hideClose}
      <button type="button" class="-my-2 -mr-2 ml-0 grid size-11 flex-none place-items-center rounded-full border-0 bg-transparent p-0 hover:not-disabled:bg-line-soft" aria-label="Close" onclick={onclose}><Icon name="close" size={18} /></button>
    {/if}
  </div>
  <div class="min-h-0 flex-1 overflow-auto px-6 pb-3 [&_input]:max-w-full [&_p]:mx-0 [&_p]:mt-0 [&_p]:mb-3 [&_select]:max-w-full [&_textarea]:max-w-full">
    {@render children?.()}
  </div>
  {#if footer}
    <div class="footer flex flex-none flex-wrap justify-end gap-2 px-6 pt-3 pb-6">{@render footer()}</div>
  {/if}
</dialog>
