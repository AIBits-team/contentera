<!--
  A hairline between groups, or an empty block of space. Both are decorative by default: a divider
  stays out of the accessibility tree unless it separates labelled groups (then set decorative=false).
-->
<script lang="ts">
  interface Props {
    /** Space above and below the divider, in px on the 4px scale (default 20). */
    size?: number;
    /** Height of an empty spacer block, in px on the 4px scale. 0 renders a divider. */
    spacer?: number;
    decorative?: boolean;
  }

  let { size = 20, spacer = 0, decorative = true }: Props = $props();
</script>

{#if spacer > 0}
  <div aria-hidden="true" style="height: calc(var(--spacing) * {spacer / 4})"></div>
{:else}
  <hr
    class="border-0 border-t border-line-soft"
    style="margin-block: calc(var(--spacing) * {size / 4})"
    aria-hidden={decorative ? 'true' : undefined}
  />
{/if}
