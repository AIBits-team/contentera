<!--
  A full-width row: leading chip, title, subtitle, and a trailing chevron or badge. The whole row is
  one control with one accessible name, so nothing interactive belongs inside it.
-->
<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { HTMLAnchorAttributes, HTMLButtonAttributes } from 'svelte/elements';
  import Icon from '../Icon.svelte';

  type Props = {
    title: string;
    subtitle?: string;
    /** Avatar or icon chip, 40px. */
    leading?: Snippet;
    trailing?: 'chevron' | 'badge' | 'none';
    /** Shown before the chevron when trailing is "badge". */
    badge?: Snippet;
    href?: string;
  } & Omit<HTMLButtonAttributes, 'children' | 'title'> &
    Omit<HTMLAnchorAttributes, 'children' | 'title' | 'type'>;

  let { title, subtitle, leading, trailing = 'chevron', badge, href, class: extra = '', ...rest }: Props = $props();

  const classes = $derived(
    [
      'group flex w-full items-center gap-4 border-0 border-t border-line-soft bg-transparent px-0 py-4 text-left text-md text-fg no-underline hover:bg-row',
      extra
    ]
      .filter(Boolean)
      .join(' ')
  );
</script>

{#snippet body()}
  {#if leading}<span class="flex-none">{@render leading()}</span>{/if}
  <span class="min-w-0 flex-1">
    <span class="block font-label wrap-anywhere">{title}</span>
    {#if subtitle}<span class="block text-sm text-muted">{subtitle}</span>{/if}
  </span>
  {#if trailing === 'badge' && badge}<span class="flex-none">{@render badge()}</span>{/if}
  {#if trailing !== 'none'}
    <span class="flex-none opacity-60 transition-transform group-hover:translate-x-[3px]" aria-hidden="true"
      ><Icon name="chevron-right" size={16} /></span
    >
  {/if}
{/snippet}

{#if href}
  <a {href} class={classes} {...rest as HTMLAnchorAttributes}>{@render body()}</a>
{:else}
  <button type="button" class={classes} {...rest as HTMLButtonAttributes}>{@render body()}</button>
{/if}
