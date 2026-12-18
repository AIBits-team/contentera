<script lang="ts">
  import Alert from '#lib/components/kit/Alert.svelte';
  import { untrack } from 'svelte';
  import { ApiError, api, describeError, managedKeyFields, type Collection, type Item } from '#lib/api/index.ts';
  import {
    buildFormFields,
    initialValues,
    isDirty,
    mapServerErrors,
    toPayload,
    validateValues,
    type FieldErrors,
    type RawValues
  } from '#lib/items/form.ts';
  import {
    initialRelationValues,
    moveRelationErrors,
    relationFields,
    relationPayload,
    relationsDirty,
    validateRelationValues,
    type RelationValues
  } from '#lib/items/relations.ts';
  import { live } from '#lib/stores/live.svelte.ts';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import FieldInput from './FieldInput.svelte';
  import RelationInput from './RelationInput.svelte';

  interface Props {
    collection: Collection;
    /** Absent when creating. */
    item?: Item | null;
    /** Called with the saved item (after create or update). */
    onsaved: (item: Item, mode: 'create' | 'update') => void;
    expectedVersion?: number;
    onediting?: (editing: boolean) => void;
    onconflict?: () => void;
    ondeleted?: () => void;
    oncancel: () => void;
  }

  let { collection, item = null, expectedVersion, onediting, onconflict, onsaved, ondeleted, oncancel }: Props = $props();

  const uid = $props.id();
  const mode = $derived(item ? 'update' : 'create');
  // The key fields of many-to-one relations are edited through their relation, not as a raw uuid.
  const fields = $derived(buildFormFields(collection).filter((f) => !managedKeyFields(collection).has(f.name)));
  const relations = $derived(relationFields(collection));

  // The form is created for one item; the page remounts it (with {#key}) when the item changes.
  const initial = untrack(() => initialValues(fields, item));
  const initialRelations = untrack(() => initialRelationValues(relations, item));
  let values = $state<RawValues>({ ...initial });
  let relationValues = $state<RelationValues>({ ...initialRelations });
  let errors = $state<FieldErrors>({});
  let relationErrors = $state<FieldErrors>({});
  let general = $state<string[]>([]);
  let busy = $state(false);
  let confirmDelete = $state(false);
  let deleting = $state(false);
  let deleteError = $state<string | null>(null);

  const dirty = $derived(isDirty(initial, values) || relationsDirty(initialRelations, relationValues));
  const invalidCount = $derived(Object.keys(errors).length + Object.keys(relationErrors).length);

  $effect(() => onediting?.(dirty || busy || deleting));

  /** Move focus to the first invalid control; a relation is addressed as `rel-<name>`. */
  function focusFirst(names: string[]) {
    const first = names[0];
    if (first) document.getElementById(uid + '-' + first)?.focus();
  }

  async function submit(event: SubmitEvent) {
    event.preventDefault();
    // A form nested in this one (inline create inside a relation picker) must not reach this handler.
    event.stopPropagation();
    general = [];
    errors = validateValues(fields, values);
    relationErrors = validateRelationValues(relations, relationValues);
    if (invalidCount > 0) {
      focusFirst([...Object.keys(errors), ...Object.keys(relationErrors).map((name) => 'rel-' + name)]);
      return;
    }
    const payload = { ...toPayload(fields, values, mode, item), ...relationPayload(relations, relationValues, mode, item) };
    if (mode === 'update' && Object.keys(payload).length === 0) {
      general = ['Nothing has changed.'];
      return;
    }
    busy = true;
    try {
      const result = item
        ? await api.updateItem(collection.name, item.id, payload, expectedVersion)
        : await api.createItem(collection.name, payload);
      onsaved(result, mode);
    } catch (e) {
      if (e instanceof ApiError && e.code === 'version_conflict') onconflict?.();
      // The server names the key of a relation (author_id, tags) in details.field.
      const mapped = mapServerErrors(e, [...fields, ...relations.map((r) => ({ name: r.key }))]);
      const split = moveRelationErrors(mapped.fields, relations);
      errors = split.fields;
      relationErrors = split.relations;
      general = mapped.general;
      focusFirst([...Object.keys(split.fields), ...Object.keys(split.relations).map((name) => 'rel-' + name)]);
    } finally {
      busy = false;
    }
  }

  async function remove() {
    if (!item) return;
    deleting = true;
    deleteError = null;
    try {
      await api.deleteItem(collection.name, item.id);
      confirmDelete = false;
      ondeleted?.();
    } catch (e) {
      deleteError = e instanceof ApiError && e.status === 403 ? 'Your role may not delete this item.' : describeError(e);
    } finally {
      deleting = false;
    }
  }
