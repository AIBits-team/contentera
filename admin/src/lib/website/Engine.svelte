<!-- How the pages of a website are built, and the dialog to change it. -->
<script lang="ts">
  import Button from '../components/kit/Button.svelte';
  import Dialog from '../components/kit/Dialog.svelte';
  import type { Site } from './site';

  let { engine, disabled = false, save }: {
    engine: Site['engine'];
    disabled?: boolean;
    save: (engine: Site['engine']) => void;
  } = $props();
  const engines = [
    {
      id: 'svelte',
      name: 'Svelte',
      best: 'Best for company websites, landing pages and campaigns.',
      note: 'Every website starts with this one.'
    },
    {
      id: 'astro',
      name: 'Astro',
      best: 'Best for websites with a lot of content.',
      note: 'Tabs, countdowns and content lists load their code only when visitors reach them.'
    }
  ];
  const now = $derived(engine ?? 'svelte');
  let open = $state(false),
    picked = $state('svelte');
</script>

<section class="flex min-w-0 flex-col items-stretch gap-3.5 rounded-lg bg-panel p-6 shadow-card @max-[900px]:order-3 @max-[900px]:p-4" aria-label="Website engine">
  <div class="flex items-center justify-between gap-3">
    <h2 class="m-0 text-lg">Website engine</h2>
    <Button
      variant="link"
      {disabled}
      onclick={() => {
        picked = now;
        open = true;
      }}>Change engine</Button>
  </div>
  <p class="m-0 text-sm text-muted">
    <b class="block text-md font-label text-fg">{engines.find((e) => e.id === now)?.name}</b>
    {engines.find((e) => e.id === now)?.best}
  </p>
</section>
<Dialog {open} title="Choose the website engine" onclose={() => (open = false)}>
  <p class="mt-0">The engine turns your pages into the website that visitors open. Your pages look the same with both.</p>
  <div class="grid gap-3 pb-4" role="radiogroup" aria-label="Website engine">
    {#each engines as e (e.id)}
      <label class="flex cursor-pointer gap-3 rounded-lg border border-line p-4 text-md text-fg has-checked:border-accent has-checked:bg-selected">
        <input class="mt-0.5 size-5 flex-none" type="radio" name="engine" value={e.id} bind:group={picked} />
        <span>
          <b class="font-label">{e.name}</b>
          <span class="block text-sm font-normal text-fg-2">{e.best}</span>
          <span class="block text-sm font-normal text-fg-2">{e.note}</span>
        </span>
      </label>
    {/each}
  </div>
  <p class="mb-0 text-sm text-muted">Visitors get the change when you publish. You can switch back at any time.</p>
  {#snippet footer()}
    <Button variant="link" onclick={() => (open = false)}>Cancel</Button>
    <Button
      variant="primary"
      disabled={picked === now}
      onclick={() => {
        save(picked === 'astro' ? 'astro' : undefined);
        open = false;
      }}>Use {engines.find((e) => e.id === picked)?.name}</Button>
  {/snippet}
</Dialog>
