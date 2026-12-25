<!--
  A Code widget on a published page: a closed box with a file of its own. Until the visitor allows it, the box
  waits in a template, and a short text says why.
-->
<script lang="ts">
  import { wording } from './connections';
  import { own } from './own';
  import type { Purpose } from './connections';
  import type { Site } from './site';
  let {
    site,
    name,
    src,
    height,
    waits
  }: {
    site: Pick<Site, 'banner' | 'seo' | 'pages'>;
    name: string;
    src: string;
    height?: number;
    /** What the visitor has to accept first. */
    waits?: Purpose;
  } = $props();
  const words = $derived(wording(site));
</script>

{#snippet box()}<iframe
    class={['site:block site:w-full site:border-none', own({ height: (height ?? 200) + 'px' })]}
    title={name}
    {src}
    data-box={height ? 'fixed' : 'fits'}
    loading="lazy"
    sandbox="allow-scripts allow-forms allow-popups allow-popups-to-escape-sandbox"
  ></iframe>{/snippet}
{#if waits}
  <div data-box-wait={waits} class="site:box-border site:p-6 site:text-center site:border site:border-solid site:border-current site:rounded-[max(var(--round,12px),4px)]">
    <b class="site:block site:text-[17px]/[1.3]">{name}</b>
    <p class="site:mx-0 site:mt-2 site:mb-4 site:text-[15px]/[1.5]">{words.boxNote[waits]}</p>
    <button type="button" class="site:min-h-11 site:px-4.5 site:py-2 site:m-0 site:rounded-button site:border site:border-solid site:border-brand site:bg-brand site:text-on-brand site:font-[inherit] site:text-[15px]/[1.3] site:font-semibold site:cursor-pointer">{words.boxAccept[waits]}</button>
  </div>
  <template data-box-later>{@render box()}</template>
{:else}{@render box()}{/if}
