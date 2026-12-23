<script lang="ts">
  import Alert from '#lib/components/kit/Alert.svelte';
  import { api, describeError, type Collection, type CollectionPatch, type PlanStep } from '#lib/api/index.ts';
  import {
    MAX_ATTRIBUTES_LIMIT,
    canPromoteCollection,
    flexPatch,
    flexSettingsOf,
    isEmptyPatch,
    maxAttributesError,
    promoteCollectionPatch
  } from '#lib/collection-mode.ts';
  import { requiresConfirmation, worstClass } from '#lib/plan.ts';
  import { live } from '#lib/stores/live.svelte.ts';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import PlanView from './PlanView.svelte';

  let { collection }: { collection: Collection } = $props();

  // The parent remounts this panel whenever the saved settings change, so the inputs start from them.
  // svelte-ignore state_referenced_locally
  const saved = flexSettingsOf(collection);
  let infer = $state(saved.infer_attributes);
  let max = $state(saved.max_attributes);
  /** The previewed change waiting for its confirmation. */
  let pending = $state<'settings' | 'promote' | null>(null);
  let plan = $state<PlanStep[] | null>(null);
  let busy = $state(false);
  let error = $state('');

  const problem = $derived(maxAttributesError(max));
  const patch = $derived(flexPatch(collection, { infer_attributes: infer, max_attributes: max }));
  const dirty = $derived(!isEmptyPatch(patch));

  const bodyOf = (kind: 'settings' | 'promote'): CollectionPatch =>
    kind === 'promote' ? promoteCollectionPatch() : patch;

  async function preview(kind: 'settings' | 'promote') {
    if (busy) return;
    error = '';
    if (kind === 'settings' && (problem || !dirty)) return;
    busy = true;
    try {
      plan = (await api.updateCollection(collection.name, bodyOf(kind), { dryRun: true })).plan;
      pending = kind;
    } catch (e) {
      error = describeError(e);
    } finally {
      busy = false;
    }
  }

  async function apply() {
    if (!plan || !pending || busy) return;
    const kind = pending;
    error = '';
    busy = true;
    try {
      await api.updateCollection(collection.name, bodyOf(kind), { confirm: requiresConfirmation(plan) });
      await live.refresh();
    } catch (e) {
      error = describeError(e);
    } finally {
      plan = null;
      pending = null;
      busy = false;
    }
  }
</script>

<section class="my-3 grid gap-2" aria-label="Flex settings of {collection.name}" data-testid="flex-settings">
  <h3 class="m-0">Flex part</h3>
  <label class="flex items-center gap-2">
    <input type="checkbox" bind:checked={infer} disabled={busy} data-testid="infer-attributes" />
    <span>Define unknown fields from written values</span>
  </label>
  <div class="grid max-w-56 gap-1">
    <label for="max-attributes-{collection.name}">Most attributes</label>
    <input
      id="max-attributes-{collection.name}"
      type="number"
      min="1"
      max={MAX_ATTRIBUTES_LIMIT}
      step="1"
      bind:value={max}
      disabled={busy}
      data-testid="max-attributes"
      aria-invalid={problem ? 'true' : undefined}
      aria-describedby={problem ? 'max-attributes-err-' + collection.name : undefined}
    />
    {#if problem}<p class="m-0 text-sm text-danger-fg" id="max-attributes-err-{collection.name}">{problem}</p>{/if}
  </div>
  <div class="actions flex flex-wrap gap-3">
    <button
      type="button"
      onclick={() => preview('settings')}
      disabled={busy || !dirty || !!problem}
      data-testid="save-flex-settings">Save flex settings</button
    >
    {#if canPromoteCollection(collection)}
      <button type="button" onclick={() => preview('promote')} disabled={busy} data-testid="promote-collection">
        Promote to a typed collection
      </button>
    {/if}
  </div>
  {#if error}<Alert tone="danger">{error}</Alert>{/if}
</section>

{#if plan}
  <ConfirmDialog
    open
    title={pending === 'promote'
      ? 'Promote ' + collection.name + ' to a typed collection?'
      : 'Change the flex settings of ' + collection.name + '?'}
    confirmLabel={pending === 'promote' ? 'Promote to typed' : 'Save flex settings'}
    danger={worstClass(plan) === 'destructive'}
    {busy}
    oncancel={() => {
      if (!busy) {
        plan = null;
        pending = null;
      }
    }}
    onconfirm={apply}
  >
    {#if pending === 'promote'}
      <p>
        Every item moves into a new table with its id and timestamps; the flex data is removed after the
        commit. This is a rewrite and nothing else can change in the same request.
      </p>
    {:else}
      <p>These settings live in the registry only: no table is rewritten.</p>
    {/if}
    <PlanView {plan} />
  </ConfirmDialog>
{/if}
