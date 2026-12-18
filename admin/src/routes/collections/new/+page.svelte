<script lang="ts">
  import Alert from '#lib/components/kit/Alert.svelte';
  import {
    api,
    describeError,
    isConfirmationRequired,
    COLLECTION_MODES,
    FIELD_TYPES,
    ON_DELETE_RULES,
    RELATION_KINDS,
    type PlanStep
  } from '#lib/api/index.ts';
  import AdminOnly from '#lib/components/AdminOnly.svelte';
  import PlanView from '#lib/components/PlanView.svelte';
  import {
    defaultOnDelete,
    isValidRelations,
    newRelationRow,
    relationKindLabel,
    relationTargets,
    toRelationInputs,
    validateRelations,
    type RelationRow
  } from '#lib/collection-relations.ts';
  import {
    IDENTIFIER,
    MAX_ANNOTATION,
    isValid,
    newRow,
    toRequest,
    validateForm,
    type CollectionNotes,
    type FieldRow
  } from '#lib/collection-form.ts';
  import {
    MAX_ATTRIBUTES_LIMIT,
    hasFlexPart,
    isValidStorage,
    maxAttributesError,
    modeHint,
    modeLabel,
    newModeSettings,
    storageLabel,
    validateStorage,
    type ModeSettings
  } from '#lib/collection-mode.ts';
  import { applyLabel, requiresConfirmation, risky } from '#lib/plan.ts';
  import { live } from '#lib/stores/live.svelte.ts';

  type Step = 'edit' | 'review' | 'done';

  let name = $state('');
  let enableWorkflow = $state(false);
  let notes = $state<CollectionNotes>({ description: '', agent_hint: '' });
  let rows = $state<FieldRow[]>([newRow()]);
  let relations = $state<RelationRow[]>([]);
  let mode = $state<ModeSettings>(newModeSettings());
  let step = $state<Step>('edit');
  let plan = $state<PlanStep[]>([]);
  let busy = $state(false);
  let error = $state<string | null>(null);
  let notice = $state<string | null>(null);
  let appliedVersion = $state<number | null>(null);
  let appliedName = $state('');
  let showErrors = $state(false);

  const errors = $derived(validateForm(name, rows, notes, enableWorkflow));
  /** Relations need typed collections on both sides (ADR-019). */
  const relationsAllowed = $derived(mode.mode === 'typed');
  const relationErrors = $derived(
    relationsAllowed
      ? validateRelations(relations, {
          source: name.trim(),
          mode: mode.mode,
          fields: rows,
          collections: live.schema?.collections ?? []
        })
      : {}
  );
  const storageErrors = $derived(
    validateStorage(
      rows.map((r) => ({ name: r.name.trim(), storage: r.storage })),
      mode.mode,
      {
        workflow: enableWorkflow,
        relationKeys: relations
          .filter((r) => r.kind === 'many_to_one')
          .map((r) => r.name.trim() + '_id'),
        max_attributes: mode.max_attributes
      }
    )
  );
  const modeError = $derived(hasFlexPart(mode.mode) ? maxAttributesError(mode.max_attributes) : undefined);
  const blocked = $derived(
    !isValid(errors) ||
      !isValidRelations(relationErrors) ||
      !isValidStorage(storageErrors) ||
      !!modeError ||
      (!relationsAllowed && relations.length > 0)
  );
  /** The typed collections, plus this one while it is being named. */
  const targets = $derived(
    relationTargets(live.schema?.collections ?? [], IDENTIFIER.test(name.trim()) ? name.trim() : undefined)
  );
  const needsConfirm = $derived(requiresConfirmation(plan));
  const locked = $derived(step !== 'edit' || busy);

  function addRow() {
    rows.push(newRow());
  }

  function removeRow(key: number) {
    rows = rows.filter((r) => r.key !== key);
  }

  function addRelation() {
    relations.push(newRelationRow());
  }

  function removeRelation(key: number) {
    relations = relations.filter((r) => r.key !== key);
  }

  /** The delete rule follows the kind (ADR-019 defaults); a many-to-many has no required flag. */
  function kindChanged(rel: RelationRow) {
    rel.on_delete = defaultOnDelete(rel.kind);
    if (rel.kind === 'many_to_many') rel.required = false;
  }

  const onDeleteOptions = (rel: RelationRow) =>
    rel.kind === 'many_to_many' ? ['restrict', 'cascade'] : ON_DELETE_RULES;

  /** The create request, with the relations when there are any. */
  function request() {
    const body = toRequest(name, rows, notes, enableWorkflow, mode);
    if (relationsAllowed && relations.length) body.relations = toRelationInputs(relations);
    return body;
  }

  async function preview(event: SubmitEvent) {
    event.preventDefault();
    showErrors = true;
    if (blocked) return;
    busy = true;
    error = null;
    notice = null;
    try {
      const res = await api.createCollection(request(), { dryRun: true });
      plan = res.plan;
      step = 'review';
    } catch (e) {
      if (isConfirmationRequired(e)) {
        plan = e.plan;
        step = 'review';
      } else {
        error = describeError(e);
      }
    } finally {
      busy = false;
    }
  }

  async function apply() {
    busy = true;
    error = null;
    notice = null;
    try {
      const res = await api.createCollection(request(), {
        confirm: needsConfirm
      });
      appliedVersion = res.version;
      appliedName = name.trim();
      plan = res.plan;
      step = 'done';
      void live.refresh();
    } catch (e) {
      if (isConfirmationRequired(e)) {
        // The server's plan differs from what was previewed: show it and ask again.
        plan = e.plan;
        notice = 'The server now reports a different plan that needs confirmation. Review it below.';
      } else {
        error = describeError(e);
      }
    } finally {
      busy = false;
    }
  }

  function backToEdit() {
    step = 'edit';
    plan = [];
    error = null;
    notice = null;
  }

  function reset() {
    name = '';
    enableWorkflow = false;
    notes = { description: '', agent_hint: '' };
    rows = [newRow()];
    relations = [];
    mode = newModeSettings();
    plan = [];
    step = 'edit';
    showErrors = false;
    error = null;
    notice = null;
  }
