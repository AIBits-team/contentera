<script lang="ts">
  import Alert from '#lib/components/kit/Alert.svelte';
  import { untrack } from 'svelte';
  import type { Permission } from '#lib/api/types.ts';
  import {
    ACTION_FEATURES,
    ACTION_LABEL,
    newPresetRow,
    normalizeFieldList,
    normalizePermission,
    presetRows,
    presetsFromRows,
    toggleField,
    type PresetRow
  } from '#lib/permissions.ts';
  import { FILTER_VARIABLES, type FilterFieldDef } from '#lib/filter/filter.ts';
  import FilterBuilder, { type FilterState } from './FilterBuilder.svelte';

  interface Props {
    /** The permission being edited. Read once: the parent remounts this editor per cell. */
    value: Permission;
    /** The collection's fields, system fields included in `filterFieldDefs` only. */
    fieldNames: readonly string[];
    filterFieldDefs: readonly FilterFieldDef[];
    /** The collection is in the permissions but no longer in the schema. */
    orphan?: boolean;
    onchange: (permission: Permission, valid: boolean) => void;
    uid: string;
  }

  let { value, fieldNames, filterFieldDefs, orphan = false, onchange, uid }: Props = $props();

  // Read once: the parent feeds every edit back as `value`, and reacting to that would loop.
  const initial = untrack(() => normalizePermission(value));
  const collection = initial.collection;
  const action = initial.action;
  const features = ACTION_FEATURES[action];
  const start = initial;

  /** Explicit list of allowed fields; null = all. */
  let fields = $state<string[] | null>(start.fields);
  let filter = $state<FilterState>({ filter: start.filter, valid: true, message: null });
  let validation = $state<FilterState>({ filter: start.validation, valid: true, message: null });
  let presets = $state<PresetRow[]>(presetRows(start.presets));

  const presetResult = $derived(presetsFromRows(presets, fieldNames));
  const valid = $derived(
    filter.valid && validation.valid && Object.keys(presetResult.errors).length === 0
  );

  const built = $derived<Permission>(
    normalizePermission({
      collection,
      action,
      fields: features.fields ? normalizeFieldList(fields, fieldNames) : null,
      filter: features.filter ? filter.filter : null,
      validation: features.validation ? validation.filter : null,
      presets: features.presets ? presetResult.presets : null
    })
  );

  $effect(() => {
    const p = built;
    const ok = valid;
    untrack(() => onchange(p, ok));
  });

  const allFields = $derived(fields === null);
  const selectedCount = $derived(fields === null ? fieldNames.length : fields.length);

  const blockClass = 'grid min-w-0 gap-2 rounded-md border border-line px-4 py-3';
</script>

