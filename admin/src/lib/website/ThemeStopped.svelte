<!-- What to do when the website's theme cannot draw a page. -->
<script lang="ts">
  import Alert from '../components/kit/Alert.svelte';
  import Button from '../components/kit/Button.svelte';
  import ThemeFact from './ThemeFact.svelte';
  import type { ThemeStop } from './themes';
  let { stop, live, open }: {
    stop: ThemeStop;
    /** When the version that visitors see went live. */
    live?: string;
    open: (page: string, node?: string) => void;
  } = $props();
</script>

<div class="flex flex-col gap-2">
  <Alert tone="warn" title={stop.title} flush>
    {live ? 'Visitors still see the version from ' + live + '.' : 'The website is not live yet.'}
  </Alert>
  <ul class="m-0 list-none p-0">
    {#each stop.pages as p (p.id)}<ThemeFact icon="articles" title={p.name} text={'The section ' + stop.section + ': ' + stop.reason}>
        <Button size="sm" aria-label={'Open ' + p.name} onclick={() => open(p.id, stop.node)}>Open</Button>
      </ThemeFact>{/each}
  </ul>
  <p class="m-0 text-sm text-muted">
    Change the section, or remove it. The problem is in the theme if the message comes back. Its author can use the details.
  </p>
</div>
