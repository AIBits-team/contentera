<!--
  A square button with an icon and no visible label. `label` is the accessible name and is never
  shown. Pass `pressed` for a toggle: the state is exposed with aria-pressed and drawn with a
  border and a fill, not colour alone.
-->
<script lang="ts">
  import type { HTMLButtonAttributes } from 'svelte/elements';
  import Icon from '../Icon.svelte';
  import type { IconName } from '../icons.ts';

  type Props = {
    icon: IconName;
    /** Accessible name. Required, never shown. */
    label: string;
    variant?: 'secondary' | 'flat';
    /** Set it for a toggle; leave it out for a plain action. */
    pressed?: boolean;
    iconSize?: number;
  } & Omit<HTMLButtonAttributes, 'children' | 'aria-label'>;

  let {
    icon,
    label,
    variant = 'secondary',
    pressed,
    iconSize = 20,
    type = 'button',
    disabled = false,
    class: extra = '',
    ...rest
  }: Props = $props();

  const classes = $derived(
    [
      'grid size-11 min-h-11 min-w-11 place-items-center p-0',
      variant === 'flat' ? 'border-transparent bg-transparent' : '',
      'aria-pressed:border-accent aria-pressed:bg-selected aria-pressed:text-link',
      extra
    ]
      .filter(Boolean)
      .join(' ')
  );
</script>

<button
  {type}
  class={classes}
  {disabled}
  aria-label={label}
  aria-pressed={pressed === undefined ? undefined : pressed}
  {...rest}><Icon name={icon} size={iconSize} /></button
>