</script>

<form onsubmit={submit} novalidate data-testid="item-form" aria-label={mode === 'create' ? `New ${collection.name} item` : `Edit ${collection.name} item`}>
  {#if item}
    <dl class="system">
      <div><dt>id</dt><dd><code>{item.id}</code></dd></div>
      <div><dt>created</dt><dd>{item.created_at}</dd></div>
      <div><dt>updated</dt><dd>{item.updated_at}</dd></div>
    </dl>
  {/if}

  {#if fields.length === 0 && relations.length === 0}
    <p class="muted">This collection has no fields yet.</p>
  {/if}

  <div class="fields">
    {#each fields as f (f.name)}
      <FieldInput field={f} {values} error={errors[f.name]} {uid} disabled={busy} />
    {/each}
    {#each relations as rf (rf.relation.name)}
      <RelationInput
        id={uid + '-rel-' + rf.relation.name}
        relation={rf.relation}
        target={live.schema?.collections.find((c) => c.name === rf.relation.target)}
        value={relationValues[rf.relation.name]}
        onchange={(next) => (relationValues[rf.relation.name] = next)}
        error={relationErrors[rf.relation.name]}
        disabled={busy}
      />
    {/each}
  </div>

  {#if invalidCount > 0}
    <Alert flush tone="danger">
      Fix {invalidCount === 1 ? 'the highlighted field' : invalidCount + ' highlighted fields'} and save again.
    </Alert>
  {/if}
  {#each general as g, i (i)}
    <Alert flush tone="danger" testid="form-error">{g}</Alert>
  {/each}

  <div class="actions">
    <button type="submit" class="primary" disabled={busy || (mode === 'update' && !dirty)} data-testid="save-item">
      {busy ? 'Saving…' : mode === 'create' ? 'Create item' : 'Save changes'}
    </button>
    <button type="button" onclick={oncancel} disabled={busy}>{dirty ? 'Discard' : 'Back'}</button>
    {#if item && ondeleted}
      <button type="button" class="danger-outline" onclick={() => (confirmDelete = true)} disabled={busy} data-testid="delete-item">Delete</button>
    {/if}
  </div>
</form>

<ConfirmDialog
  open={confirmDelete}
  title="Delete this item?"
  confirmLabel="Delete item"
  danger
  busy={deleting}
  onconfirm={remove}
  oncancel={() => {
    confirmDelete = false;
    deleteError = null;
  }}
>
  <p>The item <code>{item?.id}</code> will be permanently deleted from <strong>{collection.name}</strong>. This cannot be undone.</p>
  {#if deleteError}<Alert flush tone="danger">{deleteError}</Alert>{/if}
</ConfirmDialog>

<style>
  form {
    display: grid;
    gap: var(--space-4);
  }
  .fields {
    display: grid;
    gap: var(--space-4);
    max-width: 44rem;
  }
  .system {
    display: grid;
    gap: var(--space-1);
    margin: 0;
    padding: var(--space-3);
    background: var(--surface-2);
    border-radius: var(--radius-2);
    font-size: var(--text-sm);
  }
  .system div {
    display: flex;
    gap: var(--space-3);
    flex-wrap: wrap;
  }
  .system dt {
    color: var(--text-muted);
    min-width: 4.5rem;
  }
  .system dd {
    margin: 0;
    overflow-wrap: anywhere;
  }
  .danger-outline {
    margin-left: auto;
    color: var(--danger-fg);
    border-color: var(--danger-fg);
  }
</style>
