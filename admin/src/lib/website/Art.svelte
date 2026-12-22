<script lang="ts">
  // Sample picture drawn in the site's own colors. Replaced once a library image is chosen.
  let { n = 0, label = '' }: { n?: number; label?: string } = $props();
</script>

<svg
  class="art"
  viewBox="0 0 800 500"
  preserveAspectRatio="xMidYMid slice"
  role={label ? 'img' : undefined}
  aria-label={label || undefined}
  aria-hidden={label ? undefined : 'true'}
>
  <rect class="soft" width="800" height="500" />
  {#if n % 4 === 0}
    <path class="main" d="M330 500V270a170 170 0 0 1 340 0v230z" />
    <path class="pale" d="M420 500V330a80 80 0 0 1 160 0v170z" />
    <path class="deep" d="M120 500l130-190 130 190z" />
  {:else if n % 4 === 1}
    <circle class="main" cx="300" cy="250" r="150" />
    <path class="pale" d="M300 100a150 150 0 0 1 0 300z" />
    <path class="deep" d="M520 500V180h150v320z" />
  {:else if n % 4 === 2}
    <path class="deep" d="M0 500V360q200-110 400 0t400 0v140z" />
    <path class="main" d="M0 500v-70q200-90 400 0t400 0v70z" />
    <circle class="pale" cx="560" cy="170" r="84" />
  {:else}
    <path class="main" d="M400 60l230 380H170z" />
    <path class="pale" d="M400 210l138 230H262z" />
    <circle class="deep" cx="640" cy="150" r="62" />
  {/if}
</svg>

<style>
  .art {
    display: block;
    width: 100%;
    height: 100%;
  }
  .soft {
    fill: color-mix(in srgb, var(--accent) 16%, var(--paper));
  }
  .main {
    fill: var(--accent);
  }
  .deep {
    fill: color-mix(in srgb, var(--accent) 45%, var(--ink-base));
  }
  .pale {
    fill: color-mix(in srgb, var(--accent) 40%, var(--paper));
  }
</style>
