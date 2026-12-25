<!--
  A side panel for detail that keeps the page visible. On the native <dialog> element, so the page
  behind is inert, focus stays inside and returns to the trigger, and the content scrolls while the
  title and the actions stay in place.
-->
<script lang="ts">
  import type { Snippet } from 'svelte';
  import Icon from '../Icon.svelte';

  interface Props {
    open: boolean;
    title: string;
    /** Called on Escape or the close button. */
    onclose: () => void;
    /** One line under the title, wired with aria-describedby. */
    description?: string;
    /** End is for detail, start for navigation and pickers. */
    side?: 'start' | 'end';
    /** Escape and the close button. False keeps the drawer open until an action runs. */
    dismissible?: boolean;
    children?: Snippet;
    actions?: Snippet;
    testid?: string;
  }

  let {
    open,
    title,
    onclose,
    description,
    side = 'end',
    dismissible = true,
    children,
    actions,
    testid
  }: Props = $props();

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
  class={[
    'fixed inset-y-0 m-0 h-dvh max-h-none w-[min(420px,94vw)] max-w-none flex-col overflow-hidden border-0 bg-panel p-0 text-md text-fg shadow-raised open:flex',
    side === 'start' ? 'left-0 right-auto open:animate-drawer-start' : 'right-0 left-auto open:animate-drawer',
    'backdrop:bg-scrim backdrop:[backdrop-filter:blur(5px)]'
  ]}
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
  <div class="flex flex-none flex-col px-5 pt-5">
    <div class="flex items-center gap-3">
      <h2 class="m-0 flex-1" id="{uid}-title">{title}</h2>
      {#if dismissible}
        <button type="button" class="-my-2 -mr-2 ml-0 grid size-11 flex-none place-items-center rounded-full border-0 bg-transparent p-0 hover:not-disabled:bg-line-soft" aria-label="Close" onclick={onclose}><Icon name="close" size={18} /></button>
      {/if}
    </div>
    {#if description}<p class="mx-0 mt-2 mb-0 text-muted" id="{uid}-desc">{description}</p>{/if}
  </div>
  <div class="min-h-0 flex-1 overflow-auto px-5 py-4 [&_input]:max-w-full [&_p]:mx-0 [&_p]:mt-0 [&_p]:mb-3 [&_select]:max-w-full [&_textarea]:max-w-full">
    {@render children?.()}
  </div>
  {#if actions}
    <div class="flex flex-none flex-wrap justify-end gap-2 border-t border-line-soft px-5 py-4">{@render actions()}</div>
  {/if}
</dialog>
