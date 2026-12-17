<!--
  A button, or a link styled as one when `href` is set. Variants and sizes map to the shared
  classes in base.css. `busy` keeps the width, disables the button and says so to screen readers.
-->
<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { HTMLAnchorAttributes, HTMLButtonAttributes } from 'svelte/elements';
  import Spinner from './Spinner.svelte';

  type Variant = 'default' | 'primary' | 'danger' | 'link';

  type Props = {
    variant?: Variant;
    size?: 'md' | 'sm';
    busy?: boolean;
    /** Text for screen readers while busy (default "Working"). */
    busyLabel?: string;
    href?: string;
    children: Snippet;
  } & Omit<HTMLButtonAttributes, 'children'> &
    Omit<HTMLAnchorAttributes, 'children' | 'type'>;

  let {
    variant = 'default',
    size = 'md',
    busy = false,
    busyLabel = 'Working',
    href,
    type = 'button',
    disabled = false,
    class: extra = '',
    children,
    ...rest
  }: Props = $props();

  const classes = $derived(
    [variant === 'default' ? '' : variant, size === 'sm' ? 'small' : '', busy ? 'busy' : '', extra]
      .filter(Boolean)
      .join(' ')
  );
</script>

{#if href}
  <a
    {href}
    class="button {classes}"
    {...rest as HTMLAnchorAttributes}>{@render children()}</a
  >
{:else}
  <button
    {type}
    class={classes || undefined}
    disabled={disabled || busy}
    aria-busy={busy || undefined}
    {...rest as HTMLButtonAttributes}
  >
    {#if busy}<Spinner size="sm" label={busyLabel} />{/if}
    {@render children()}
  </button>
{/if}

<style>
  button.busy {
    display: inline-flex;
    align-items: center;
    gap: var(--space-2);
  }
</style>
