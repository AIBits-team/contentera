<script lang="ts">
  import { live } from '#lib/stores/live.svelte.ts';
</script>

{#if live.change}
  <div class="fixed right-6 bottom-[calc(24px_+_var(--bottom-bar,0px))] z-10 flex items-center gap-4 rounded-md bg-info-bg px-4 py-3 text-md text-info-fg shadow-raised" role="status" aria-live="polite" data-testid="version-banner">
    <span>
      Schema changed: version <strong>{live.change.from}</strong> to
      <strong>{live.change.to}</strong>.
    </span>
    <button type="button" onclick={() => live.dismiss()}>Dismiss</button>
  </div>
{/if}