</script>

<svelte:head>
  <title>New collection · Contentera admin</title>
</svelte:head>

<h1>New collection</h1>

<AdminOnly>

{#if step === 'done'}
  <div class="card ok" role="status" data-testid="applied">
    <p>
      Collection <code>{appliedName}</code> created. Schema is now at version
      <strong>{appliedVersion}</strong>.
    </p>
    <PlanView {plan} />
    <p class="actions">
      <a href="/">View data model</a>
      <button type="button" onclick={reset}>Create another</button>
    </p>
  </div>
{:else}
  <form onsubmit={preview} novalidate>
    <div class="field">
      <label for="col-name">Collection name</label>
      <input
        id="col-name"
        type="text"
        bind:value={name}
        disabled={locked}
        autocomplete="off"
        spellcheck="false"
        placeholder="e.g. articles"
        aria-invalid={showErrors && errors.name ? 'true' : undefined}
        aria-describedby={showErrors && errors.name ? 'col-name-err' : undefined}
      />
      {#if showErrors && errors.name}<p class="err" id="col-name-err">{errors.name}</p>{/if}
    </div>

    <fieldset disabled={locked}>
      <legend>Storage mode</legend>
      <div class="field">
        <label for="col-mode">Mode</label>
        <select id="col-mode" bind:value={mode.mode} data-testid="col-mode">
          {#each COLLECTION_MODES as m (m)}<option value={m}>{modeLabel(m)}</option>{/each}
        </select>
        <p class="muted">{modeHint(mode.mode)}</p>
      </div>
      {#if hasFlexPart(mode.mode)}
        <label class="check">
          <input type="checkbox" bind:checked={mode.infer_attributes} data-testid="infer-attributes" />
          <span>Define unknown fields from written values</span>
        </label>
        <div class="field">
          <label for="col-max-attributes">Most attributes</label>
          <input
            id="col-max-attributes"
            type="number"
            min="1"
            max={MAX_ATTRIBUTES_LIMIT}
            step="1"
            bind:value={mode.max_attributes}
            data-testid="max-attributes"
            aria-invalid={showErrors && modeError ? 'true' : undefined}
            aria-describedby={showErrors && modeError ? 'col-max-attributes-err' : undefined}
          />
          {#if showErrors && modeError}<p class="err" id="col-max-attributes-err">{modeError}</p>{/if}
        </div>
      {/if}
    </fieldset>

    <div class="notes">
      <div class="field">
        <label for="col-description">Description <span class="optional">(optional)</span></label>
        <textarea
          id="col-description"
          rows="2"
          maxlength={MAX_ANNOTATION}
          bind:value={notes.description}
          disabled={locked}
          placeholder="What this collection holds, for editors and AI agents"
        ></textarea>
      </div>
      <div class="field">
        <label for="col-agent-hint">Agent hint <span class="optional">(optional)</span></label>
        <textarea
          id="col-agent-hint"
          rows="2"
          maxlength={MAX_ANNOTATION}
          bind:value={notes.agent_hint}
          disabled={locked}
          placeholder="Guidance for AI agents, e.g. how items are written or reviewed"
        ></textarea>
      </div>
      {#if showErrors && errors.notes}<p class="err">{errors.notes}</p>{/if}
    </div>

    <label class="check"><input type="checkbox" bind:checked={enableWorkflow} disabled={locked} /> Draft / publish workflow</label>

    <fieldset disabled={locked}>
      <legend>Fields</legend>
      <div class="rows">
        <div class="row head" class:hybrid={mode.mode === 'hybrid'} aria-hidden="true">
          <span>Name</span><span>Type</span><span class="options">Options</span>
          {#if mode.mode === 'hybrid'}<span>Storage</span>{/if}
          <span></span>
        </div>
        {#each rows as row, i (row.key)}
          <div class="row" class:hybrid={mode.mode === 'hybrid'} data-testid="field-row">
            <div>
              <input
                type="text"
                aria-label="Field {i + 1} name"
                bind:value={row.name}
                autocomplete="off"
                spellcheck="false"
                aria-invalid={showErrors && errors.rows[row.key] ? 'true' : undefined}
              />
              {#if showErrors && (errors.rows[row.key] || storageErrors.rows[i])}
                <p class="err">{errors.rows[row.key] ?? storageErrors.rows[i]}</p>
              {/if}
            </div>
            <select aria-label="Field {i + 1} type" bind:value={row.type}>
              {#each FIELD_TYPES as t (t)}<option value={t}>{t}</option>{/each}
            </select>
            <label class="check"
              ><input type="checkbox" bind:checked={row.nullable} /> <span>Nullable</span></label
            >
            <label class="check"
              ><input type="checkbox" bind:checked={row.unique} /> <span>Unique</span></label
            >
            {#if mode.mode === 'hybrid'}
              <select aria-label="Field {i + 1} storage" bind:value={row.storage} data-testid="field-storage">
                <option value="typed">{storageLabel('typed')}</option>
                <option value="flex">{storageLabel('flex')}</option>
              </select>
            {/if}
            <button
              type="button"
              onclick={() => removeRow(row.key)}
              aria-label="Remove field {i + 1}"
              disabled={rows.length === 1}>Remove</button
            >
            <details class="row-notes">
              <summary>Description and agent hint</summary>
              <textarea
                rows="2"
                maxlength={MAX_ANNOTATION}
                aria-label="Field {i + 1} description"
                placeholder="What this field means (optional)"
                bind:value={row.description}
              ></textarea>
              <textarea
                rows="2"
                maxlength={MAX_ANNOTATION}
                aria-label="Field {i + 1} agent hint"
                placeholder="Guidance for AI agents (optional)"
                bind:value={row.agent_hint}
              ></textarea>
            </details>
          </div>
        {/each}
      </div>
      {#if showErrors && errors.fields}<p class="err">{errors.fields}</p>{/if}
      {#if showErrors && storageErrors.flex}<p class="err">{storageErrors.flex}</p>{/if}
      {#if showErrors && storageErrors.typed}<p class="err">{storageErrors.typed}</p>{/if}
      <button type="button" onclick={addRow}>Add field</button>
    </fieldset>

    {#if !relationsAllowed}
      <p class="muted">Relations need a typed collection: choose the Typed mode to link items of another collection.</p>
      {#if relations.length}
        <p class="err">
          The {relations.length} relation{relations.length === 1 ? '' : 's'} below cannot be saved in this mode.
        </p>
        <button type="button" onclick={() => (relations = [])} disabled={locked} data-testid="clear-relations">
          Remove relations
        </button>
      {/if}
    {/if}
    <fieldset disabled={locked || !relationsAllowed}>
      <legend>Relations</legend>
      {#if relations.length === 0}
        <p class="muted">No relations. A relation links items of another collection; both must be typed.</p>
      {/if}
      <div class="rows">
        {#each relations as rel, i (rel.key)}
          <div class="row rel-row" data-testid="relation-row">
            <div>
              <input
                type="text"
                aria-label="Relation {i + 1} name"
                bind:value={rel.name}
                autocomplete="off"
                spellcheck="false"
                aria-invalid={showErrors && relationErrors[rel.key] ? 'true' : undefined}
              />
              {#if showErrors && relationErrors[rel.key]}<p class="err">{relationErrors[rel.key]}</p>{/if}
            </div>
            <select aria-label="Relation {i + 1} kind" bind:value={rel.kind} onchange={() => kindChanged(rel)}>
              {#each RELATION_KINDS as kind (kind)}<option value={kind}>{relationKindLabel(kind)}</option>{/each}
            </select>
            <select aria-label="Relation {i + 1} target" bind:value={rel.target}>
              <option value="">Choose a collection</option>
              {#each targets as target (target)}<option value={target}>{target}</option>{/each}
            </select>
            <select aria-label="Relation {i + 1} on delete" bind:value={rel.on_delete}>
              {#each onDeleteOptions(rel) as rule (rule)}<option value={rule}>{rule}</option>{/each}
            </select>
            <label class="check">
              <input type="checkbox" bind:checked={rel.required} disabled={rel.kind !== 'many_to_one'} />
              <span>Required</span>
            </label>
            <button type="button" onclick={() => removeRelation(rel.key)} aria-label="Remove relation {i + 1}">Remove</button>
            <div class="rel-inverse">
              <label for="rel-inverse-{rel.key}">Inverse name <span class="optional">(optional)</span></label>
              <input
                id="rel-inverse-{rel.key}"
                type="text"
                bind:value={rel.inverse}
                autocomplete="off"
                spellcheck="false"
              />
            </div>
          </div>
        {/each}
      </div>
      <button type="button" onclick={addRelation} data-testid="add-relation">Add relation</button>
    </fieldset>

    {#if step === 'edit'}
      <p class="actions">
        <button type="submit" class="primary" disabled={busy}>
          {busy ? 'Checking…' : 'Preview migration'}
        </button>
      </p>
    {/if}
  </form>

  {#if error}<Alert tone="danger">{error}</Alert>{/if}

  {#if step === 'review'}
    <section class="review" aria-labelledby="plan-h" data-testid="plan-review">
      <h2 id="plan-h">Migration plan</h2>
      {#if notice}<Alert tone="warn">{notice}</Alert>{/if}
      <PlanView {plan} />

      {#if needsConfirm}
        <Alert tone="warn">
          This plan contains {risky(plan).length} rewrite or destructive
          {risky(plan).length === 1 ? 'step' : 'steps'}. Nothing runs until you confirm.
        </Alert>
      {/if}

      <p class="actions">
        <button type="button" onclick={backToEdit} disabled={busy}>Back to edit</button>
        <button
          type="button"
          class={needsConfirm ? 'danger' : 'primary'}
          onclick={apply}
          disabled={busy}
          data-testid="apply"
        >
          {busy ? 'Applying…' : applyLabel(plan)}
        </button>
      </p>
    </section>
  {/if}
{/if}
</AdminOnly>

<style>
  form {
    display: grid;
    gap: var(--space-4);
  }
  .field {
    display: grid;
    gap: var(--space-1);
    max-width: 24rem;
  }
  fieldset {
    border: 1px solid var(--border);
    border-radius: var(--radius-2);
    background: var(--surface);
    padding: var(--space-4);
    display: grid;
    gap: var(--space-3);
    min-width: 0;
  }
  fieldset > button {
    justify-self: start;
  }
  legend {
    padding: 0 var(--space-2);
    font-weight: 600;
  }
  .rows {
    display: grid;
    gap: var(--space-2);
  }
  .row {
    display: grid;
    grid-template-columns: minmax(8rem, 2fr) minmax(7rem, 1fr) 6rem 6rem auto;
    gap: var(--space-3);
    align-items: start;
  }
  .notes {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(16rem, 1fr));
    gap: var(--space-3);
    max-width: 48rem;
  }
  .notes .field {
    max-width: none;
  }
  .notes textarea,
  .row-notes textarea {
    width: 100%;
    resize: vertical;
    font: inherit;
  }
  .optional {
    color: var(--text-muted);
    font-weight: normal;
    font-size: var(--text-sm);
  }
  .row-notes {
    grid-column: 1 / -1;
    display: grid;
    gap: var(--space-2);
  }
  .row-notes summary {
    cursor: pointer;
    font-size: var(--text-sm);
    color: var(--text-muted);
  }
  .row-notes textarea + textarea {
    margin-top: var(--space-2);
  }
  .row.hybrid {
    grid-template-columns: minmax(8rem, 2fr) minmax(7rem, 1fr) 6rem 6rem minmax(8rem, 1fr) auto;
  }
  .row.head {
    font-size: var(--text-sm);
    color: var(--text-muted);
  }
  .row.head .options {
    grid-column: span 2;
  }
  .row input[type='text'] {
    width: 100%;
  }
  .check {
    display: flex;
    align-items: center;
    gap: var(--space-2);
    padding-top: var(--space-2);
  }
  .err {
    margin: var(--space-1) 0 0;
    color: var(--danger-fg);
    font-size: var(--text-sm);
  }
  .actions {
    display: flex;
    gap: var(--space-3);
    align-items: center;
    margin: var(--space-4) 0 0;
  }
  .review {
    margin-top: var(--space-5);
  }
  .card.ok {
    border-color: var(--ok-fg);
  }
  .rel-row {
    grid-template-columns: minmax(8rem, 2fr) minmax(8rem, 1fr) minmax(8rem, 1fr) minmax(7rem, 1fr) 6rem auto;
  }
  .rel-inverse {
    grid-column: 1 / -1;
    display: grid;
    gap: var(--space-1);
    max-width: 24rem;
  }
  @media (max-width: 40rem) {
    .row,
    .row.hybrid {
      grid-template-columns: 1fr 1fr;
    }
    .row.head {
      display: none;
    }
  }
</style>
