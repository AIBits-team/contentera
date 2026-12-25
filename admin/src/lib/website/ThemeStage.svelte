<!-- The whole screen for trying a look on a page of the website: a bar, the page, and what to know beside it. -->
<script lang="ts">
  import { onMount, untrack, type Snippet } from 'svelte';
  import Icon from '../components/Icon.svelte';
  import { versions } from './look';
  import Page from './Page.svelte';
  import Segments from './Segments.svelte';
  import type { Site } from './site';
  import type { OpenTheme } from './themed.svelte';
  import WithTheme from './WithTheme.svelte';

  let { title, site, at, opened, dark = false, busy = '', problem, content, bar, before, after, onclose }: {
    title: string;
    /** The website to show, with the look to try. */
    site?: Site;
    /** The number of the page. */
    at: number;
    /** A theme that is not installed, to draw the page with. */
    opened?: OpenTheme;
    /** Shows the dark version of a website that has both. */
    dark?: boolean;
    /** Shown while there is no website to show yet. */
    busy?: string;
    /** Shown over the page. */
    problem?: Snippet;
    /** Shown instead of the page that this draws itself. */
    content?: Snippet;
    /** Controls in the bar. */
    bar?: Snippet;
    before?: Snippet;
    after?: Snippet;
    onclose: () => void;
  } = $props();
  const uid = $props.id();
  let dialog = $state<HTMLDialogElement>();
  let phone = $state(false);
  const width = $derived(phone ? 390 : 1280);
  const page = $derived(site?.pages[at]);
  /** The page behind it, where the website ends early. */
  const ground = $derived.by(() => {
    const all = site?.theme && versions(site.theme);
    return all && (dark ? all.at(-1)! : all[0]).theme.paper;
  });
  onMount(() => {
    phone = innerWidth < 640;
    const node = untrack(() => dialog)!;
    // The settings panel gives its own look to controls inside it, and is hidden on small screens.
    document.body.append(node);
    // jsdom (component tests) has no showModal.
    if (typeof node.showModal === 'function') node.showModal();
    else node.setAttribute('open', '');
    return () => node.remove();
  });
</script>

<dialog
  bind:this={dialog}
  class="m-0 h-dvh max-h-none w-screen max-w-none flex-col border-0 bg-page p-0 text-md text-fg open:flex"
  aria-labelledby="{uid}-title"
  oncancel={(e) => {
    e.preventDefault();
    if (e.target === dialog) onclose();
  }}
>
  <header class="flex min-h-17 flex-none flex-wrap items-center gap-x-3 gap-y-2 border-b border-line-soft bg-panel py-2.5 pr-3 pl-6 max-md:pl-4">
    <h2 class="m-0 mr-auto" id="{uid}-title">{title}</h2>
    <div class="flex flex-wrap items-center gap-x-3 gap-y-2 max-md:order-3 max-md:w-full">
      {@render bar?.()}
      <div class="w-44"><Segments label="Screen size" options={[['desktop', 'Desktop'], ['phone', 'Phone']]} value={phone ? 'phone' : 'desktop'} choose={(v) => (phone = v === 'phone')} /></div>
    </div>
    <button type="button" class="grid size-11 flex-none place-items-center rounded-full border-0 bg-transparent p-0 hover:not-disabled:bg-line-soft" aria-label="Close" onclick={onclose}><Icon name="close" size={18} /></button>
  </header>
  <div class="flex min-h-0 flex-1 max-lg:flex-col max-lg:overflow-auto max-lg:pb-36">
    {@render before?.()}
    <div class="flex min-w-0 flex-1 flex-col gap-3 p-6 max-lg:min-h-[56dvh] max-lg:flex-none max-md:p-3.5">
      {@render problem?.()}
      <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
      <div class={['@container mx-auto min-h-0 w-full flex-1 overflow-auto rounded-lg border border-line bg-panel max-lg:h-[56dvh] max-lg:flex-none', phone && 'max-w-97.5']} style:background={ground} tabindex="0" role="region" aria-label="Preview of your page">
        {#if content}{@render content()}
        {:else if site && page}
          <div inert class="mx-auto" style:width={width + 'px'} style:zoom={`min(1, calc(100cqw / ${width}px))`}>
            {#key page.id}<WithTheme {site} {opened}><Page theme={site.theme} {page} index={at} {dark} device={phone ? 'Phone' : ''} /></WithTheme>{/key}
          </div>
        {:else if busy}<p class="m-0 p-10 text-center text-sm text-muted" role="status">{busy}</p>{/if}
      </div>
    </div>
    {@render after?.()}
  </div>
</dialog>
