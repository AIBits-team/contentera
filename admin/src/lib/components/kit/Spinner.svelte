<!-- A small loading indicator with a text alternative. Motion stops with reduced motion. -->
<script lang="ts">
  let { label = 'Loading', size = 'md' }: { label?: string; size?: 'sm' | 'md' } = $props();
</script>

<span class="inline-flex align-middle" role="status"><span class="rounded-[50%] border-2 border-x-line border-t-link border-b-line animate-spin {size === 'sm' ? 'size-3.5' : 'size-5'}" aria-hidden="true"></span><span class="sr-only">{label}</span></span>
