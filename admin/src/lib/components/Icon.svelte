<!-- One icon of the Contentera set. Decorative unless `label` gives it a name. -->
<script lang="ts">
  import { ACTIVE, ICONS, type IconName } from './icons.ts';

  let {
    name,
    size = 20,
    active = false,
    label
  }: { name: IconName; size?: number; active?: boolean; label?: string } = $props();
  const filled = $derived(active ? ACTIVE[name] : undefined);
</script>

<svg
  class="icon block flex-none"
  width={size}
  height={size}
  viewBox="0 0 24 24"
  role={label ? 'img' : undefined}
  aria-label={label}
  aria-hidden={label ? undefined : 'true'}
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
