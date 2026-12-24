<!-- "Write with AI" in the Actions and Code tabs. The suggestion is shown first and used only after a click. -->
<script module lang="ts">
  // The tab remounts for every element, so the choice lives longer than one form.
  let chosen = '';
</script>

<script lang="ts" generics="T">
  import { onDestroy, onMount, type Snippet } from 'svelte';
  import Icon from '../components/Icon.svelte';
  import Button from '../components/kit/Button.svelte';
  import Spinner from '../components/kit/Spinner.svelte';
  import { isMock } from '../api';
  import { PLAN_USAGE } from '../ai-models';
  import { serverModel } from '../agent/local';
  import { loadModels, type ModelOption } from '../agent/models';
  import type { ModelAdapter } from '../agent/runner';
  import type { Suggestion } from './coder';

  let {
    hint,
    label,
    take,
    write,
    use,
    offline,
    show,
    suggestion = $bindable(null)
  }: {
    /** An example of a wish. */
    hint: string;
    /** The words on the button that asks. */
    label: string;
    /** The words on the button that uses the suggestion. */
    take: string;
    write: (wish: string, signal: AbortSignal, model: ModelAdapter) => Promise<Suggestion<T>>;
    use: (made: T) => void;
    offline: string;
    /** Shows what the suggestion holds, for example its code. */
    show?: Snippet<[T]>;
    suggestion?: Suggestion<T> | null;
  } = $props();
  let wish = $state(''),
    asked = $state(''),
    problem = $state(''),
    working = $state<AbortController | null>(null),
    models = $state.raw<ModelOption[]>([]),
    modelId = $state(''),
    ready = $state(!isMock);
  const model = $derived(models.find((m) => m.id === modelId));
  const life = new AbortController();
  onMount(() => {
    if (isMock) return;
    loadModels(life.signal)
      .then((found) => {
        // Code needs no tools, so every model that answers will do.
        models = found.filter((m) => m.status === 'ready');
        modelId = (models.find((m) => m.id === chosen) ?? models.find((m) => m.preferred) ?? models[0])?.id ?? '';
        ready = models.length > 0;
      })
      .catch(() => (ready = false));
  });
  onDestroy(() => {
    life.abort();
    working?.abort();
  });
  export async function ask(text: string) {
    if (working || !ready || !text.trim()) return;
    const mine = new AbortController();
    working = mine;
    asked = text.trim();
    problem = '';
    suggestion = null;
    try {
      const made = await write(asked, mine.signal, serverModel(modelId));
      if (!mine.signal.aborted) suggestion = made;
    } catch (e) {
      if (!mine.signal.aborted) problem = e instanceof Error ? e.message : 'AI did not answer. Try again.';
    } finally {
      if (working === mine) working = null;
    }
  }
</script>

<section class="mb-4.5 flex flex-col gap-3 rounded-lg bg-page p-3.5" aria-label="Write with AI">
  <div class="flex items-center gap-2 text-control"><span class="text-link"><Icon name="spark" size={20} /></span><b>Write with AI</b></div>
  {#if !ready}
    <p class="m-0 text-sm text-muted">{offline}</p>
  {:else if working}
    <p class="m-0 font-label wrap-anywhere">{asked}</p>
    <div class="flex items-center gap-2.5" role="status"><Spinner />Writing...</div>
    <button
      class="bg-panel"
      onclick={() => {
        working?.abort();
        working = null;
      }}
    >
      Stop
    </button>
  {:else if suggestion}
    <p class="m-0 text-sm text-muted wrap-anywhere">{asked}</p>
    <p class="m-0 wrap-anywhere" role="status">{suggestion.says || 'Look at the suggestion, then decide.'}</p>
    {@render show?.(suggestion.make)}
    <div class="flex flex-wrap gap-2">
      <Button
        variant="primary"
        onclick={() => {
          use(suggestion!.make);
          suggestion = null;
          wish = '';
        }}
      >
        {take}
      </Button>
      <button class="bg-panel" onclick={() => (suggestion = null)}>Discard</button>
    </div>
  {:else}
    <form
      class="flex flex-col gap-3"
      onsubmit={(e) => {
        e.preventDefault();
        void ask(wish);
      }}
    >
      <label class="block text-control font-label">
        What should happen?<textarea class="mt-1.5 box-border block min-h-19 w-full bg-panel font-normal" rows="3" maxlength="1500" placeholder={hint} bind:value={wish}
        ></textarea>
      </label>
      {#if models.length > 1}
        <label class="block text-control font-label">
          Model<select class="mt-1.5 box-border block w-full bg-panel font-normal" bind:value={modelId} onchange={() => (chosen = modelId)}>
            {#each models as m (m.id)}<option value={m.id}>{m.name}{models.some((o) => o !== m && o.name === m.name) ? ` (${m.via})` : ''}</option>{/each}
          </select>
        </label>
      {/if}
      {#if problem}<p class="m-0 text-sm text-danger-fg" role="alert">{problem}</p>{/if}
      <button class="bg-panel" type="submit" disabled={!wish.trim()}>{label}</button>
      <p class="m-0 text-sm text-muted">AI sees this element and your words, not your visitors.</p>
      {#if model?.billing === 'plan'}
        <p class="m-0 text-sm text-muted">Using ChatGPT plan. <a href={PLAN_USAGE} target="_blank" rel="noopener noreferrer">Manage usage</a></p>
      {/if}
    </form>
  {/if}
</section>
