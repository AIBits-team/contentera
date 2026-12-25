<!-- Shows pages of another version of the website, with the theme that this version has. -->
<script lang="ts">
  import { setContext, untrack, type Snippet } from 'svelte';
  import type { Site } from './site';
  import { OpenTheme } from './themed.svelte';
  import { packKey } from './themes';
  let { site, opened = new OpenTheme(), children }: {
    site: Pick<Site, 'package'>;
    /** A theme that is not installed. */
    opened?: OpenTheme;
    children: Snippet;
  } = $props();
  const theme = untrack(() => opened);
  setContext(packKey, theme);
  $effect(() => void theme.use(site));
</script>

{@render children()}
