<!-- Shows pages of another version of the website, with the theme that this version has. -->
<script lang="ts">
  import { setContext, type Snippet } from 'svelte';
  import type { Site } from './site';
  import { OpenTheme } from './themed.svelte';
  import { packKey } from './themes';
  let { site, children }: { site: Pick<Site, 'package'>; children: Snippet } = $props();
  const opened = new OpenTheme();
  setContext(packKey, opened);
  $effect(() => void opened.use(site));
</script>

{@render children()}
