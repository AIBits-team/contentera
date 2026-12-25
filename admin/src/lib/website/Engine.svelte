<!-- How the pages of a website are built, and the dialog to change it: a card, or a button in a toolbar. -->
<script lang="ts">
  import Button from '../components/kit/Button.svelte';
  import Dialog from '../components/kit/Dialog.svelte';
  import EngineOptions, { engines, type EngineId } from './EngineOptions.svelte';
  import type { Site } from './site';

  let { engine, needed = false, theme, disabled = false, button, save }: {
    engine: Site['engine'];
    /** Content pages exist only with Astro. */
    needed?: boolean;
    /** The theme of the website. Its code needs Astro. */
    theme?: string;
    disabled?: boolean;
    /** The classes of the toolbar button. Without them it is a card. */
    button?: string;
    save: (engine: Site['engine']) => void;
  } = $props();
  const now = $derived(engines.find((e) => e.id === (engine ?? 'svelte'))!);
  let open = $state(false),
    picked = $state<EngineId>('svelte');
  function choose() {
    picked = now.id;
    open = true;
  }
</script>

{#if button}
  <button class={button} {disabled} title="Change engine" onclick={choose}>Engine: {now.name}</button>
{:else}
  <section class="flex min-w-0 flex-col items-stretch gap-3.5 rounded-lg bg-panel p-6 shadow-card @max-[900px]:order-3 @max-[900px]:p-4" aria-label="Website engine">
    <div class="flex items-center justify-between gap-3">
      <h2 class="m-0 text-lg">Website engine</h2>
      <Button variant="link" {disabled} onclick={choose}>Change engine</Button>
    </div>
    <p class="m-0 text-sm text-muted">
      <b class="block text-md font-label text-fg">{now.name}</b>
      {now.best}
    </p>
  </section>
{/if}
{#if open}<Dialog open title="Choose the website engine" onclose={() => (open = false)}>
  <p class="mt-0">The engine turns your pages into the website that visitors open. Your pages look the same with both.</p>
  <div class="pb-4"><EngineOptions bind:picked needed={needed || !!theme} /></div>
  <p class="mb-0 text-sm text-muted">
    {theme
      ? 'This website uses the theme ' + theme + ', which needs Astro. Choose the standard theme first to use Svelte.'
      : needed
      ? 'This website has content pages, which need Astro. Remove them first to use Svelte.'
      : 'Visitors get the change when you publish. You can switch back at any time.'}
  </p>
  {#snippet footer()}
    <Button variant="link" onclick={() => (open = false)}>Cancel</Button>
    <Button
      variant="primary"
      disabled={picked === now.id}
      onclick={() => {
        save(picked === 'astro' ? 'astro' : undefined);
        open = false;
      }}>Use {engines.find((e) => e.id === picked)?.name}</Button>
  {/snippet}
</Dialog>{/if}
