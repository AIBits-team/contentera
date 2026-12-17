<!-- A short status label. The tone adds colour; the text must carry the meaning on its own. -->
<script lang="ts">
  import type { Snippet } from 'svelte';

  let { tone = 'neutral', children }: { tone?: 'neutral' | 'ok' | 'warn' | 'danger' | 'info'; children: Snippet } =
    $props();
</script>

<span class="tag {tone === 'neutral' ? '' : tone}">{@render children()}</span>
