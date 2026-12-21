<script lang="ts">
  import { onMount } from 'svelte';
  import Page from './Page.svelte';
  import { diagnose, type Finding } from './checks';
  import type { Site } from './site';
  let { site, index, open }: { site: Site; index: number; open: (f: Finding) => void } = $props();
  const checks = $derived(diagnose(site));
  let measured = $state<Finding[]>([]);
  let host: HTMLDivElement;
  onMount(() => {
    const scan = () => {
      const next: Finding[] = [];
      host.querySelectorAll<HTMLElement>('.probe').forEach((el, i) => {
        const overflow = [...el.querySelectorAll<HTMLElement>('.site,.grid,.cell,section')].find(
          (n) => n.clientWidth > 0 && n.scrollWidth > n.clientWidth + 2
        );
        if (!overflow) return;
        const section = overflow.closest('section') ?? overflow.querySelector('section');
        next.push({
          type: 'Responsive',
          page: index,
          part: Math.max(0, Array.from(el.querySelectorAll('section')).indexOf(section!)),
          device: (['Desktop', 'Tablet', 'Phone'] as const)[i],
          detail: 'Content overflows at ' + el.clientWidth + ' px. Check spacing and column widths.'
        });
      });
      measured = next;
    };
    const observer = new ResizeObserver(scan);
    host.querySelectorAll('.site,.grid,.cell,section').forEach((n) => observer.observe(n));
    scan();
    return () => observer.disconnect();
  });
</script>

<p>
  Page structure and styles across {site.pages.length} pages. Overflow preview for {site.pages[index].name} at 1280,
  720 and 390 px. These suggestions do not block publishing.
</p>
{#each ['Accessibility', 'SEO', 'Responsive'] as category (category)}
  <h3>{category}</h3>
  {#each [...checks, ...measured].filter((f) => f.type === category) as finding, i (i)}
    <button onclick={() => open(finding)}>
      <strong>{site.pages[finding.page].name} {finding.device ?? ''} ↗</strong>{finding.detail}
    </button>
  {:else}<p>No issues detected by these checks.</p>{/each}
{/each}
<div class="offscreen" inert aria-hidden="true" bind:this={host}>
  {#each [1280, 720, 390] as width (width)}
    <div class="probe" style:width={width + 'px'}>
      <Page page={site.pages[index]} theme={site.theme} {index} />
    </div>
  {/each}
</div>

<style>
  .offscreen {
    position: fixed;
    top: 0;
    left: 0;
    width: 1px;
    height: 1px;
    overflow: hidden;
    visibility: hidden;
    pointer-events: none;
  }
  h3 {
    font-size: 16px;
    margin-top: 18px;
  }
  strong {
    display: block;
    color: var(--accent);
  }
  button {
    width: 100%;
    display: block;
    text-align: left;
    margin-bottom: 8px;
  }
  p {
    color: var(--text-muted);
  }
</style>
