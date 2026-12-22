<!-- The Contentera mark: an open ring with an accent dot. Every screen uses this one; static/favicon.svg draws the same shape. -->
<script lang="ts">
  let { size = 30 }: { size?: number } = $props();
</script>

<svg class="logo" width={size} height={size} viewBox="192 192 640 640" aria-hidden="true">
  <path
    d="M659.8 335.8A230 230 0 1 0 659.8 688.2"
    fill="none"
    stroke="currentColor"
    stroke-width="96"
    stroke-linecap="round"
  /><circle cx="730" cy="512" r="58" fill="var(--icon-accent)" />
</svg>

<style>
  .logo {
    display: block;
    flex: none;
  }
</style>
