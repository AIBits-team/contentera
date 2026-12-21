<script lang="ts">
  import Alert from '#lib/components/kit/Alert.svelte';
  import Button from '#lib/components/kit/Button.svelte';
  import Dialog from '#lib/components/kit/Dialog.svelte';
  import Spinner from '#lib/components/kit/Spinner.svelte';
  import { ApiError, api, describeError, type Collection, type Item, type Relation } from '#lib/api/index.ts';
  import { searchFilter } from '#lib/filter/filter.ts';
  import { itemLabel, pickLabelField } from '#lib/items/labels.ts';
  import { relationIds, type RelationValue } from '#lib/items/relations.ts';
  import ItemForm from './ItemForm.svelte';

  interface Props {
    preview?: boolean;
    relation: Relation;
    /** Schema of the target collection; undefined when it is not in the schema this admin loaded. */
    target: Collection | undefined;
    value: RelationValue;
    onchange: (next: RelationValue) => void;
    error?: string;
    disabled?: boolean;
    /** Id of the button the label points at. */
    id: string;
  }

  let { preview = false, relation, target, value, onchange, error, disabled = false, id }: Props = $props();

  /** Items shown per page of the picker. */
  const PAGE = 25;

  const many = $derived(relation.kind === 'many_to_many');
  const ids = $derived(relationIds(value));
  const labelField = $derived(pickLabelField(target));
  const nameOf = (itemId: string) => labels[itemId] ?? itemId;
  const errorId = $derived(id + '-err');
  const labelId = $derived(id + '-label');
  // The button says what it does; the field name is the group label, not part of the button's name.
  const chooseLabel = $derived(
    many ? 'Add item to ' + relation.name : ids.length ? 'Change ' + relation.name : 'Choose ' + relation.name
  );

  let labels = $state<Record<string, string>>({});
  let labelError = $state<string | null>(null);
  let resolved = '';

  let open = $state(false);
  let creating = $state(false);
  let term = $state('');
  let candidates = $state<Item[]>([]);
  let total = $state<number | null>(null);
  let offset = 0;
  let loading = $state(false);
  let listError = $state<string | null>(null);
  let timer: ReturnType<typeof setTimeout> | undefined;

  function unreadable(e: unknown, what: string): string {
    return e instanceof ApiError && (e.status === 403 || e.status === 404)
      ? 'Your role may not read ' + what + '.'
      : describeError(e);
  }

  async function loadLabels(wanted: string[]) {
    if (!target || wanted.length === 0) {
      labels = {};
      labelError = null;
      return;
    }
    try {
      const res = await api.listItems(relation.target, { filter: { id: { _in: wanted } }, limit: wanted.length });
      const next: Record<string, string> = {};
      for (const row of res.data) next[String(row.id)] = itemLabel(row, labelField);
      labels = next;
      labelError = null;
    } catch (e) {
      labelError = unreadable(e, relation.target + ' items');
    }
  }

  // Names of the linked items, reloaded whenever the links change.
  $effect(() => {
    const key = relation.target + '|' + (labelField ?? '') + '|' + ids.join(',');
    if (key === resolved) return;
    resolved = key;
    void loadLabels(ids);
  });

  async function loadPage(nextOffset: number, replace: boolean) {
    if (!target) return;
    loading = true;
    listError = null;
    try {
      const res = await api.listItems(relation.target, {
        filter: labelField ? searchFilter(term, [labelField]) : null,
        limit: PAGE,
        offset: nextOffset
      });
      candidates = replace ? res.data : [...candidates, ...res.data];
      total = res.total;
      offset = nextOffset;
    } catch (e) {
      listError = unreadable(e, relation.target + ' items');
    } finally {
      loading = false;
    }
  }

  function openPicker() {
    open = true;
    creating = false;
    term = '';
    candidates = [];
    total = null;
    void loadPage(0, true);
  }

  function closePicker() {
    open = false;
    creating = false;
    clearTimeout(timer);
  }

  function search(next: string) {
    term = next;
    clearTimeout(timer);
    timer = setTimeout(() => void loadPage(0, true), 250);
  }

  function choose(itemId: string) {
    if (!many) {
      onchange(itemId);
      closePicker();
      return;
    }
    if (!ids.includes(itemId)) onchange([...ids, itemId]);
  }

  function remove(itemId: string) {
    onchange(many ? ids.filter((x) => x !== itemId) : null);
  }

  /** An item created from the picker is linked at once. */
  function created(item: Item) {
    creating = false;
    const itemId = String(item.id);
    if (many) {
      if (!ids.includes(itemId)) onchange([...ids, itemId]);
      void loadPage(0, true);
    } else {
      onchange(itemId);
      closePicker();
    }
  }
</script>

