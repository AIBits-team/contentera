<script lang="ts">
  let { label }: { label: string } = $props();
</script>

{#snippet icon(path: string)}<svg aria-hidden="true" viewBox="0 0 24 24" width="24" height="24">
    <path d={path} fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round" />
  </svg>{/snippet}

<dialog data-viewer aria-label={label}>
  <!-- The script fills in the picture that was pressed. -->
  <img alt="" />
  <div class="line">
    <button data-step="-1" aria-label="Previous picture">{@render icon('M15 5l-7 7 7 7')}</button>
    <span data-words aria-live="polite"></span>
    <button data-step="1" aria-label="Next picture">{@render icon('M9 5l7 7-7 7')}</button>
  </div>
  <button class="close" data-close aria-label="Close pictures">{@render icon('M6 6l12 12M18 6L6 18')}</button>
</dialog>

<style>
  dialog {
    width: 100vw;
    height: 100dvh;
    max-width: none;
    max-height: none;
    margin: 0;
    padding: 16px;
    box-sizing: border-box;
    border: 0;
    border-radius: 0;
    background: #0e0e10;
    color: #fff;
    /* The focus ring uses it and has to show on black. */
    --brand: #fff;
  }
  dialog[open] {
    display: grid;
    grid-template-rows: minmax(0, 1fr) auto;
    gap: 12px;
  }
  dialog img {
    width: 100%;
    height: 100%;
    aspect-ratio: auto;
    object-fit: contain;
    margin: 0;
    border-radius: 0;
  }
  .line {
    display: flex;
    align-items: center;
    justify-content: center;
    gap: 16px;
  }
  dialog button {
    display: grid;
    place-items: center;
    flex: none;
    width: 48px;
    height: 48px;
    min-height: 48px;
    padding: 0;
    border: 1px solid #ffffff66;
    border-radius: 50%;
    background: #0e0e10;
    color: #fff;
    cursor: pointer;
  }
  .close {
    position: absolute;
    top: 16px;
    right: 16px;
  }
</style>
