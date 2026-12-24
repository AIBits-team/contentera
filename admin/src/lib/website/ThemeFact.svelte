<!-- One line of a theme dialog: an icon, what is true, and what that means. -->
<script lang="ts">
  import type { Snippet } from 'svelte';
  import Icon from '../components/Icon.svelte';
  import type { IconName } from '../components/icons.ts';
  let { icon, title, text, tone = 'plain', children }: { icon: IconName; title: string; text: string; tone?: 'plain' | 'ok'; children?: Snippet } = $props();
</script>

<li class="flex items-start gap-3 border-t border-line-soft py-3 first:border-t-0">
  <span class={['flex-none pt-0.5', tone === 'ok' && 'text-ok-fg [--color-icon-accent:currentColor]']}><Icon name={icon} size={20} /></span>
  <span class="min-w-0 flex-1 wrap-anywhere">
    <b class="block text-md font-label text-fg">{title}</b>
    <span class="block text-sm text-muted">{text}</span>
  </span>
  {@render children?.()}
</li>