<div class="field" role="group" aria-labelledby={labelId} data-field={relation.name} data-testid="relation-{relation.name}">
  <span class="label" id={labelId}>
    <span class="name">{relation.name}</span>
    {#if !preview}<span class="type">{many ? 'Choose multiple' : 'Choose one'} from {relation.target}</span>
    {/if}
    {#if !preview && relation.required}<span class="req" title="Required">required</span>{/if}
  </span>

  {#if ids.length === 0}
    <p class="empty">Nothing linked.</p>
  {:else}
    <ul class="links">
      {#each ids as linked (linked)}
        <li>
          <span class="linked">{nameOf(linked)}</span>
          {#if !preview}<Button
            variant="link"
            size="sm"
            {disabled}
            onclick={() => remove(linked)}
            aria-label="Remove {nameOf(linked)} from {relation.name}">Remove</Button
          >{/if}
        </li>
      {/each}
    </ul>
  {/if}

  {#if !preview}
  <div class="actions">
    <Button
      {id}
      size="sm"
      disabled={disabled || !target}
      onclick={openPicker}
      aria-label={chooseLabel}
      aria-invalid={error ? 'true' : undefined}
      aria-describedby={error ? errorId : undefined}>{many ? 'Add item' : ids.length ? 'Change' : 'Choose item'}</Button
    >
    {#if !many && ids.length}
      <Button size="sm" {disabled} onclick={() => onchange(null)} aria-label="Clear {relation.name}">Clear</Button>
    {/if}
  </div>

  {/if}
  {#if !target}
    <Alert tone="warn">The collection {relation.target} is not in the schema, so its items cannot be chosen here.</Alert>
  {/if}
  {#if labelError}<Alert tone="warn">{labelError}</Alert>{/if}
  {#if error}
    <p class="field-error" id={errorId}>{error}</p>
  {:else if relation.description}
    <p class="hint">{relation.description}</p>
  {/if}
</div>

<Dialog
  open={open}
  title={many ? 'Add ' + relation.target + ' items' : 'Choose a ' + relation.target + ' item'}
  onclose={closePicker}
  size="md"
  testid="relation-picker-{relation.name}"
>
  {#if creating && target}
    <ItemForm collection={target} onsaved={created} oncancel={() => (creating = false)} />
  {:else}
    <div class="search">
      <label for="{id}-search">Search {relation.target}</label>
      <input
        id="{id}-search"
        type="search"
        value={term}
        oninput={(e) => search(e.currentTarget.value)}
        autocomplete="off"
        spellcheck="false"
      />
    </div>
    {#if listError}
      <Alert tone="danger">{listError}</Alert>
    {:else if loading && candidates.length === 0}
      <Spinner label="Loading items" />
    {:else if candidates.length === 0}
      <p class="muted">No items found.</p>
    {:else}
      <ul class="candidates">
        {#each candidates as row (row.id)}
          {@const itemId = String(row.id)}
          {@const linked = ids.includes(itemId)}
          <li>
            <span class="linked">{itemLabel(row, labelField)}</span>
            <Button
              size="sm"
              variant={linked ? 'default' : 'primary'}
              disabled={linked}
              onclick={() => choose(itemId)}
              aria-label={linked
                ? itemLabel(row, labelField) + ' is linked'
                : (many ? 'Add ' : 'Select ') + itemLabel(row, labelField)}>{linked ? 'Linked' : many ? 'Add' : 'Select'}</Button
            >
          </li>
        {/each}
      </ul>
      {#if total !== null && candidates.length < total}
        <Button size="sm" disabled={loading} onclick={() => loadPage(offset + PAGE, false)}>Load more</Button>
      {/if}
    {/if}
  {/if}
  {#snippet footer()}
    {#if !creating}
      <Button disabled={!target} onclick={() => (creating = true)}>Create new item</Button>
      <Button variant="primary" onclick={closePicker}>Done</Button>
    {/if}
  {/snippet}
</Dialog>

<style>
  .field {
    display: grid;
    gap: var(--space-1);
    min-width: 0;
  }
  .label,
  .search label {
    display: flex;
    gap: var(--space-2);
    align-items: baseline;
    flex-wrap: wrap;
  }
  .name {
    color: var(--text);
    font-weight: 600;
    font-size: var(--text-md);
  }
  .type {
    font-family: var(--font-mono);
    font-size: var(--text-sm);
  }
  .req {
    font-size: var(--text-sm);
    padding: 0 var(--space-2);
    border-radius: 999px;
    background: var(--surface-2);
    border: 1px solid var(--border);
  }
  .empty,
  .hint {
    margin: 0;
    font-size: var(--text-sm);
    color: var(--text-muted);
  }
  .field-error {
    margin: 0;
    color: var(--danger-fg);
    font-size: var(--text-sm);
  }
  .links,
  .candidates {
    list-style: none;
    margin: 0;
    padding: 0;
    display: grid;
    gap: var(--space-2);
  }
  .links li,
  .candidates li {
    display: flex;
    gap: var(--space-3);
    align-items: center;
    justify-content: space-between;
    padding: var(--space-2) var(--space-3);
    border: 1px solid var(--border);
    border-radius: var(--radius-2);
    background: var(--surface-2);
  }
  .linked {
    overflow-wrap: anywhere;
  }
  .actions {
    display: flex;
    gap: var(--space-2);
    flex-wrap: wrap;
  }
  .search {
    display: grid;
    gap: var(--space-1);
    margin-bottom: var(--space-3);
  }
  .search input {
    width: 100%;
  }
</style>
