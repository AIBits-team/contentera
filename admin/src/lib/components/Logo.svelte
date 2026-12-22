<!-- The Contentera mark. Every screen uses this one; static/favicon.svg draws the same shape. -->
<script lang="ts">
  let { size = 30 }: { size?: number } = $props();
</script>

<svg class="logo" width={size} height={size} viewBox="0 0 32 32" aria-hidden="true" fill="currentColor">
  <path d="M29 9A15 15 0 1 0 29 23L22 19A7 7 0 1 1 22 13Z" /><circle cx="27" cy="16" r="3" />
</svg>

<style>
  .logo {
    display: block;
    flex: none;
  }
</style>
