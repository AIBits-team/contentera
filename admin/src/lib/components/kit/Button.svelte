<!--
  A button, or a link styled as one when `href` is set. Variants and sizes map to the shared
  classes in styles/base.css. `busy` keeps the width, disables the button and says so to screen readers.
-->
<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { HTMLAnchorAttributes, HTMLButtonAttributes } from 'svelte/elements';
  import Icon from '../Icon.svelte';
  import type { IconName } from '../icons.ts';
  import Spinner from './Spinner.svelte';

  type Variant = 'default' | 'primary' | 'danger' | 'link';

  type Props = {
    variant?: Variant;
    size?: 'md' | 'sm';
    busy?: boolean;
    /** Text for screen readers while busy (default "Working"). */
    busyLabel?: string;
    /** Leading icon. Decorative: the label carries the meaning. Hidden while busy. */
    icon?: IconName;
    iconSize?: number;
    href?: string;
    children: Snippet;
  } & Omit<HTMLButtonAttributes, 'children'> &
    Omit<HTMLAnchorAttributes, 'children' | 'type'>;

  let {
    variant = 'default',
    size = 'md',
    busy = false,
    busyLabel = 'Working',
    icon,
    iconSize = 17,
    href,
    type = 'button',
    disabled = false,
    class: extra = '',
    children,
    ...rest
  }: Props = $props();

  const classes = $derived(
    [variant === 'default' ? '' : variant, size === 'sm' ? 'small' : '', busy ? 'inline-flex items-center gap-2' : '', extra]
      .filter(Boolean)
      .join(' ')
  );
</script>

{#if href}
  <a
    {href}
    class="button {classes}"
    {...rest as HTMLAnchorAttributes}
    >{#if icon}<Icon name={icon} size={iconSize} />{/if}{@render children()}</a
  >
{:else}
  <button
    {type}
    class={classes || undefined}
    disabled={disabled || busy}
    aria-busy={busy || undefined}
    {...rest as HTMLButtonAttributes}
  >
    {#if busy}<Spinner size="sm" label={busyLabel} />{:else if icon}<Icon name={icon} size={iconSize} />{/if}
    {@render children()}
  </button>
{/if}
