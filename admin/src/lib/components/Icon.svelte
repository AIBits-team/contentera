<!-- One icon of the Contentera set. Decorative: the text or aria-label beside it carries the meaning. -->
<script lang="ts">
  import { ACTIVE, ICONS, type IconName } from './icons.ts';

  let { name, size = 20, active = false }: { name: IconName; size?: number; active?: boolean } = $props();
  const filled = $derived(active ? ACTIVE[name] : undefined);
</script>

<svg
  class="icon"
  width={size}
  height={size}
  viewBox="0 0 24 24"
  aria-hidden="true"
  focusable="false"
  fill="none"
  stroke="currentColor"
  stroke-width={filled ? 2 : 1.75}
  stroke-linecap="round"
  stroke-linejoin="round"
>
  <!-- eslint-disable-next-line svelte/no-at-html-tags -- drawings from icons.ts, never user input -->
  {@html filled ?? ICONS[name]}
</svg>

<style>
  .icon {
    display: block;
    flex: none;
  }
</style>
