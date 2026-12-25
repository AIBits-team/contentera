<!-- A short status label. The tone adds colour; the text must carry the meaning on its own. -->
<script lang="ts">
  import type { Snippet } from 'svelte';
  import Icon from '../Icon.svelte';
  import type { IconName } from '../icons.ts';

  let {
    tone = 'neutral',
    icon,
    children
  }: { tone?: 'neutral' | 'ok' | 'warn' | 'danger' | 'info'; icon?: IconName; children: Snippet } = $props();
</script>

<span class="tag {tone === 'neutral' ? '' : tone} {icon ? 'inline-flex items-center gap-1' : ''}"
  >{#if icon}<Icon name={icon} size={16} />{/if}{@render children()}</span
>
