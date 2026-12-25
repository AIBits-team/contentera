<!-- Parts that look the same in the dark version, because the owner chose their colors or pictures. -->
<script lang="ts">
  import Button from '../components/kit/Button.svelte';
  import Dialog from '../components/kit/Dialog.svelte';
  import { darkParts, followTheme, type DarkPart } from './darkcheck';
  import type { Site } from './site';
  let { site, apply, visit, close }: {
    site: Site;
    apply: (next: Site) => void;
    visit: (page: number, part: number, logo?: boolean) => void;
    close: () => void;
  } = $props();
  const parts = $derived(darkParts(site));
  const name = ({ page, part, kind }: DarkPart) => {
    const { name: on, blocks } = site.pages[page];
    return (kind === 'ground' ? 'Background' : kind === 'logo' ? 'Logo' : blocks[part].kind) + ' on ' + on;
  };
</script>

<Dialog open title="Check the dark version" onclose={close}>
  {#if parts.length}<p>These parts have colors or pictures of their own, so they look the same in both versions.</p>
    <ul class="m-0 list-none p-0">
      {#each parts as p (p.page + '-' + p.part + p.kind)}<li class="flex items-center gap-3 border-t border-line-soft py-2.5">
          <span class="min-w-0 flex-1 text-sm text-muted wrap-anywhere"><b class="block text-md font-label text-fg">{name(p)}</b>
            {#if p.kind === 'logo'}Dark words on a clear background are hard to see on dark paper
            {:else if p.kind === 'words'}Your color {p.color} is hard to read on dark paper
            {:else}Your color {p.color}. Its words stay easy to read{/if}
          </span>
          {#if p.kind === 'words'}<Button size="sm" onclick={() => apply(followTheme(site, p))}>Follow the theme</Button>
          {:else}<Button size="sm" onclick={() => visit(p.page, p.part, p.kind === 'logo')}>{p.kind === 'logo' ? 'Add a dark logo' : 'Open'}</Button>{/if}
        </li>{/each}
    </ul>
  {:else}<p>Every part follows the dark version now.</p>{/if}
  {#snippet footer()}<Button variant="primary" onclick={close}>Done</Button>{/snippet}
</Dialog>
