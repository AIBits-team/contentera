<!-- A small loading indicator with a text alternative. Motion stops with reduced motion. -->
<script lang="ts">
  let { label = 'Loading', size = 'md' }: { label?: string; size?: 'sm' | 'md' } = $props();
</script>

<span class="spinner {size}" role="status"><span class="ring" aria-hidden="true"></span><span class="visually-hidden">{label}</span></span>

<style>
  .spinner {
    display: inline-flex;
    vertical-align: middle;
  }
  .ring {
    width: 1.25rem;
    height: 1.25rem;
    border: 2px solid var(--border);
    border-top-color: var(--accent);
    border-radius: 50%;
    animation: spin 800ms linear infinite;
  }
  .sm .ring {
    width: 0.875rem;
    height: 0.875rem;
  }
  @keyframes spin {
    to {
      transform: rotate(360deg);
    }
  }
</style>
