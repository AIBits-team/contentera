<script lang="ts">
  import { live } from '#lib/stores/live.svelte.ts';

  const labels = { checking: 'Checking…', online: 'Connected', offline: 'Unreachable' } as const;
  const DOT = { checking: 'bg-muted', online: 'bg-ok-fg', offline: 'bg-danger-fg' } as const;
</script>

<span
  class="px-3 py-1 rounded-[999px] border border-line gap-2 inline-flex items-center text-sm bg-panel status {live.connection}"
  role="status"
  title={live.healthError ?? 'GET /health ok'}
  data-testid="connection-status"
>
  <span class="size-[0.6rem] rounded-[50%] {DOT[live.connection]}" aria-hidden="true"></span>
  {labels[live.connection]}
</span>
