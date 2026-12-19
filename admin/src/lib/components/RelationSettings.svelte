<script lang="ts">
  import ConnectionChoices from '#lib/setup/ConnectionChoices.svelte';
  import Alert from '#lib/components/kit/Alert.svelte';
  import { DataTable, Dialog, type Column } from '#lib/components/kit/index.ts';
  import {
    api,
    describeError,
    isConfirmationRequired,
    ON_DELETE_RULES,
    RELATION_KINDS,
    type Collection,
    type PlanStep,
    type Relation
  } from '#lib/api/index.ts';
  import {
    defaultOnDelete,
    isEmptyPatch,
    keyFieldName,
    newRelationRow,
    relationKindLabel,
    relationPatch,
    relationTargets,
    relationToRow,
    toRelationInput,
    validateRelations,
    type RelationRow
  } from '#lib/collection-relations.ts';
  import { MAX_ANNOTATION } from '#lib/collection-form.ts';
  import { applyLabel, requiresConfirmation, worstClass } from '#lib/plan.ts';
  import { live } from '#lib/stores/live.svelte.ts';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import PlanView from './PlanView.svelte';

  interface Props {
    guided?: boolean;
    collection: Collection;
    /** Every collection of the schema, to offer the targets. */
    collections: readonly Collection[];
  }

  let { collection, collections, guided = false }: Props = $props();

  const columns: Column[] = [
    { key: 'name', label: 'Relation' },
    { key: 'kind', label: 'Kind' },
    { key: 'target', label: 'Target' },
    { key: 'on_delete', label: 'On delete' },
    { key: 'required', label: 'Required' },
    { key: 'inverse', label: 'Inverse' },
    { key: 'actions', label: 'Actions', hideLabel: true }
  ];

  const relations = $derived(collection.relations ?? []);
  const targets = $derived(relationTargets(collections, collection.name));
  const canRelate = $derived((collection.mode ?? 'typed') === 'typed');

  /** The row being added or edited. */
  let row = $state<RelationRow>(newRelationRow());
  let formOpen = $state(false);
  /** The saved relation being edited; null while adding. */
  let saved = $state<Relation | null>(null);
  let showErrors = $state(false);
  /** A previewed change waiting for its confirmation. */
  let pending = $state<'add' | 'update' | 'drop' | null>(null);
  let pendingRow = $state<RelationRow | null>(null);
  let pendingRelation = $state<Relation | null>(null);
  let plan = $state<PlanStep[] | null>(null);
  let busy = $state(false);
  let error = $state('');
  let notice = $state('');

  const rowError = $derived(
    formOpen
      ? validateRelations([row], {
          source: collection.name,
          mode: collection.mode,
          fields: collection.fields,
          collections,
          existing: relations.filter((r) => r !== saved).map((r) => r.name)
        })[row.key]
      : undefined
  );
  const onDeleteOptions = $derived(row.kind === 'many_to_many' ? ['restrict', 'cascade'] : ON_DELETE_RULES);

  const confirmTitle = $derived(
    pending === 'add'
      ? `Add relation ${pendingRow?.name ?? ''} to ${collection.name}?`
      : pending === 'update'
        ? `Update relation ${pendingRelation?.name ?? ''} of ${collection.name}?`
        : `Drop relation ${pendingRelation?.name ?? ''} from ${collection.name}?`
  );

  export function openAdd(target = "") {
    if (busy) return;
    saved = null;
    row = newRelationRow({ target, name: target });
    formOpen = true;
    showErrors = false;
    error = '';
    notice = '';
  }

  export function openEdit(relation: Relation) {
    saved = relation;
    row = relationToRow(relation);
    formOpen = true;
    showErrors = false;
    error = '';
    notice = '';
  }

  function closeForm() {
    if (busy) return;
    formOpen = false;
    saved = null;
  }

  /** The delete rule follows the kind (ADR-019 defaults); a many-to-many has no required flag. */
  function kindChanged() {
    row.on_delete = defaultOnDelete(row.kind);
    if (row.kind === 'many_to_many') row.required = false;
  }

  async function previewForm() {
    if (busy) return;
    showErrors = true;
    error = '';
    if (rowError) return;
    if (saved && isEmptyPatch(relationPatch(saved, row))) {
      error = 'Nothing to change. Name, kind and target cannot change: drop the relation and add it again.';
      return;
    }
    busy = true;
    try {
      const next = saved
        ? await api.updateRelation(collection.name, saved.name, relationPatch(saved, row), { dryRun: true })
        : await api.addRelation(collection.name, toRelationInput(row), { dryRun: true });
      pendingRow = { ...row };
      pendingRelation = saved;
      pending = saved ? 'update' : 'add';
      plan = next.plan;
      formOpen = false;
      saved = null;
    } catch (e) {
      error = describeError(e);
    } finally {
      busy = false;
    }
  }

  async function previewDrop(relation: Relation) {
    if (busy) return;
    error = '';
    notice = '';
    busy = true;
    try {
      const next = await api.deleteRelation(collection.name, relation.name, { dryRun: true });
      pending = 'drop';
      pendingRelation = relation;
      pendingRow = null;
      plan = next.plan;
    } catch (e) {
      error = describeError(e);
    } finally {
      busy = false;
    }
  }

  function cancelPlan() {
    if (busy) return;
    plan = null;
    pending = null;
    pendingRow = null;
    pendingRelation = null;
  }

  async function apply() {
    if (!plan || !pending || busy) return;
    busy = true;
    error = '';
    let keepPlan = false;
    try {
      const confirm = requiresConfirmation(plan);
      if (pending === 'add' && pendingRow) {
        await api.addRelation(collection.name, toRelationInput(pendingRow), { confirm });
        notice = `Relation ${pendingRow.name} added.`;
      } else if (pending === 'update' && pendingRow && pendingRelation) {
        const patch = relationPatch(pendingRelation, pendingRow);
        await api.updateRelation(collection.name, pendingRelation.name, patch, { confirm });
        notice = `Relation ${pendingRelation.name} updated.`;
      } else if (pending === 'drop' && pendingRelation) {
        await api.deleteRelation(collection.name, pendingRelation.name, { confirm });
        notice = `Relation ${pendingRelation.name} dropped.`;
      }
      await live.refresh();
    } catch (e) {
      if (isConfirmationRequired(e)) {
        // The server's plan differs from what was previewed: show it and ask again.
        plan = e.plan;
        keepPlan = true;
        notice = 'The server now reports a different plan that needs confirmation. Review it below.';
      } else {
        error = describeError(e);
      }
    } finally {
      if (!keepPlan) {
        plan = null;
        pending = null;
        pendingRow = null;
        pendingRelation = null;
      }
      busy = false;
    }
  }
