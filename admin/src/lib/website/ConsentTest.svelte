<!-- Shows the home page with the cookie banner, and which services would load after each choice. -->
<script lang="ts">
  import Button from '../components/kit/Button.svelte';
  import CookieBanner from './CookieBanner.svelte';
  import Page from './Page.svelte';
  import { codes } from './connections';
  import { ask, type Choice } from './consent';
  import type { Site } from './site';
  let { site, close }: { site: Site; close: () => void } = $props();
  let choice = $state.raw<Choice>({}),
    round = $state(0);
  const visitor = (node: HTMLElement) => ask(node, { value: null, decide: (c) => (choice = c) });
</script>

<div class="flex flex-wrap items-center gap-3">
  <div class="flex-[1_1_300px]">
    <h1 class="m-0 text-xl">As a visitor</h1>
    <p class="mx-0 mt-1.5 mb-0 text-sm text-muted">Nothing runs and nothing is sent in this test.</p>
  </div>
  <button
    onclick={() => {
      choice = {};
      round++;
    }}>Start again</button>
  <Button variant="link" onclick={close}>Back to connections</Button>
</div>
{#key round}
  <!-- The transform keeps the banner inside this box instead of the window. -->
  <div
    class="relative h-155 max-h-[75dvh] transform-[translateZ(0)] overflow-hidden rounded-lg bg-white text-field text-[#172125] shadow-card [color-scheme:light]"
    use:visitor
  >
    <CookieBanner {site} />
    <div class="canvas h-full overflow-auto">
      <Page theme={site.theme} page={site.pages[0]} index={0} play={{}} />
      <CookieBanner {site} again />
    </div>
  </div>
{/key}
<section class="rounded-lg bg-panel p-6 shadow-card @max-[900px]:p-4" aria-label="What loads now">
  <h2 class="mx-0 mt-0 mb-2 text-lg">What loads now</h2>
  <div aria-live="polite">
    {#each codes(site) as { key, name, needs } (key)}
      {@const loads = !needs.length || needs.some((p) => choice[p])}
      <div class="flex items-center gap-3.5 border-t border-line-soft py-4">
        <div class="min-w-0 flex-1">
          <b class="font-label">{name}</b>
          <p class="m-0 text-sm text-muted">{needs.length ? 'Needs ' + needs.join(' or ') : 'Needs no permission'}</p>
        </div>
        <span class={['tag', loads && 'ok']}>{loads ? 'Loads' : 'Waits'}</span>
      </div>
    {/each}
  </div>
</section>
