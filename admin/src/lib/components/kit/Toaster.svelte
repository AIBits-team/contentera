<!-- Renders the toast store. Mounted once, in the root layout. -->
<script lang="ts">
  import Icon from '../Icon.svelte';
  import { toasts } from '#lib/stores/toasts.svelte.ts';
  const GLYPH = { info: 'info', ok: 'check-circle', warn: 'warning', danger: 'x-circle' } as const;
  const TEXT = { info: 'text-link', ok: 'text-ok-fg', warn: 'text-warn-fg', danger: 'text-danger-fg' } as const;
</script>

<div class="pointer-events-none fixed right-4 bottom-[calc(16px_+_var(--bottom-bar,0px))] z-1000 grid w-[min(24rem,calc(100vw_-_2_*_16px))] gap-2" aria-live="polite" aria-relevant="additions" data-testid="toaster">
  {#each toasts.items as t (t.id)}
    <div class="pointer-events-auto flex items-start gap-3 rounded-md border border-line-soft bg-panel px-4 py-3 text-md text-fg shadow-raised" role={t.tone === 'danger' ? 'alert' : undefined} data-testid="toast" data-tone={t.tone}>
      <span class="pt-px {TEXT[t.tone]}"><Icon name={GLYPH[t.tone]} /></span>
      <span class="min-w-0 flex-1 wrap-anywhere">{t.message}</span>
      <button type="button" class="-my-1 -mr-2 ml-0 grid min-h-8 w-8 place-items-center border-0 bg-transparent p-0 text-muted hover:not-disabled:bg-line-soft" aria-label="Dismiss notification" onclick={() => toasts.dismiss(t.id)}
        ><Icon name="close" size={16} /></button
      >
    </div>
  {/each}
</div>
