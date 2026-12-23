<script lang="ts">
  import { untrack } from 'svelte';
  import Page from './Page.svelte';
  import type { Site } from './site';
  import { upgrade } from './upgrade';
  let {
    site,
    name,
    index,
    apply
  }: { site: Site; name: string; index: number; apply: (next: Site) => void } = $props();
  let pos = $state(untrack(() => index)),
    phone = $state(false);
  const next = $derived(upgrade(site, name));
  const width = $derived(phone ? 390 : 1280);
  const views = $derived([
    { title: 'Current design', doc: site },
    { title: 'New design', doc: next }
  ]);
</script>

<p>
  Your text, images and pages stay the same. Sections run the full width, buttons and cards follow your theme,
  and pages without navigation get a shared header and footer.
</p>
<div class="flex flex-wrap items-end gap-2">
  <label class="mr-auto">
    Page<select bind:value={pos}>
      {#each site.pages as p, i (p.id)}<option value={i}>{p.name}</option>{/each}
    </select>
  </label>
  {#each [false, true] as small (small)}<button class="aria-pressed:bg-accent aria-pressed:text-on-accent" aria-pressed={phone === small} onclick={() => (phone = small)}>
      {small ? 'Phone' : 'Desktop'}
    </button>{/each}
</div>
<div class="my-3.5 grid grid-cols-2 gap-4 max-[700px]:grid-cols-[1fr]">
  {#each views as view (view.title)}
    <section aria-label={view.title}>
      <b>{view.title}</b>
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <div class="@container mt-2 h-[min(46dvh,560px)] overflow-auto rounded-md border border-line-soft bg-panel max-[700px]:h-[40dvh]" tabindex="0" role="group" aria-label={view.title + ' preview'}>
        <div inert class="mx-auto" style:width={width + 'px'} style:zoom={`min(1, calc(100cqw / ${width}px))`}>
          <Page theme={view.doc.theme} page={view.doc.pages[pos]} index={pos} device={phone ? 'Phone' : ''} />
        </div>
      </div>
    </section>
  {/each}
</div>
<p>Nothing changes on your live website until you publish. You can undo this in Studio.</p>
<button class="primary" onclick={() => apply(next)}>Use the new design</button>
