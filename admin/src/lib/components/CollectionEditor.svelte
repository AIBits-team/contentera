<!-- Changes the description and agent hint of a collection, or deletes the collection. -->
<script lang="ts">
  import { untrack } from 'svelte';
  import { Alert, Button, Dialog, Field } from '#lib/components/kit/index.ts';
  import { api, describeError, type Collection, type CollectionPatch, type PlanStep } from '#lib/api/index.ts';
  import { MAX_ANNOTATION } from '#lib/collection-form.ts';
  import { requiresConfirmation } from '#lib/plan.ts';
  import { live } from '#lib/stores/live.svelte.ts';
  import { toasts } from '#lib/stores/toasts.svelte.ts';
  import PlanView from './PlanView.svelte';

  let { collection, close }: { collection: Collection; close: () => void } = $props();

  const saved = untrack(() => ({ description: collection.description ?? '', agent_hint: collection.agent_hint ?? '' }));
  const draft = $state({ ...saved });
  /** The deletion waiting for its confirmation. */
  let plan = $state<PlanStep[] | null>(null);
  let busy = $state(false);
  let error = $state('');

  const patch = $derived.by(() => {
    const changes: CollectionPatch = {};
    for (const key of ['description', 'agent_hint'] as const) {
      if (draft[key].trim() !== saved[key]) changes[key] = draft[key].trim() || null;
    }
    return changes;
  });
  const unchanged = $derived(Object.keys(patch).length === 0);

  async function run(task: () => Promise<void>) {
    if (busy) return;
    busy = true;
    error = '';
    try {
      await task();
    } catch (e) {
      error = describeError(e);
      plan = null;
    } finally {
      busy = false;
    }
  }

  function finish(message: string) {
    toasts.ok(message);
    close();
    void live.refresh();
  }

  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (unchanged) return;
    void run(async () => {
      await api.updateCollection(collection.name, patch);
      finish('Collection saved.');
    });
  }

  const askDelete = () =>
    run(async () => {
      plan = (await api.deleteCollection(collection.name, { dryRun: true })).plan;
    });

  const remove = () =>
    run(async () => {
      await api.deleteCollection(collection.name, { confirm: requiresConfirmation(plan ?? []) });
      finish(`Collection ${collection.name} deleted.`);
    });
</script>

<Dialog
  open
  title={plan ? `Delete ${collection.name}?` : `Edit ${collection.name}`}
  testid="collection-dialog"
  onclose={() => { if (!busy) close(); }}
>
  {#if error}<Alert tone="danger">{error}</Alert>{/if}
  {#if plan}
    <p>This deletes <strong>{collection.name}</strong> with all of its fields and items. This cannot be undone.</p>
    <PlanView {plan} />
  {:else}
    <form id="collection-form" onsubmit={submit}>
      <Field label="Description" hint="What this collection holds, for editors and AI agents">
        {#snippet control(a)}
          <textarea {...a} rows="3" maxlength={MAX_ANNOTATION} bind:value={draft.description} disabled={busy}></textarea>
        {/snippet}
      </Field>
      <Field label="Agent hint" hint="Guidance for AI agents, such as how items are written or reviewed">
        {#snippet control(a)}
          <textarea {...a} rows="3" maxlength={MAX_ANNOTATION} bind:value={draft.agent_hint} disabled={busy}></textarea>
        {/snippet}
      </Field>
    </form>
  {/if}
  {#snippet footer()}
    {#if plan}
      <Button onclick={() => (plan = null)} disabled={busy}>Back to edit</Button>
      <Button variant="danger" onclick={remove} {busy}>Delete collection</Button>
    {:else}
      <Button class="start" variant="danger" onclick={askDelete} disabled={busy}>Delete collection</Button>
      <Button onclick={close} disabled={busy}>Cancel</Button>
      <Button variant="primary" type="submit" form="collection-form" {busy} disabled={unchanged}>Save changes</Button>
    {/if}
  {/snippet}
</Dialog>

<style>
  form {
    display: grid;
    gap: var(--space-4);
  }
  textarea {
    width: 100%;
  }
  :global(.footer > .start) {
    margin-right: auto;
  }
</style>
