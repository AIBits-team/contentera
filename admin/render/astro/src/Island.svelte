<!-- One widget that runs in the visitor's browser. Astro sends its code when it comes into view. -->
<script module lang="ts">
  import { useSnapshot } from '../../snapshot.mjs';
  // Each widget brings its own pictures and items, and a page can have several of them.
  const known: { images: object; tables: object } = { images: {}, tables: {} };
</script>

<script lang="ts">
  import type { Block, WebPage } from '../../../src/lib/website/site';
  import Widget from '../../../src/lib/website/Widget.svelte';
  let { block, fresh, data }: { block: Block; fresh: boolean; data: typeof known } = $props();
  if (typeof window !== 'undefined') {
    Object.assign(known.images, data.images);
    Object.assign(known.tables, data.tables);
    useSnapshot({ ...data, ...known });
  }
  // The widgets that run in the browser have no page links.
  const page = { links: [] as WebPage['links'] } as WebPage;
</script>

<Widget {block} {page} {fresh} href={() => ''} phone={false} />
