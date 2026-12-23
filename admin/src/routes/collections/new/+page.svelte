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

  const fieldsetClass = 'grid min-w-0 gap-3 rounded-lg border-0 bg-panel p-6 shadow-card';
  const captionClass =
    '[float:left] p-0 font-display text-card leading-heading font-semibold tracking-heading';
  const fieldClass = 'w-full resize-y [font:inherit] [.row-notes_textarea+&]:mt-2';
</script>

<svelte:head>
  <title>New collection · Contentera admin</title>
</svelte:head>

<h1>New collection</h1>

<AdminOnly>

{#if step === 'done'}
  <div class="card bg-ok-bg" role="status" data-testid="applied">
    <p>
      Collection <code>{appliedName}</code> created. Schema is now at version
      <strong>{appliedVersion}</strong>.
    </p>
    <PlanView {plan} />
    <p class="actions mx-0 mt-4 mb-0 flex items-center gap-3">
      <a href="/">View data model</a>
      <button type="button" onclick={reset}>Create another</button>
    </p>
  </div>
{:else}
  {#if choosing && !locked}
    <h2>What do you want to manage?</h2>
    <p class="text-muted">Pick a starting point. You can change every field before saving.</p>
    <div class="mt-5 mb-8 grid grid-cols-[repeat(auto-fit,minmax(min(100%,155px),1fr))] gap-3.5">
      {#each starters as template (template.key)}
        <button class="grid content-start gap-2 rounded-lg border-transparent bg-panel px-1.5 pt-1.5 pb-4 text-left font-normal whitespace-normal shadow-card hover:bg-panel hover:shadow-raised" type="button" onclick={() => choose(template)}>
          <img class="h-27.5 w-full rounded-md" src="/{template.key}.svg" alt="" style:background={template.bg}/>
          <strong class="mx-2">{template.title}</strong>
          <span class="mx-2 text-sm text-muted">{template.subtitle}</span>
        </button>
      {/each}
    </div>
  {/if}
  <div class="@container grid items-start gap-6 min-[1248px]:grid-cols-[minmax(0,1fr)_minmax(240px,27%)]">
  <form class="grid min-w-0 grid-cols-1 gap-4 wrap-anywhere" onsubmit={preview} novalidate oninput={() => choosing = false}>
    <h2>Set up your collection</h2>
    <small class="text-sm text-muted">Use lowercase names with underscores for spaces, like team_members.</small>
    <div class="grid max-w-96 gap-1">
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
      {#if showErrors && errors.name}<p class="mx-0 mt-1 mb-0 text-sm text-danger-fg" id="col-name-err">{errors.name}</p>{/if}
    </div>
    <div class="grid max-w-96 gap-1">
      <label for="col-display">Display name <span class="text-sm [font-weight:normal] text-muted">(optional)</span></label>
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

    <label class="flex items-center gap-2 pt-2"><input type="checkbox" bind:checked={enableWorkflow} disabled={locked} /> Draft / publish workflow</label>

    <fieldset class={fieldsetClass} disabled={locked}>
      <legend class={captionClass}>Fields</legend>
      <div class="grid gap-2">
        <div class="grid grid-cols-[minmax(8rem,2fr)_minmax(7rem,1fr)_6rem_6rem_auto] items-start gap-3 border-b border-line-soft pb-2.5 text-sm text-muted max-sm:hidden max-sm:grid-cols-[1fr_1fr] @max-[1140px]:hidden @max-[1140px]:grid-cols-2 [&.hybrid]:grid-cols-[minmax(8rem,2fr)_minmax(7rem,1fr)_6rem_6rem_minmax(8rem,1fr)_auto] max-sm:[&.hybrid]:grid-cols-[1fr_1fr] @max-[1140px]:[&.hybrid]:grid-cols-2" class:hybrid={mode.mode === 'hybrid'} aria-hidden="true">
          <span class="min-w-0">Name</span><span class="min-w-0">Type</span><span class="options col-span-2 min-w-0">Options</span>
          {#if mode.mode === 'hybrid'}<span class="min-w-0">Storage</span>{/if}
          <span class="min-w-0"></span>
        </div>
        {#each rows as row, i (row.key)}
          <div class="grid grid-cols-[minmax(8rem,2fr)_minmax(7rem,1fr)_6rem_6rem_auto] items-start gap-3 border-b border-line-soft pb-2.5 max-sm:grid-cols-[1fr_1fr] @max-[1140px]:grid-cols-2 [&.hybrid]:grid-cols-[minmax(8rem,2fr)_minmax(7rem,1fr)_6rem_6rem_minmax(8rem,1fr)_auto] max-sm:[&.hybrid]:grid-cols-[1fr_1fr] @max-[1140px]:[&.hybrid]:grid-cols-2" class:hybrid={mode.mode === 'hybrid'} data-testid="field-row">
            <div class="min-w-0">
              <input class="w-full"
                type="text"
                aria-label="Field {i + 1} name"
                bind:value={row.name}
                autocomplete="off"
                spellcheck="false"
                aria-invalid={showErrors && errors.rows[row.key] ? 'true' : undefined}
              />
              {#if showErrors && (errors.rows[row.key] || storageErrors.rows[i])}
                <p class="mx-0 mt-1 mb-0 text-sm text-danger-fg">{errors.rows[row.key] ?? storageErrors.rows[i]}</p>
              {/if}
            </div>
            <select class="max-w-full min-w-0" aria-label="Field {i + 1} type" bind:value={row.type}>
              {#each FIELD_TYPES as t (t)}<option value={t}>{labels[t]}</option>{/each}
            </select>
            <label class="flex min-w-0 items-center gap-2 pt-2"
              ><input type="checkbox" aria-label="Optional (Nullable)" bind:checked={row.nullable} /> <span>Optional</span></label
            >
            <label class="flex min-w-0 items-center gap-2 pt-2"
              ><input type="checkbox" bind:checked={row.unique} /> <span>Unique</span></label
            >
            {#if mode.mode === 'hybrid'}
              <select class="max-w-full min-w-0" aria-label="Field {i + 1} storage" bind:value={row.storage} data-testid="field-storage">
                <option value="typed">{storageLabel('typed')}</option>
                <option value="flex">{storageLabel('flex')}</option>
              </select>
            {/if}
            <button class="min-w-0"
              type="button"
              onclick={() => removeRow(row.key)}
              aria-label="Remove field {i + 1}"
              disabled={rows.length === 1}>Remove</button
            >
            <details class="row-notes col-span-full grid min-w-0 gap-2">
              <summary class="cursor-pointer text-sm text-muted">Description and agent hint</summary>
              <textarea class={fieldClass}
                rows="2"
                maxlength={MAX_ANNOTATION}
                aria-label="Field {i + 1} description"
                placeholder="What this field means (optional)"
                bind:value={row.description}
              ></textarea>
              <textarea class={fieldClass}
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
      {#if showErrors && errors.fields}<p class="mx-0 mt-1 mb-0 text-sm text-danger-fg">{errors.fields}</p>{/if}
      {#if showErrors && storageErrors.flex}<p class="mx-0 mt-1 mb-0 text-sm text-danger-fg">{storageErrors.flex}</p>{/if}
      {#if showErrors && storageErrors.typed}<p class="mx-0 mt-1 mb-0 text-sm text-danger-fg">{storageErrors.typed}</p>{/if}
      <button class="justify-self-start" type="button" onclick={addRow}>Add field</button>
    </fieldset>

    <details open={!starter || mode.mode !== 'typed' || !!(showErrors && errors.notes)}>
      <summary class="cursor-pointer py-2.5">Advanced settings · Storage, description and AI hints</summary>
    <fieldset class={fieldsetClass} disabled={locked}>
      <legend class={captionClass}>Storage mode</legend>
      <div class="grid max-w-96 gap-1">
        <label for="col-mode">Mode</label>
        <select id="col-mode" bind:value={mode.mode} data-testid="col-mode">
          {#each COLLECTION_MODES as m (m)}<option value={m}>{modeLabel(m)}</option>{/each}
        </select>
        <p class="text-muted">{modeHint(mode.mode)}</p>
      </div>
      {#if hasFlexPart(mode.mode)}
        <label class="flex items-center gap-2 pt-2">
          <input type="checkbox" bind:checked={mode.infer_attributes} data-testid="infer-attributes" />
          <span>Define unknown fields from written values</span>
        </label>
        <div class="grid max-w-96 gap-1">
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
          {#if showErrors && modeError}<p class="mx-0 mt-1 mb-0 text-sm text-danger-fg" id="col-max-attributes-err">{modeError}</p>{/if}
        </div>
      {/if}
    </fieldset>

    <div class="grid max-w-192 grid-cols-[repeat(auto-fit,minmax(min(100%,16rem),1fr))] gap-3">
      <div class="grid max-w-none gap-1">
        <label for="col-description">Description <span class="text-sm [font-weight:normal] text-muted">(optional)</span></label>
        <textarea class={fieldClass}
          id="col-description"
          rows="2"
          maxlength={MAX_ANNOTATION}
          bind:value={notes.description}
          disabled={locked}
          placeholder="What this collection holds, for editors and AI agents"
        ></textarea>
      </div>
      <div class="grid max-w-none gap-1">
        <label for="col-agent-hint">Agent hint <span class="text-sm [font-weight:normal] text-muted">(optional)</span></label>
        <textarea class={fieldClass}
          id="col-agent-hint"
          rows="2"
          maxlength={MAX_ANNOTATION}
          bind:value={notes.agent_hint}
          disabled={locked}
          placeholder="Guidance for AI agents, e.g. how items are written or reviewed"
        ></textarea>
      </div>
      {#if showErrors && errors.notes}<p class="mx-0 mt-1 mb-0 text-sm text-danger-fg">{errors.notes}</p>{/if}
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
      <p class="text-muted">Relations need a typed collection: choose the Typed mode to link items of another collection.</p>
      {#if relations.length}
        <p class="mx-0 mt-1 mb-0 text-sm text-danger-fg">
          The {relations.length} relation{relations.length === 1 ? '' : 's'} below cannot be saved in this mode.
        </p>
        <button type="button" onclick={() => (relations = [])} disabled={locked} data-testid="clear-relations">
          Remove relations
        </button>
      {/if}
    {/if}
    <fieldset class={fieldsetClass} disabled={locked || !relationsAllowed}>
      <legend class={captionClass}>Relations</legend>
      {#if relations.length === 0}
        <p class="text-muted">No relations. A relation links items of another collection; both must be typed.</p>
      {/if}
      <div class="grid gap-2">
        {#each relations as rel, i (rel.key)}
          <div class="grid grid-cols-[minmax(8rem,2fr)_minmax(8rem,1fr)_minmax(8rem,1fr)_minmax(7rem,1fr)_6rem_auto] items-start gap-3 border-b border-line-soft pb-2.5 max-sm:grid-cols-[1fr_1fr] @max-[1140px]:grid-cols-2" data-testid="relation-row">
            <div class="min-w-0">
              <input class="w-full"
                type="text"
                aria-label="Relation {i + 1} name"
                bind:value={rel.name}
                autocomplete="off"
                spellcheck="false"
                aria-invalid={showErrors && relationErrors[rel.key] ? 'true' : undefined}
              />
              {#if showErrors && relationErrors[rel.key]}<p class="mx-0 mt-1 mb-0 text-sm text-danger-fg">{relationErrors[rel.key]}</p>{/if}
            </div>
            <select class="max-w-full min-w-0" aria-label="Relation {i + 1} kind" bind:value={rel.kind} onchange={() => kindChanged(rel)}>
              {#each RELATION_KINDS as kind (kind)}<option value={kind}>{kind === "many_to_one" ? "Just one" : "Multiple"} · {relationKindLabel(kind)}</option>{/each}
            </select>
            <select class="max-w-full min-w-0" aria-label="Relation {i + 1} target" bind:value={rel.target}>
              <option value="">Choose a collection</option>
              {#each targets as target (target)}<option value={target}>{target}</option>{/each}
            </select>
            <select class="max-w-full min-w-0" aria-label="Relation {i + 1} on delete" bind:value={rel.on_delete}>
              {#each onDeleteOptions(rel) as rule (rule)}<option value={rule}>{rule}</option>{/each}
            </select>
            <label class="flex min-w-0 items-center gap-2 pt-2">
              <input type="checkbox" bind:checked={rel.required} disabled={rel.kind !== 'many_to_one'} />
              <span>Required</span>
            </label>
            <button class="min-w-0" type="button" onclick={() => removeRelation(rel.key)} aria-label="Remove relation {i + 1}">Remove</button>
            <div class="col-span-full grid max-w-96 min-w-0 gap-1">
              <label for="rel-inverse-{rel.key}">Inverse name <span class="text-sm [font-weight:normal] text-muted">(optional)</span></label>
              <input class="w-full"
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
      <button class="justify-self-start" type="button" onclick={addRelation} data-testid="add-relation">Add relation</button>
    </fieldset>

    {#if step === 'edit'}
      <p class="actions mx-0 mt-4 mb-0 flex items-center gap-3">
        <button type="submit" class="primary" disabled={busy}>
          {busy ? 'Checking…' : 'Preview migration'}
        </button>
      </p>
    {/if}
  </form>
  <aside class="card entry min-w-0 wrap-anywhere min-[1248px]:sticky min-[1248px]:top-6 min-[1248px]:max-h-[85vh] min-[1248px]:overflow-auto" aria-label="Entry preview">
    <small class="text-sm text-muted">Entry preview</small>
    <h2 class="capitalize">{name.replaceAll('_',' ') || 'New collection'}</h2>
    <p class="text-muted">Example only. Sample answers won’t be saved.</p>
    {#each rows as row (row.key)}
      <strong class="capitalize">{row.name.replaceAll('_',' ') || 'New field'}{row.nullable ? '' : ' *'}</strong>
      <div class="mt-1.5 mb-4.5 rounded-md border border-line p-3 text-muted [&.long]:min-h-20" class:long={row.type === 'text'}>
        {starter?.fields.find(f => f.name === row.name && f.type === row.type)?.sample ?? labels[row.type]}
      </div>
    {/each}
    {#each relations as rel (rel.key)}
      <strong class="capitalize">{rel.name || 'New connection'}{rel.required ? ' *' : ''}</strong>
      <div class="mt-1.5 mb-4.5 rounded-md border border-line p-3 text-muted">{rel.kind === 'many_to_one' ? 'Choose one' : 'Choose multiple'} from {rel.target || '…'} ▾</div>
    {/each}
    <small class="text-sm text-muted">* Required</small>
  </aside>
  </div>

  {#if pendingLink}
    {@const link = pendingLink}
    <Dialog open title="Connect content" onclose={() => pendingLink = undefined}>
      <p>For each item in {name || 'this collection'}, how many items from {link.target} can an editor choose?</p>
      <label class="grid max-w-96 gap-1">Choices
        <select bind:value={link.kind} onchange={() => kindChanged(link)}>
          <option value="many_to_one">Just one</option>
          <option value="many_to_many">Multiple</option>
        </select>
      </label>
      <label class="grid max-w-96 gap-1">Connection name <input bind:value={link.name}/></label>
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
    <section class="mt-6" aria-labelledby="plan-h" data-testid="plan-review">
      <h2 id="plan-h">Migration plan</h2>
      {#if notice}<Alert tone="warn">{notice}</Alert>{/if}
      <PlanView {plan} />

      {#if needsConfirm}
        <Alert tone="warn">
          This plan contains {risky(plan).length} rewrite or destructive
          {risky(plan).length === 1 ? 'step' : 'steps'}. Nothing runs until you confirm.
        </Alert>
      {/if}

      <p class="actions mx-0 mt-4 mb-0 flex items-center gap-3">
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
