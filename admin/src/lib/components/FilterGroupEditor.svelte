<script lang="ts">
  import {
    FILTER_VARIABLES,
    OPERATOR_META,
    newCondition,
    newGroup,
    operatorsFor,
    type FilterFieldDef,
    type FilterNode,
    type GroupNode
  } from '#lib/filter/filter.ts';
  import FilterGroupEditor from './FilterGroupEditor.svelte';

  interface Props {
    node: GroupNode;
    fields: readonly FilterFieldDef[];
    /** Messages by node key, from `treeToFilter`. */
    errors: Record<number, string>;
    depth?: number;
    /** Present for nested groups. */
    onremove?: () => void;
    /** Prefix that keeps element ids unique when several builders are on one page. */
    uid: string;
  }

  let { node = $bindable(), fields, errors, depth = 0, onremove, uid }: Props = $props();

  /** The server allows 16 levels of nesting and a negated group costs two; stop well before. */
  const MAX_UI_DEPTH = 5;

  const typeOf = (name: string) => fields.find((f) => f.name === name)?.type;

  function addCondition() {
    node.children.push(newCondition({ field: fields[0]?.name ?? '' }));
  }

  function addGroup() {
    node.children.push(newGroup('and', [newCondition({ field: fields[0]?.name ?? '' })]));
  }

  function removeChild(key: number) {
    node.children = node.children.filter((c) => c.key !== key);
  }

  /** After the field changes, keep the operator and value valid for the new type. */
  function fieldChanged(node: Extract<FilterNode, { kind: 'condition' }>) {
    const type = typeOf(node.field);
    if (!type) return;
    if (!operatorsFor(type).includes(node.op)) node.op = '_eq';
    if (type === 'boolean' && OPERATOR_META[node.op].arity === 1 && node.value !== 'true' && node.value !== 'false') {
      node.value = 'true';
    }
  }

  function opChanged(node: Extract<FilterNode, { kind: 'condition' }>) {
    if (typeOf(node.field) === 'boolean' && OPERATOR_META[node.op].arity === 1 && node.value !== 'true' && node.value !== 'false') {
      node.value = 'true';
    }
  }
</script>

<div class="grid gap-2 rounded-md border border-line bg-panel p-3 [&.nested]:bg-page" class:nested={depth > 0} role="group" aria-label={depth === 0 ? 'Filter conditions' : `Condition group, level ${depth + 1}`}>
  <div class="flex flex-wrap items-center gap-2">
    <label class="inline-flex items-center gap-2">
      <span class="sr-only">Combine the conditions of this group with</span>
      <select bind:value={node.combinator} data-testid="combinator">
        <option value="and">All of these (AND)</option>
        <option value="or">Any of these (OR)</option>
      </select>
    </label>
    <label class="inline-flex items-center gap-2" title="Match rows for which this group is NOT true">
      <input type="checkbox" bind:checked={node.negate} data-testid="negate" />
      <span class="font-semibold">NOT</span>
    </label>
    <span class="flex-1"></span>
    <button type="button" class="small" onclick={addCondition} data-testid="add-condition">Add condition</button>
    <button type="button" class="small" onclick={addGroup} disabled={depth >= MAX_UI_DEPTH} data-testid="add-group">Add group</button>
    {#if onremove}
      <button type="button" class="small" onclick={onremove} aria-label="Remove this group">Remove group</button>
    {/if}
  </div>

  {#if node.children.length === 0}
    <p class="m-0 text-sm text-muted">No conditions: matches everything.</p>
  {/if}

  <ul class="m-0 grid list-none gap-2 p-0">
    {#each node.children as child, i (child.key)}
      <li>
        {#if child.kind === 'group'}
          {@const g = child}
          <FilterGroupEditor
            bind:node={() => g, (v) => (node.children[i] = v)}
            {fields}
            {errors}
            {uid}
            depth={depth + 1}
            onremove={() => removeChild(g.key)}
          />
        {:else}
          {@const c = child}
          {@const type = typeOf(c.field)}
          {@const meta = OPERATOR_META[c.op]}
          <div class="grid grid-cols-[minmax(7rem,1fr)_minmax(8rem,1fr)_minmax(10rem,2fr)_auto] items-start gap-2 max-[704px]:grid-cols-[1fr_1fr]" data-testid="condition">
            <select class="min-w-0"
              aria-label="Field of condition {i + 1}"
              bind:value={c.field}
              onchange={() => fieldChanged(c)}
              aria-invalid={errors[c.key] && !type ? 'true' : undefined}
            >
              <option value="" disabled>Field…</option>
              {#each fields as f (f.name)}
                <option value={f.name}>{f.name}</option>
              {/each}
            </select>

            <select class="min-w-0" aria-label="Operator of condition {i + 1}" bind:value={c.op} onchange={() => opChanged(c)}>
              {#each type ? operatorsFor(type) : [c.op] as op (op)}
                <option value={op}>{OPERATOR_META[op].label}</option>
              {/each}
            </select>

            <div class="flex min-w-0 gap-2 max-[704px]:col-span-full [&_input]:w-full [&_input]:flex-1 [&_select]:w-full [&_select]:flex-1">
              {#if meta.arity === 0}
                <span class="py-2 text-sm text-muted">no value needed</span>
              {:else if type === 'boolean' && meta.arity === 1}
                <select class="min-w-0" aria-label="Value of condition {i + 1}" bind:value={c.value}>
                  <option value="true">true</option>
                  <option value="false">false</option>
                </select>
              {:else}
                <input
                  type="text"
                  aria-label={meta.arity === 2 ? `Lower bound of condition ${i + 1}` : `Value of condition ${i + 1}`}
                  placeholder={meta.arity === 'list'
                    ? 'a, b, c'
                    : meta.arity === 2
                      ? 'from'
                      : type === 'timestamp'
                        ? '2026-01-31T10:00 or $NOW'
                        : type === 'json'
                          ? '{"key": "value"}'
                          : 'value or $CURRENT_USER'}
                  list={type === 'json' ? undefined : `${uid}-vars`}
                  bind:value={c.value}
                  autocomplete="off"
                  spellcheck="false"
                  aria-invalid={errors[c.key] ? 'true' : undefined}
                  aria-describedby={errors[c.key] ? `${uid}-err-${c.key}` : undefined}
                />
                {#if meta.arity === 2}
                  <input
                    type="text"
                    aria-label="Upper bound of condition {i + 1}"
                    placeholder="to"
                    list={`${uid}-vars`}
                    bind:value={c.value2}
                    autocomplete="off"
                    spellcheck="false"
                    aria-invalid={errors[c.key] ? 'true' : undefined}
                  />
                {/if}
              {/if}
            </div>

            <button type="button" class="small" onclick={() => removeChild(c.key)} aria-label="Remove condition {i + 1}">Remove</button>
          </div>
          {#if errors[c.key]}
            <p class="field-error" id="{uid}-err-{c.key}">{errors[c.key]}</p>
          {/if}
        {/if}
      </li>
    {/each}
  </ul>

  {#if depth === 0}
    <datalist id="{uid}-vars">
      {#each FILTER_VARIABLES as v (v)}<option value={v}></option>{/each}
    </datalist>
  {/if}
</div>
