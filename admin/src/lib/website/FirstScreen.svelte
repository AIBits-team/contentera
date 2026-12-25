<!-- The first screen of a website as a small picture, for a choice between designs. Shows nothing when it cannot be read. -->
<script lang="ts">
  import Page from './Page.svelte';
  import { readable } from './publishing';
  import './webfonts';
  let { document: design }: { document: unknown } = $props();
  const site = $derived(readable($state.snapshot(design)));
</script>

{#if site}
  <div class="@container aspect-[4/3] w-full overflow-hidden rounded-sm border border-line-soft bg-panel" aria-hidden="true" data-testid="first-screen">
    <div inert style:width="1280px" style:zoom="calc(100cqw / 1280px)"><Page theme={site.theme} page={site.pages[0]} index={0} /></div>
  </div>
{/if}
