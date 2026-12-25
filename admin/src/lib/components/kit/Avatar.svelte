<!--
  A round chip that stands for a person (initials on an accent tint) or an item (an icon on the
  selected fill). Decorative when the name is written next to it; give `label` when it stands alone.
-->
<script lang="ts">
  import Icon from '../Icon.svelte';
  import type { IconName } from '../icons.ts';

  interface Props {
    /** One or two characters. Use `icon` instead for an item. */
    initials?: string;
    icon?: IconName;
    tone?: 'accent' | 'item';
    /** Accessible name. Omit when the name is written next to the avatar. */
    label?: string;
  }

  let { initials, icon, tone = 'accent', label }: Props = $props();

  const classes = $derived(
    ['grid size-10 flex-none place-items-center rounded-full text-sm font-semibold', tone === 'item' ? 'bg-selected text-link' : '']
      .filter(Boolean)
      .join(' ')
  );
</script>

<span
  class={classes}
  style={tone === 'accent'
    ? 'background: color-mix(in srgb, var(--color-accent) 14%, var(--color-panel)); color: var(--color-link)'
    : undefined}
  role={label ? 'img' : undefined}
  aria-label={label}
  aria-hidden={label ? undefined : 'true'}
  >{#if icon}<Icon name={icon} size={18} />{:else}{initials}{/if}</span
>
