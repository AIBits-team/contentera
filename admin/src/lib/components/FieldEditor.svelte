<!-- Adds a field to a collection, or changes or deletes one. Anything that could break or lose data is reviewed first. -->
<script lang="ts">
  import { untrack } from 'svelte';
  import { Alert, Button, Dialog, Field } from '#lib/components/kit/index.ts';
  import {
    api,
    describeError,
    isConfirmationRequired,
    FIELD_TYPES,
    type Collection,
    type Field as SavedField,
    type MutationOptions,
    type PlanStep
  } from '#lib/api/index.ts';
  import { MAX_ANNOTATION } from '#lib/collection-form.ts';
  import { storageLabel } from '#lib/collection-mode.ts';
  import { FIELD_TYPE_LABELS, checkFieldDraft, explainMigrationError, newFieldDraft, toFieldInput, toFieldPatch } from '#lib/field-edit.ts';
  import { requiresConfirmation, worstClass } from '#lib/plan.ts';
  import { live } from '#lib/stores/live.svelte.ts';
  import { toasts } from '#lib/stores/toasts.svelte.ts';
  import PlanView from './PlanView.svelte';

  /** Without `field` the dialog adds one. */
  let { collection, field, close }: { collection: Collection; field?: SavedField; close: () => void } = $props();

  const draft = $state(untrack(() => newFieldDraft(field)));
  let removing = $state(false);
  let plan = $state<PlanStep[] | null>(null);
  let attempted = $state(false);
  let busy = $state(false);
  let error = $state('');

  const found = $derived(checkFieldDraft(draft, collection, field?.name));
  const errors = $derived(attempted ? found : {});
  const patch = $derived(field ? toFieldPatch(field, draft) : {});
  const unchanged = $derived(!!field && Object.keys(found).length === 0 && Object.keys(patch).length === 0);
  const title = $derived(!field ? 'Add field' : removing ? `Delete ${field.name}?` : `Edit ${field.name}`);
  const danger = $derived(!!plan && worstClass(plan) === 'destructive');

  function send(opts: MutationOptions) {
    if (!field) return api.addField(collection.name, toFieldInput(draft, collection), opts);
    if (removing) return api.deleteField(collection.name, field.name, opts);
    return api.updateField(collection.name, field.name, patch, opts);
  }

  async function run(task: () => Promise<void>) {
    if (busy) return;
    busy = true;
    error = '';
    try {
      await task();
    } catch (e) {
      if (isConfirmationRequired(e)) plan = e.plan;
      else {
        error = explainMigrationError(describeError(e));
        back();
      }
    } finally {
      busy = false;
    }
  }

  async function apply() {
    await send({ confirm: requiresConfirmation(plan ?? []) });
    toasts.ok(!field ? `Field ${draft.name.trim()} added.` : removing ? `Field ${field.name} deleted.` : 'Field saved.');
    close();
    void live.refresh();
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    attempted = true;
    if (Object.keys(found).length || unchanged) return;
    await run(async () => {
      const next = (await send({ dryRun: true })).plan;
      // A rename is instant for the database, but everything that reads the old name stops finding it.
      if (requiresConfirmation(next) || patch.name) plan = next;
      else await apply();
    });
  }

  const askDelete = () =>
    run(async () => {
      removing = true;
      plan = (await send({ dryRun: true })).plan;
    });

  function back() {
    plan = null;
    removing = false;
  }
</script>

