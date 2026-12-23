<!-- System / light / dark switch, stored per browser. -->
<script lang="ts">
  import Icon from '../Icon.svelte';
  import { THEME_CHOICES, theme, type ThemeChoice } from '#lib/stores/theme.svelte.ts';

  const labels: Record<ThemeChoice, string> = { system: 'System', light: 'Light', dark: 'Dark' };
  const uid = $props.id();
</script>

<span class="relative inline-grid size-11 flex-none place-items-center rounded-full focus-within:outline-2 focus-within:outline-link hover:bg-line-soft" title={labels[theme.choice] + ' theme'}>
  <Icon name={theme.choice === 'light' ? 'sun' : 'moon'} />
  <label for="{uid}-theme" class="sr-only">Colour theme</label>
  <select class="absolute inset-0 size-full cursor-pointer px-2 py-1 text-sm opacity-0"
    id="{uid}-theme"
    value={theme.choice}
    data-testid="theme-toggle"
    onchange={(e) => theme.set((e.currentTarget as HTMLSelectElement).value as ThemeChoice)}
  >
    {#each THEME_CHOICES as c (c)}
      <option value={c}>{labels[c]} theme</option>
    {/each}
  </select>
</span>
