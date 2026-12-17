<!-- System / light / dark switch, stored per browser. -->
<script lang="ts">
  import { THEME_CHOICES, theme, type ThemeChoice } from '#lib/stores/theme.svelte.ts';

  const labels: Record<ThemeChoice, string> = { system: 'System', light: 'Light', dark: 'Dark' };
  const uid = $props.id();
</script>

<span class="theme-toggle">
  <label for="{uid}-theme" class="visually-hidden">Colour theme</label>
  <select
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

<style>
  select {
    font-size: var(--text-sm);
    padding: var(--space-1) var(--space-2);
  }
</style>
