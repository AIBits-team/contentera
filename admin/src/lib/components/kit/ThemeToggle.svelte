<!-- System / light / dark switch, stored per browser. -->
<script lang="ts">
  import { THEME_CHOICES, theme, type ThemeChoice } from '#lib/stores/theme.svelte.ts';

  const labels: Record<ThemeChoice, string> = { system: 'System', light: 'Light', dark: 'Dark' };
  const uid = $props.id();
</script>

<span class="theme-toggle" title={labels[theme.choice] + ' theme'}>
  <svg
    aria-hidden="true"
    width="20"
    height="20"
    viewBox="0 0 24 24"
    fill="none"
    stroke="currentColor"
    stroke-width="1.7"
  >
    <path d="M20 15A9 9 0 0 1 9 4a9 9 0 1 0 11 11Z" />
  </svg>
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
  .theme-toggle {
    display: inline-grid;
    place-items: center;
    position: relative;
    width: 36px;
    height: 36px;
    flex: none;
    border-radius: 50%;
  }
  .theme-toggle:hover {
    background: var(--selected);
  }
  .theme-toggle:focus-within {
    outline: 2px solid var(--focus);
  }
  .theme-toggle select {
    position: absolute;
    inset: 0;
    opacity: 0;
    width: 100%;
    height: 100%;
    cursor: pointer;
  }
</style>
