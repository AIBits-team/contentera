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
<div class="controls">
  <label>
    Page<select bind:value={pos}>
      {#each site.pages as p, i (p.id)}<option value={i}>{p.name}</option>{/each}
    </select>
  </label>
  {#each [false, true] as small (small)}<button aria-pressed={phone === small} onclick={() => (phone = small)}>
      {small ? 'Phone' : 'Desktop'}
    </button>{/each}
</div>
<div class="views">
  {#each views as view (view.title)}
    <section aria-label={view.title}>
      <b>{view.title}</b>
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <div class="frame" tabindex="0" role="group" aria-label={view.title + ' preview'}>
        <div inert class="paper" style:width={width + 'px'} style:zoom={`min(1, calc(100cqw / ${width}px))`}>
          <Page theme={view.doc.theme} page={view.doc.pages[pos]} index={pos} device={phone ? 'Phone' : ''} />
        </div>
      </div>
    </section>
  {/each}
</div>
<p>Nothing changes on your live website until you publish. You can undo this in Studio.</p>
<button class="primary" onclick={() => apply(next)}>Use the new design</button>

<style>
  .controls {
    display: flex;
    flex-wrap: wrap;
    align-items: end;
    gap: 8px;
  }
  .controls label {
    margin-right: auto;
  }
  .controls button[aria-pressed='true'] {
    background: var(--accent);
    color: var(--accent-on);
  }
  .views {
    display: grid;
    grid-template-columns: repeat(2, minmax(0, 1fr));
    gap: 16px;
    margin: 14px 0;
  }
  .frame {
    container-type: inline-size;
    height: min(46dvh, 560px);
    margin-top: 8px;
    overflow: auto;
    background: var(--surface);
    border: 1px solid var(--border-soft);
    border-radius: 12px;
  }
  .paper {
    margin-inline: auto;
  }
  @media (max-width: 700px) {
    .views {
      grid-template-columns: 1fr;
    }
    .frame {
      height: 40dvh;
    }
  }
</style>
