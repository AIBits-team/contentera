<script lang="ts">
  let { label }: { label: string } = $props();

  const buttonClass =
    'grid size-12 min-h-12 flex-none cursor-pointer place-items-center rounded-full border border-[#ffffff66] bg-[#0e0e10] p-0 text-white hover:not-disabled:bg-line-soft';
</script>

{#snippet icon(path: string)}<svg aria-hidden="true" viewBox="0 0 24 24" width="24" height="24">
    <path d={path} fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" />
  </svg>{/snippet}

<dialog class="m-0 box-border h-dvh max-h-none w-[100vw] max-w-none rounded-none border-0 bg-[#0e0e10] p-4 text-white [--brand:#fff] open:grid open:grid-rows-[minmax(0,1fr)_auto] open:gap-3" data-viewer aria-label={label}>
  <!-- The script fills in the picture that was pressed. -->
  <img class="m-0 aspect-[auto] size-full rounded-none object-contain" alt="" />
  <div class="flex items-center justify-center gap-4">
    <button class={buttonClass} data-step="-1" aria-label="Previous picture">{@render icon('M15 5l-7 7 7 7')}</button>
    <span data-words aria-live="polite"></span>
    <button class={buttonClass} data-step="1" aria-label="Next picture">{@render icon('M9 5l7 7-7 7')}</button>
  </div>
  <button class="absolute top-4 right-4 grid size-12 min-h-12 flex-none cursor-pointer place-items-center rounded-full border border-[#ffffff66] bg-[#0e0e10] p-0 text-white hover:not-disabled:bg-line-soft" data-close aria-label="Close pictures">{@render icon('M6 6l12 12M18 6L6 18')}</button>
</dialog>
