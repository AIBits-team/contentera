<script lang="ts">
  // Sample picture drawn in the site's own colors. Replaced once a library image is chosen.
  let { n = 0, label = '' }: { n?: number; label?: string } = $props();
</script>

<svg
  class="art site:block site:w-full site:h-full"
  viewBox="0 0 800 500"
  preserveAspectRatio="xMidYMid slice"
  role={label ? 'img' : undefined}
  aria-label={label || undefined}
  aria-hidden={label ? undefined : 'true'}
>
  <rect class="site:fill-soft" width="800" height="500" />
  {#if n % 4 === 0}
    <path class="site:fill-accent" d="M330 500V270a170 170 0 0 1 340 0v230z" />
    <path class="site:fill-pale" d="M420 500V330a80 80 0 0 1 160 0v170z" />
    <path class="site:fill-deep" d="M120 500l130-190 130 190z" />
  {:else if n % 4 === 1}
    <circle class="site:fill-accent" cx="300" cy="250" r="150" />
    <path class="site:fill-pale" d="M300 100a150 150 0 0 1 0 300z" />
    <path class="site:fill-deep" d="M520 500V180h150v320z" />
  {:else if n % 4 === 2}
    <path class="site:fill-deep" d="M0 500V360q200-110 400 0t400 0v140z" />
    <path class="site:fill-accent" d="M0 500v-70q200-90 400 0t400 0v70z" />
    <circle class="site:fill-pale" cx="560" cy="170" r="84" />
  {:else}
    <path class="site:fill-accent" d="M400 60l230 380H170z" />
    <path class="site:fill-pale" d="M400 210l138 230H262z" />
    <circle class="site:fill-deep" cx="640" cy="150" r="62" />
  {/if}
</svg>
