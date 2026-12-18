<script lang="ts">
  import { api, describeError, type Collection, type Field, type PlanStep } from '#lib/api/index.ts';
  import { promoteFieldPatch } from '#lib/collection-mode.ts';
  import { requiresConfirmation, worstClass } from '#lib/plan.ts';
  import { live } from '#lib/stores/live.svelte.ts';
  import ConfirmDialog from './ConfirmDialog.svelte';
  import PlanView from './PlanView.svelte';

  let { collection, field }: { collection: Collection; field: Field } = $props();

  let plan = $state<PlanStep[] | null>(null);
  let busy = $state(false);
  let error = $state('');

  async function preview() {
    if (busy) return;
    error = '';
    busy = true;
    try {
      plan = (await api.updateField(collection.name, field.name, promoteFieldPatch(), { dryRun: true })).plan;
    } catch (e) {
      error = describeError(e);
    } finally {
      busy = false;
    }
  }

  async function apply() {
    if (!plan || busy) return;
    error = '';
    busy = true;
    try {
      await api.updateField(collection.name, field.name, promoteFieldPatch(), {
        confirm: requiresConfirmation(plan)
      });
      await live.refresh();
    } catch (e) {
      error = describeError(e);
    } finally {
      plan = null;
      busy = false;
    }
  }
</script>

<button type="button" onclick={preview} disabled={busy} data-testid="promote-field-{field.name}">
  Move to table
</button>
{#if error}<span class="err" role="alert">{error}</span>{/if}

{#if plan}
  <ConfirmDialog
    open
    title="Move {field.name} of {collection.name} into the table?"
    confirmLabel="Move to table"
    danger={worstClass(plan) === 'destructive'}
    {busy}
    oncancel={() => {
      if (!busy) plan = null;
    }}
    onconfirm={apply}
  >
    <p>
      The column is added, every value is copied from the flex part in the same transaction, and the flex
      values are removed after the commit. This is a rewrite and nothing else can change in the same request.
    </p>
    <PlanView {plan} />
  </ConfirmDialog>
{/if}

<style>
  .err {
    display: block;
    margin-top: var(--space-1);
    color: var(--danger-fg);
    font-size: var(--text-sm);
  }
</style>