<section class="grid gap-4" aria-labelledby="{uid}-title" data-testid="permission-editor">
  <h3 class="m-0 text-lg" id="{uid}-title">
    {ACTION_LABEL[action]} on <code>{collection}</code>
  </h3>
  {#if orphan}
    <Alert flush tone="warn">This collection no longer exists in the schema. Only whole-permission editing is possible.</Alert>
  {/if}

  {#if features.fields}
    <fieldset class={blockClass}>
      <legend class="px-2 py-0 font-semibold">Fields</legend>
      <p class="m-0 text-sm text-muted">
        {action === 'read' ? 'Fields this role may read.' : 'Fields this role may write.'}
        System fields (id, created_at, updated_at) are always readable.
      </p>
      <label class="flex items-center gap-2 text-md text-fg">
        <input type="radio" name="{uid}-fields" checked={allFields} onchange={() => (fields = null)} />
        All fields
      </label>
      <label class="flex items-center gap-2 text-md text-fg">
        <input
          type="radio"
          name="{uid}-fields"
          checked={!allFields}
          disabled={orphan}
          onchange={() => (fields = [...fieldNames])}
          data-testid="fields-some"
        />
        Only selected fields ({selectedCount} of {fieldNames.length})
      </label>
      {#if !allFields}
        <ul class="m-0 grid list-none grid-cols-[repeat(auto-fill,minmax(11rem,1fr))] gap-x-3 gap-y-1 py-0 pr-0 pl-6">
          {#each fieldNames as f (f)}
            <li>
              <label class="flex items-center gap-2 text-md text-fg">
                <input
                  type="checkbox"
                  checked={fields?.includes(f) ?? true}
                  onchange={(e) => (fields = toggleField(fields, fieldNames, f, e.currentTarget.checked))}
                />
                {f}
              </label>
            </li>
          {/each}
        </ul>
        {#if fields && fields.length === 0}
          <Alert flush tone="warn">No fields selected: this role could {action === 'read' ? 'read only system fields' : 'write nothing'}.</Alert>
        {/if}
      {/if}
    </fieldset>
  {/if}

  {#if features.filter}
    <fieldset class={blockClass}>
      <legend class="px-2 py-0 font-semibold">Row filter</legend>
      <p class="m-0 text-sm text-muted">
        {#if action === 'create'}
          Rows this role may create: a new item must match this filter.
        {:else if action === 'read'}
          Only rows matching this filter are visible. Rows outside it behave as if they did not exist.
        {:else if action === 'update'}
          Rows this role may update; an update may not move a row out of this filter.
        {:else if action === 'publish'}
          Rows this role may publish, unpublish or schedule.
        {:else}
          Rows this role may delete.
        {/if}
        Variables: {#each FILTER_VARIABLES as v, i (v)}<code>{v}</code>{i < FILTER_VARIABLES.length - 1 ? ', ' : ''}{/each}.
      </p>
      <FilterBuilder fields={filterFieldDefs} initial={start.filter} uid="{uid}-filter" onchange={(s) => (filter = s)} />
    </fieldset>
  {/if}

  {#if features.validation}
    <fieldset class={blockClass}>
      <legend class="px-2 py-0 font-semibold">Validation</legend>
      <p class="m-0 text-sm text-muted">Every written row must satisfy this filter, otherwise the write is rejected (400 validation_failed).</p>
      <FilterBuilder fields={filterFieldDefs} initial={start.validation} uid="{uid}-validation" onchange={(s) => (validation = s)} />
    </fieldset>
  {/if}

  {#if features.presets}
    <fieldset class={blockClass}>
      <legend class="px-2 py-0 font-semibold">Presets</legend>
      <p class="m-0 text-sm text-muted">Values forced on every create and update, overriding what the client sends. Use JSON (<code>5</code>, <code>true</code>, <code>"text"</code>) or a bare string such as <code>$CURRENT_USER</code>.</p>
      {#each presets as row, i (row.key)}
        <div class="grid grid-cols-[minmax(8rem,1fr)_minmax(8rem,2fr)_auto] items-start gap-2">
          <select aria-label="Preset {i + 1} field" bind:value={row.field} aria-invalid={presetResult.errors[row.key] ? 'true' : undefined}>
            <option value="" disabled>Field…</option>
            {#each fieldNames as f (f)}<option value={f}>{f}</option>{/each}
          </select>
          <input
            type="text"
            aria-label="Preset {i + 1} value"
            list="{uid}-preset-vars"
            placeholder="value or $CURRENT_USER"
            bind:value={row.value}
            autocomplete="off"
            spellcheck="false"
          />
          <button type="button" class="small justify-self-start" onclick={() => (presets = presets.filter((p) => p.key !== row.key))} aria-label="Remove preset {i + 1}">Remove</button>
          {#if presetResult.errors[row.key]}<p class="field-error col-span-full m-0">{presetResult.errors[row.key]}</p>{/if}
        </div>
      {/each}
      <datalist id="{uid}-preset-vars">
        {#each FILTER_VARIABLES as v (v)}<option value={v}></option>{/each}
      </datalist>
      <button type="button" class="small justify-self-start" onclick={() => (presets = [...presets, newPresetRow()])} disabled={orphan} data-testid="add-preset">Add preset</button>
    </fieldset>
  {/if}

  {#if !valid}
    <Alert flush tone="danger">This permission has errors. Fix them before saving the role.</Alert>
  {/if}
</section>
