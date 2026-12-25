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
    /** One line under the title, wired with aria-describedby. */
    description?: string;
    /** Called on Escape, the close button, or `requestClose` from the footer. */
    onclose: () => void;
    size?: 'sm' | 'md' | 'lg';
    /** Hide the × button (for dialogs whose footer already has Cancel). */
    hideClose?: boolean;
    /** Escape and the close button. False keeps the dialog open until an action runs. */
    dismissible?: boolean;
    children?: Snippet;
    footer?: Snippet;
    testid?: string;
  }

  let {
    open,
    title,
    description,
    onclose,
    size = 'md',
    hideClose = false,
    dismissible = true,
    children,
    footer,
    testid
  }: Props = $props();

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
  aria-describedby={description ? `${uid}-desc` : undefined}
  data-testid={testid}
  oncancel={(e) => {
    if (!dismissible) e.preventDefault();
  }}
  onclose={() => {
    if (open) onclose();
  }}
>
  <div class="flex flex-none flex-col px-6 pt-6 pb-4">
    <div class="flex items-center gap-3">
      <h2 class="m-0 flex-1" id="{uid}-title">{title}</h2>
      {#if !hideClose && dismissible}
        <button type="button" class="-my-2 -mr-2 ml-0 grid size-11 flex-none place-items-center rounded-full border-0 bg-transparent p-0 hover:not-disabled:bg-line-soft" aria-label="Close" onclick={onclose}><Icon name="close" size={18} /></button>
      {/if}
    </div>
    {#if description}<p class="mx-0 mt-2 mb-0 text-muted" id="{uid}-desc">{description}</p>{/if}
  </div>
  <div class="min-h-0 flex-1 overflow-auto px-6 pb-3 [&_input]:max-w-full [&_p]:mx-0 [&_p]:mt-0 [&_p]:mb-3 [&_select]:max-w-full [&_textarea]:max-w-full">
    {@render children?.()}
  </div>
  {#if footer}
    <div class="footer flex flex-none flex-wrap justify-end gap-2 px-6 pt-3 pb-6">{@render footer()}</div>
  {/if}
</dialog>
