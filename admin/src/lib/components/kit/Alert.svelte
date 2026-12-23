<!--
  An inline message block. `danger` and `warn` are announced at once (role alert); `info` and
  `ok` politely (role status). Give `ondismiss` to show a close button.
-->
<script lang="ts">
  import type { Snippet } from 'svelte';
  import Icon from '../Icon.svelte';

  interface Props {
    tone?: 'info' | 'ok' | 'warn' | 'danger';
    title?: string;
    ondismiss?: () => void;
    /** Buttons shown at the end of the alert, e.g. "Retry". */
    actions?: Snippet;
    /** No outer margin, for grids and forms that space their children with gap. */
    flush?: boolean;
    children?: Snippet;
    testid?: string;
  }

  let { tone = 'info', title, ondismiss, actions, flush = false, children, testid }: Props = $props();
  const urgent = $derived(tone === 'danger' || tone === 'warn');
  const GLYPH = { info: 'info', ok: 'check-circle', warn: 'warning', danger: 'x-circle' } as const;
</script>

<div
  class="gap-3 flex items-start flex-wrap banner {tone === 'danger' ? 'err' : tone === 'info' ? '' : tone}"
  class:m-0={flush}
  role={urgent ? 'alert' : 'status'}
  data-testid={testid}
>
  <span class="pt-px [--color-icon-accent:currentColor]"><Icon name={GLYPH[tone]} /></span>
  <div class="content min-w-0 flex-1 wrap-anywhere [&_p]:m-0 [&_p+p]:mt-2">
    {#if title}<p class="font-semibold">{title}</p>{/if}
    {@render children?.()}
  </div>
  {#if actions}<div class="flex flex-wrap items-center gap-2">{@render actions()}</div>{/if}
  {#if ondismiss}
    <button type="button" class="-my-1 -mr-2 ml-0 grid min-h-8 w-8 place-items-center border-0 bg-transparent p-0 text-inherit hover:not-disabled:bg-transparent hover:not-disabled:opacity-75" aria-label="Dismiss" onclick={ondismiss}><Icon name="close" size={16} /></button>
  {/if}
</div>
