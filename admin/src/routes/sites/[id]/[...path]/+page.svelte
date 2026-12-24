<script lang="ts">
  import { page } from '$app/state';
  import '#lib/website/webfonts.ts';
  import { modern } from '#lib/website/look.ts';
  import { preview } from '#lib/website/seo.ts';
  import { remember } from '#lib/website/animate.ts';
  import Page from '#lib/website/Page.svelte';
  import { fontItem, publishedSite } from '#lib/website/delivery.ts';
  import { loadFonts } from '#lib/website/fontfiles.ts';
  import { fromTheme, withoutHidden } from '#lib/website/themes.ts';
  const id = $derived(page.params.id ?? '');
  let title = $state('Website');
  const site = $derived(publishedSite(id));
  $effect(() => {
    const path = '/' + (page.params.path ?? '');
    let active = true;
    site
      .then((doc) => {
        void loadFonts(doc.theme?.fonts?.filter((f) => !fromTheme(f)), fontItem);
        const found = doc.pages.find((p) => p.path === path);
        if (active) title = found ? preview(doc, found).title : 'Page not found';
      })
      .catch(() => {
        if (active) title = 'Website unavailable';
      });
    return () => {
      active = false;
    };
  });
</script>

<svelte:head><title>{title}</title></svelte:head>

{#await site}<p>Loading site…</p>{:then doc}
  {@const index = doc.pages.findIndex((p) => p.path === '/' + (page.params.path ?? ''))}
  {#if index >= 0}
    <!-- A redesigned page brings its own header, main and footer areas. -->
    <svelte:element this={modern(doc.theme) ? 'div' : 'main'}>
      <Page
        theme={doc.theme}
        page={withoutHidden(doc, doc.pages[index])}
        {index}
        play={doc.visits ? { visitor: remember() } : {}}
        href={(target) => '/sites/' + id + doc.pages.find((p) => p.id === target)!.path}
      />
    </svelte:element>
  {:else}<p>Page not found.</p>{/if}
{:catch}<p>This website is unavailable.</p>{/await}
