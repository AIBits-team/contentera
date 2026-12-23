<script lang="ts">
  import { generatedName, MAX_DISPLAY_NAME } from '#lib/collection-name.ts';
  import RelationshipMap from '#lib/components/RelationshipMap.svelte';
  import { starters } from '#lib/starters.ts';
  import { Dialog } from '#lib/components/kit/index.ts';
  import { tick } from 'svelte';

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
  let notes = $state<CollectionNotes>({ display_name: '', description: '', agent_hint: '' });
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

  const labels = {
    string: 'Short answer', text: 'Long answer', integer: 'Whole number',
    bigint: 'Large integer', decimal: 'Decimal', boolean: 'Yes or no',
    timestamp: 'Date and time', uuid: 'UUID', json: 'JSON'
  };
  let choosing = $state(true);
  let starter = $state<typeof starters[number]>();
  let pendingLink = $state<RelationRow>();
  let showMap = $state(false);

  async function choose(template: typeof starters[number]) {
    choosing = false;
    starter = template;
    if (template.fields.length) {
      name = template.key;
      enableWorkflow = name === 'articles';
      rows = template.fields.map(f => newRow({name:f.name,type:f.type,nullable:!f.required}));
    }
    await tick();
    document.getElementById('col-name')?.focus();
  }

  function draftLink(_source: string, target: string) {
    choosing = false;
    pendingLink = newRelationRow({ name: target, target });
  }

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
    choosing = false;
    rows.push(newRow());
  }

  function removeRow(key: number) {
    rows = rows.filter((r) => r.key !== key);
  }

  function addRelation() {
    choosing = false;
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
    choosing = true;
    starter = undefined;
    showMap = false;
    name = '';
    enableWorkflow = false;
    notes = { display_name: '', description: '', agent_hint: '' };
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
  {#if choosing && !locked}
    <h2>What do you want to manage?</h2>
    <p class="muted">Pick a starting point. You can change every field before saving.</p>
    <div class="starters">
      {#each starters as template (template.key)}
        <button type="button" onclick={() => choose(template)}>
          <img src="/{template.key}.svg" alt="" style:background={template.bg}/>
          <strong>{template.title}</strong>
          <span>{template.subtitle}</span>
        </button>
      {/each}
    </div>
  {/if}
  <div class="builder">
  <form onsubmit={preview} novalidate oninput={() => choosing = false}>
    <h2>Set up your collection</h2>
    <small>Use lowercase names with underscores for spaces, like team_members.</small>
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
    <div class="field">
      <label for="col-display">Display name <span class="optional">(optional)</span></label>
      <input
        id="col-display"
        type="text"
        bind:value={notes.display_name}
        disabled={locked}
        maxlength={MAX_DISPLAY_NAME}
        autocomplete="off"
        placeholder={generatedName(name.trim()) || 'e.g. News articles'}
      />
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
              {#each FIELD_TYPES as t (t)}<option value={t}>{labels[t]}</option>{/each}
            </select>
            <label class="check"
              ><input type="checkbox" aria-label="Optional (Nullable)" bind:checked={row.nullable} /> <span>Optional</span></label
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

    <details class="advanced" open={!starter || mode.mode !== 'typed' || !!(showErrors && errors.notes)}>
      <summary>Advanced settings · Storage, description and AI hints</summary>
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

    </details>
    {#if relationsAllowed && !locked && live.schema?.collections.length}
      <button type="button" aria-expanded={showMap} onclick={() => showMap = !showMap}>
        {showMap ? 'Hide relationship map' : 'Connect using relationship map'}
      </button>
      {#if showMap}
        {#key name}
          <RelationshipMap collections={live.schema.collections} source={name.trim() || 'New collection'} links={relations} connect={draftLink}/>
        {/key}
      {/if}
    {/if}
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
              {#each RELATION_KINDS as kind (kind)}<option value={kind}>{kind === "many_to_one" ? "Just one" : "Multiple"} · {relationKindLabel(kind)}</option>{/each}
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
  <aside class="card entry" aria-label="Entry preview">
    <small>Entry preview</small>
    <h2>{name.replaceAll('_',' ') || 'New collection'}</h2>
    <p class="muted">Example only. Sample answers won’t be saved.</p>
    {#each rows as row (row.key)}
      <strong>{row.name.replaceAll('_',' ') || 'New field'}{row.nullable ? '' : ' *'}</strong>
      <div class="answer" class:long={row.type === 'text'}>
        {starter?.fields.find(f => f.name === row.name && f.type === row.type)?.sample ?? labels[row.type]}
      </div>
    {/each}
    {#each relations as rel (rel.key)}
      <strong>{rel.name || 'New connection'}{rel.required ? ' *' : ''}</strong>
      <div class="answer">{rel.kind === 'many_to_one' ? 'Choose one' : 'Choose multiple'} from {rel.target || '…'} ▾</div>
    {/each}
    <small>* Required</small>
  </aside>
  </div>

  {#if pendingLink}
    {@const link = pendingLink}
    <Dialog open title="Connect content" onclose={() => pendingLink = undefined}>
      <p>For each item in {name || 'this collection'}, how many items from {link.target} can an editor choose?</p>
      <label class="field">Choices
        <select bind:value={link.kind} onchange={() => kindChanged(link)}>
          <option value="many_to_one">Just one</option>
          <option value="many_to_many">Multiple</option>
        </select>
      </label>
      <label class="field">Connection name <input bind:value={link.name}/></label>
      {#snippet footer()}
        <button onclick={() => pendingLink = undefined}>Cancel</button>
        <button disabled={!link.name.trim()} onclick={() => {
          relations.push(link);
          pendingLink = undefined;
        }}>Add connection</button>
      {/snippet}
    </Dialog>
  {/if}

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
  .advanced summary { cursor:pointer; padding-block:10px }
  .starters { display:grid; grid-template-columns:repeat(auto-fit,minmax(min(100%,155px),1fr)); gap:14px; margin:20px 0 32px }
  .starters button { padding:6px 6px 16px; border-color:transparent; border-radius:var(--radius-card); background:var(--surface); box-shadow:var(--shadow); font-weight:400; display:grid; align-content:start; gap:8px; text-align:left; white-space:normal }
  .starters button:hover { background:var(--surface); box-shadow:var(--shadow-raised) }
  .starters img { width:100%; height:110px; border-radius:var(--radius-2) }
  .starters strong,.starters span { margin:0 8px }
  .starters span,small { color:var(--text-muted); font-size:var(--text-sm) }
  .builder { display:grid; gap:24px; align-items:start; container-type:inline-size }
  .builder form,.entry { min-width:0; overflow-wrap:anywhere }
  .entry h2,.entry strong { text-transform:capitalize }
  .answer { padding:12px; border:1px solid var(--border); border-radius:var(--radius-2); margin:6px 0 18px; color:var(--text-muted) }
  .long { min-height:80px }
  @media (min-width: 78rem) {
    .builder { grid-template-columns:minmax(0,1fr) minmax(240px,27%) }
    .entry { position:sticky; top:24px; max-height:85vh; overflow:auto }
  }
  @container (max-width: 1140px) {
    .builder .row,.builder .row.hybrid,.builder .row.rel-row { grid-template-columns:repeat(2,minmax(0,1fr)) }
    .builder .row.head { display:none }
  }
  .row > * { min-width:0 }
  .row select { max-width:100% }
  .notes { grid-template-columns:repeat(auto-fit,minmax(min(100%,16rem),1fr)) }
  .row { border-bottom:1px solid var(--border-soft); padding-bottom:10px }
  form { grid-template-columns:minmax(0,1fr) }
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
    border: 0;
    border-radius: var(--radius-card);
    background: var(--surface);
    box-shadow: var(--shadow);
    padding: var(--space-5);
    display: grid;
    gap: var(--space-3);
    min-width: 0;
  }
  fieldset > button {
    justify-self: start;
  }
  /* Floated, so the panel has no notch where a legend would cut its edge. */
  legend {
    float: left;
    padding: 0;
    font: 600 var(--text-card) / 1.12 var(--display-font);
    letter-spacing: var(--tracking-heading);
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
    background: var(--ok-bg);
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
