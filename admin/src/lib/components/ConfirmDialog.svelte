<!-- A yes/no question in a <Dialog>. Built on the kit; keep its API stable for existing screens. -->
<script lang="ts">
  import type { Snippet } from 'svelte';
  import Button from './kit/Button.svelte';
  import Dialog from './kit/Dialog.svelte';

  interface Props {
    open: boolean;
    title: string;
    confirmLabel?: string;
    /** Destructive action: red button, focus starts on Cancel. */
    danger?: boolean;
    busy?: boolean;
    onconfirm: () => void;
    oncancel: () => void;
    children?: Snippet;
  }

  let { open, title, confirmLabel = 'Confirm', danger = false, busy = false, onconfirm, oncancel, children }: Props =
    $props();
</script>

<Dialog {open} {title} onclose={oncancel} hideClose>
  {@render children?.()}
  {#snippet footer()}
    <!-- svelte-ignore a11y_autofocus -->
    <button type="button" onclick={oncancel} disabled={busy} autofocus={danger}>Cancel</button>
    <Button variant={danger ? 'danger' : 'primary'} onclick={onconfirm} {busy} data-testid="confirm-dialog-confirm"
      >{busy ? 'Working…' : confirmLabel}</Button
    >
  {/snippet}
</Dialog>