<Dialog open {title} testid="field-dialog" onclose={() => { if (!busy) close(); }}>
  {#if error}<Alert tone="danger">{error}</Alert>{/if}
  {#if plan}
    {#if removing}
      <p>This deletes <strong>{field?.name}</strong> and its value in every item of {collection.name}. This cannot be undone.</p>
    {:else}
      {#if patch.name}
        <p>
          <strong>{field?.name}</strong> becomes <strong>{patch.name}</strong>. Websites, apps and agents that use the old
          name must be updated.
        </p>
      {/if}
      {#if requiresConfirmation(plan)}
        <p>Every existing item is checked or converted. If one does not fit, nothing changes and you see why.</p>
      {/if}
    {/if}
    <PlanView {plan} />
  {:else}
    <form id="field-form" onsubmit={submit} novalidate>
      <Field label="Field name" hint="Lowercase letters, numbers and underscores" error={errors.name}>
        {#snippet control(a)}
          <input {...a} type="text" placeholder="reading_time" autocomplete="off" spellcheck="false" bind:value={draft.name} disabled={busy} />
        {/snippet}
      </Field>
      <Field label="Type">
        {#snippet control(a)}
          <select {...a} bind:value={draft.type} disabled={busy}>
            {#each FIELD_TYPES as type (type)}<option value={type}>{FIELD_TYPE_LABELS[type]}</option>{/each}
          </select>
        {/snippet}
      </Field>
      {#if !field && collection.mode === 'hybrid'}
        <Field label="Storage">
          {#snippet control(a)}
            <select {...a} bind:value={draft.storage} disabled={busy}>
              <option value="typed">{storageLabel('typed')}</option>
              <option value="flex">{storageLabel('flex')}</option>
            </select>
          {/snippet}
        </Field>
      {/if}
      <div class="checks">
        <label><input type="checkbox" bind:checked={draft.required} disabled={busy} /> Required</label>
        <label><input type="checkbox" bind:checked={draft.unique} disabled={busy} /> Unique</label>
      </div>
      <Field label="Default value" hint="Used when an item leaves this field out" error={errors.default}>
        {#snippet control(a)}
          {#if draft.type === 'boolean'}
            <select {...a} bind:value={draft.default} disabled={busy}>
              <option value="">None</option>
              <option value="true">Yes</option>
              <option value="false">No</option>
            </select>
          {:else if draft.type === 'text' || draft.type === 'json'}
            <textarea {...a} rows="2" bind:value={draft.default} disabled={busy}></textarea>
          {:else}
            <input {...a} type={draft.type === 'timestamp' ? 'datetime-local' : 'text'} bind:value={draft.default} disabled={busy} />
          {/if}
        {/snippet}
      </Field>
      <Field label="Description" hint="Shown to editors under the field" error={errors.notes}>
        {#snippet control(a)}
          <textarea {...a} rows="2" maxlength={MAX_ANNOTATION} bind:value={draft.description} disabled={busy}></textarea>
        {/snippet}
      </Field>
      <Field label="Agent hint" hint="Guidance for AI agents">
        {#snippet control(a)}
          <textarea {...a} rows="2" maxlength={MAX_ANNOTATION} bind:value={draft.agent_hint} disabled={busy}></textarea>
        {/snippet}
      </Field>
    </form>
  {/if}
  {#snippet footer()}
    {#if plan}
      <Button onclick={back} disabled={busy}>Back to edit</Button>
      <Button variant={danger ? 'danger' : 'primary'} onclick={() => run(apply)} {busy}>
        {removing ? 'Delete field' : 'Apply changes'}
      </Button>
    {:else}
      {#if field}<Button class="start" variant="danger" onclick={askDelete} disabled={busy}>Delete field</Button>{/if}
      <Button onclick={close} disabled={busy}>Cancel</Button>
      <Button variant="primary" type="submit" form="field-form" {busy} disabled={unchanged}>
        {field ? 'Save changes' : 'Add field'}
      </Button>
    {/if}
  {/snippet}
</Dialog>

<style>
  form {
    display: grid;
    gap: var(--space-4);
  }
  form :global(:is(input:not([type='checkbox']), select, textarea)) {
    width: 100%;
  }
  .checks {
    display: flex;
    flex-wrap: wrap;
    gap: var(--space-5);
  }
  .checks label {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  :global(.footer > .start) {
    margin-right: auto;
  }
</style>
