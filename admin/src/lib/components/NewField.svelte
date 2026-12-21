<script lang="ts">
  import Dialog from './kit/Dialog.svelte';
  import PlanView from './PlanView.svelte';
  import { api, describeError, type PlanStep } from '#lib/api/index.ts';
  import { FIELD_TYPES, type FieldType } from '#lib/api/types.ts';
  import { live } from '#lib/stores/live.svelte.ts';
  import { requiresConfirmation } from '#lib/plan.ts';
  let { collection, close }: { collection: string; close: () => void } = $props();
  let name = $state(''),
    type = $state<FieldType>('string'),
    plan = $state<PlanStep[] | null>(null),
    busy = $state(false),
    error = $state('');
  async function submit(e: SubmitEvent) {
    e.preventDefault();
    if (busy) return;
    busy = true;
    error = '';
    const field = { name: name.trim(), type, nullable: true };
    try {
      if (!plan) {
        plan = (await api.addField(collection, field, { dryRun: true })).plan;
        return;
      }
      await api.addField(collection, field, { confirm: requiresConfirmation(plan) });
      await live.refresh();
      close();
    } catch (e) {
      error = describeError(e);
      plan = null;
    } finally {
      busy = false;
    }
  }
</script>

<Dialog
  open
  title="Add field"
  onclose={() => {
    if (!busy) close();
  }}
>
  <form onsubmit={submit}>
    <p>New optional field in <strong>{collection}</strong>. Existing entries will stay unchanged.</p>
    <label>
      Field name<input
        required
        pattern="[a-z][a-z0-9_]*"
        title="Start with a lowercase letter. Use lowercase letters, numbers and underscores."
        placeholder="reading_time"
        bind:value={name}
        disabled={busy || !!plan}
      />
    </label>
    <label>
      Type<select bind:value={type} disabled={busy || !!plan}>
        {#each FIELD_TYPES as kind (kind)}<option value={kind}>{kind}</option>{/each}
      </select>
    </label>
    {#if error}<p role="alert">{error}</p>{/if}
    {#if plan}<PlanView {plan} /><button type="button" disabled={busy} onclick={() => (plan = null)}>
        Back to edit
      </button>{/if}
    <button type="submit" class="primary" disabled={busy}>{plan ? 'Apply field' : 'Preview change'}</button>
  </form>
</Dialog>

<style>
  form,
  label {
    display: grid;
    gap: 12px;
  }
  input,
  select {
    width: 100%;
  }
  button {
    justify-self: start;
  }
</style>