</script>

<section class="relations" aria-label="Relations of {collection.name}" data-testid="relations">
  <div class="head">
    <h3>Relations</h3>
    <button type="button" onclick={() => openAdd()} disabled={busy || !canRelate} data-testid="add-relation">Add relation</button>
  </div>

  {#if !canRelate}
    <p class="muted">Relations need a typed collection.</p>
  {:else if relations.length === 0}
    <p class="muted">No relations yet.</p>
  {:else}
    <DataTable
      caption="Relations of {collection.name}"
      {columns}
      rows={relations}
      rowKey={(r) => r.name}
      testid="relations-table"
    >
      {#snippet cell(r, c)}
        {#if c.key === 'name'}<code>{r.name}</code>
        {:else if c.key === 'kind'}{relationKindLabel(r.kind)}
        {:else if c.key === 'target'}<code>{r.target}</code>
        {:else if c.key === 'on_delete'}{r.on_delete ?? defaultOnDelete(r.kind)}
        {:else if c.key === 'required'}{r.kind === 'many_to_one' ? (r.required ? 'yes' : 'no') : '–'}
        {:else if c.key === 'inverse'}{r.inverse ?? '–'}
        {:else}
          <span class="row-actions">
            <button type="button" onclick={() => openEdit(r)} aria-label="Edit {r.name}" disabled={busy}>Edit</button>
            <button type="button" onclick={() => previewDrop(r)} aria-label="Drop {r.name}" disabled={busy}>Drop</button>
          </span>
        {/if}
      {/snippet}
    </DataTable>
  {/if}

  {#if notice}<p class="notice" role="status" data-testid="relation-saved">{notice}</p>{/if}
  {#if error}<Alert tone="danger">{error}</Alert>{/if}
</section>

{#if formOpen}
  <Dialog
    open
    title={guided ? 'Connect content' : saved ? 'Edit relation ' + saved.name : 'Add a relation to ' + collection.name}
    onclose={closeForm}
    testid="relation-dialog"
  >
    <div class="form">
      {#if guided}
        <ConnectionChoices bind:row {targets} source={collection.name} disabled={busy} saved={!!saved}/>
      {:else}
      <strong>Each item in {collection.name} can link to {row.kind === 'many_to_many' ? 'multiple items' : 'one item'} in {row.target || 'another collection'}.</strong>
      <div class="field">
        <label for="rel-name">Relation name</label>
        <input
          id="rel-name"
          type="text"
          bind:value={row.name}
          disabled={saved !== null || busy}
          autocomplete="off"
          spellcheck="false"
          aria-invalid={showErrors && rowError ? 'true' : undefined}
        />
      </div>
      <div class="field">
        <label for="rel-kind">Kind</label>
        <select id="rel-kind" bind:value={row.kind} onchange={kindChanged} disabled={saved !== null || busy}>
          {#each RELATION_KINDS as kind (kind)}<option value={kind}>{kind === "many_to_one" ? "Just one" : "Multiple"} · {relationKindLabel(kind)}</option>{/each}
        </select>
      </div>
      <div class="field">
        <label for="rel-target">Target collection</label>
        <select id="rel-target" bind:value={row.target} disabled={saved !== null || busy}>
          <option value="">Choose a collection</option>
          {#each targets as target (target)}<option value={target}>{target}</option>{/each}
        </select>
      </div>
      {/if}
      <details open={!guided}>
        <summary>Advanced settings</summary>
      <div class="field">
        <label for="rel-on-delete">On delete</label>
        <select id="rel-on-delete" bind:value={row.on_delete} disabled={busy}>
          {#each onDeleteOptions as rule (rule)}<option value={rule}>{rule}</option>{/each}
        </select>
      </div>
      {#if row.kind === 'many_to_one'}
        <label class="check">
          <input type="checkbox" bind:checked={row.required} disabled={busy} />
          <span>Required: every item must have one</span>
        </label>
      {/if}
      <div class="field">
        <label for="rel-inverse">Inverse name <span class="optional">(optional)</span></label>
        <input id="rel-inverse" type="text" bind:value={row.inverse} disabled={busy} autocomplete="off" spellcheck="false" />
      </div>
      <div class="field">
        <label for="rel-description">Description <span class="optional">(optional)</span></label>
        <textarea id="rel-description" rows="2" maxlength={MAX_ANNOTATION} bind:value={row.description} disabled={busy}></textarea>
      </div>
      <div class="field">
        <label for="rel-agent-hint">Agent hint <span class="optional">(optional)</span></label>
        <textarea id="rel-agent-hint" rows="2" maxlength={MAX_ANNOTATION} bind:value={row.agent_hint} disabled={busy}></textarea>
      </div>
      </details>
      {#if showErrors && rowError}<p class="err" role="alert">{rowError}</p>{/if}
      {#if error}<Alert tone="danger">{error}</Alert>{/if}
    </div>
    {#snippet footer()}
      <button type="button" onclick={closeForm} disabled={busy}>Cancel</button>
      <button type="button" class="primary" onclick={previewForm} disabled={busy} data-testid="preview-relation">
        {busy ? 'Checking…' : 'Preview change'}
      </button>
    {/snippet}
  </Dialog>
{/if}

{#if plan}
  <ConfirmDialog
    open
    title={confirmTitle}
    confirmLabel={pending === 'drop' ? 'Drop relation' : applyLabel(plan)}
    danger={worstClass(plan) === 'destructive'}
    {busy}
    oncancel={cancelPlan}
    onconfirm={apply}
  >
    {#if pending === 'add' && pendingRow}
      {#if pendingRow.kind === 'many_to_many'}
        <p>Creates the junction table that holds the links between {collection.name} and {pendingRow.target}.</p>
      {:else}
        <p>
          Adds the key field <code>{keyFieldName(pendingRow)}</code> to {collection.name}, with a foreign key to
          {pendingRow.target}.
        </p>
      {/if}
    {:else if pending === 'update'}
      <p>Only the delete rule, whether the key is required, the inverse name and the annotations can change.</p>
    {:else if pending === 'drop' && pendingRelation}
      {#if pendingRelation.kind === 'many_to_many'}
        <p>The junction table and every link are deleted. This cannot be undone.</p>
      {:else}
        <p>The column <code>{pendingRelation.name}_id</code> and its values stay, as an ordinary uuid field.</p>
      {/if}
    {/if}
    <PlanView {plan} />
  </ConfirmDialog>
{/if}

<style>
  .relations {
    display: grid;
    gap: var(--space-3);
    margin-top: var(--space-4);
  }
  .head {
    display: flex;
    align-items: center;
    justify-content: space-between;
    gap: var(--space-3);
  }
  .head h3 {
    margin: 0;
  }
  .notice {
    margin: 0;
    color: var(--ok-fg);
  }
  .row-actions {
    display: inline-flex;
    gap: var(--space-2);
  }
  .form {
    display: grid;
    gap: var(--space-3);
  }
  .form .field {
    display: grid;
    gap: var(--space-1);
  }
  .form textarea {
    width: 100%;
    resize: vertical;
    font: inherit;
  }
  .check {
    display: flex;
    align-items: center;
    gap: var(--space-2);
  }
  .optional {
    color: var(--text-muted);
    font-weight: normal;
    font-size: var(--text-sm);
  }
  .err {
    margin: 0;
    color: var(--danger-fg);
    font-size: var(--text-sm);
  }
</style>
