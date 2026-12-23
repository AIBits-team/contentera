<script lang="ts">
  import Alert from '#lib/components/kit/Alert.svelte';
  import { untrack } from 'svelte';
  import type { Filter } from '#lib/api/types.ts';
  import {
    emptyRoot,
    filterLimitError,
    filterToTree,
    formatFilterJson,
    parseFilterJson,
    treeToFilter,
    type FilterFieldDef,
    type GroupNode
  } from '#lib/filter/filter.ts';
  import FilterGroupEditor from './FilterGroupEditor.svelte';

  export interface FilterState {
    /** The filter as it currently stands (null: no filter). */
    filter: Filter | null;
    /** False while the builder has incomplete conditions, or the JSON does not parse. */
    valid: boolean;
    /** Why it is invalid, for the page to show next to its Apply button. */
    message: string | null;
  }

  interface Props {
    fields: readonly FilterFieldDef[];
    /** Starting filter. Read once; remount (with `{#key}`) to load another. */
    initial?: Filter | null;
    onchange: (state: FilterState) => void;
    /** Unique per page so element ids do not clash. */
    uid?: string;
  }

  let { fields, initial = null, onchange, uid = 'fb' }: Props = $props();

  const start = untrack(() => filterToTree(initial, fields));
  let mode = $state<'builder' | 'json'>(start ? 'builder' : 'json');
  let root = $state<GroupNode>(start ?? emptyRoot());
  let jsonText = $state(start ? '' : untrack(() => formatFilterJson(initial)));
  let notice = $state<string | null>(
    start ? null : 'This filter uses something the builder cannot show, so it is kept as JSON.'
  );
  let copied = $state(false);

  const built = $derived(treeToFilter(root, fields));
  const parsed = $derived(parseFilterJson(jsonText));
  const incomplete = $derived(Object.keys(built.errors).length);

  const current = $derived.by<FilterState>(() => {
    if (mode === 'builder') {
      const limit = filterLimitError(built.filter);
      if (incomplete > 0) {
        return {
          filter: built.filter,
          valid: false,
          message: `${incomplete} incomplete ${incomplete === 1 ? 'condition' : 'conditions'}: fix or remove ${incomplete === 1 ? 'it' : 'them'}.`
        };
      }
      return { filter: built.filter, valid: limit === null, message: limit };
    }
    if (!parsed.ok) return { filter: null, valid: false, message: `Invalid JSON: ${parsed.error}` };
    const limit = filterLimitError(parsed.value);
    return { filter: parsed.value, valid: limit === null, message: limit };
  });

  $effect(() => {
    const state = current;
    untrack(() => onchange(state));
  });

  const shownJson = $derived(formatFilterJson(mode === 'builder' ? built.filter : parsed.ok ? parsed.value : null));

  function toJson() {
    jsonText = formatFilterJson(built.filter);
    notice = null;
    mode = 'json';
  }

  function toBuilder() {
    if (!parsed.ok) return;
    const tree = filterToTree(parsed.value, fields);
    if (!tree) {
      notice = 'This filter uses something the builder cannot show (an unknown operator or value shape). Keep editing it as JSON.';
      return;
    }
    root = tree;
    notice = null;
    mode = 'builder';
  }

  function clear() {
    root = emptyRoot();
    jsonText = '';
    notice = null;
  }

  async function copy() {
    try {
      await navigator.clipboard.writeText(shownJson || '{}');
      copied = true;
      setTimeout(() => (copied = false), 1500);
    } catch {
      /* clipboard unavailable: the JSON is selectable on screen */
    }
  }

  const buttonClass =
    'rounded-none first:rounded-tl-sm first:rounded-tr-none first:rounded-br-none first:rounded-bl-sm last:rounded-tl-none last:rounded-tr-sm last:rounded-br-sm last:rounded-bl-none last:border-l-0 [&.active]:border-accent [&.active]:bg-accent [&.active]:font-semibold [&.active]:text-on-accent';
</script>

<div class="grid gap-3" data-testid="filter-builder">
  <div class="flex items-center justify-between gap-3">
    <div class="tabs inline-flex" role="group" aria-label="Filter editor mode">
      <button class={buttonClass} type="button" class:active={mode === 'builder'} aria-pressed={mode === 'builder'} onclick={toBuilder} disabled={mode === 'json' && !parsed.ok}>Builder</button>
      <button class={buttonClass} type="button" class:active={mode === 'json'} aria-pressed={mode === 'json'} onclick={toJson} data-testid="filter-mode-json">JSON</button>
    </div>
    <button type="button" class="small" onclick={clear}>Clear</button>
  </div>

  {#if notice}<Alert flush tone="warn">{notice}</Alert>{/if}

  {#if mode === 'builder'}
    <FilterGroupEditor bind:node={root} {fields} errors={built.errors} {uid} />
  {:else}
    <label for="{uid}-json" class="sr-only">Filter as JSON</label>
    <textarea
      id="{uid}-json"
      rows="8"
      spellcheck="false"
      bind:value={jsonText}
      class="font-mono text-sm"
      aria-invalid={!parsed.ok ? 'true' : undefined}
      aria-describedby="{uid}-json-err"
      placeholder={'{"title": {"_contains": "hello"}}'}
      data-testid="filter-json-input"
    ></textarea>
    <div id="{uid}-json-err">
      {#if !parsed.ok}<p class="field-error">{parsed.error}</p>{/if}
    </div>
  {/if}

  {#if current.message && mode === 'builder'}
    <p class="field-error" role="status">{current.message}</p>
  {:else if current.message && parsed.ok}
    <p class="field-error" role="status">{current.message}</p>
  {/if}

  <div class="preview rounded-md border border-line bg-panel">
    <div class="flex items-center justify-between border-b border-line px-3 py-1">
      <h3 class="m-0 text-sm text-muted">Filter JSON</h3>
      <button type="button" class="small" onclick={copy} disabled={!shownJson}>{copied ? 'Copied' : 'Copy'}</button>
    </div>
    <!-- svelte-ignore a11y_no_noninteractive_tabindex -->
    <pre class="m-0 max-h-64 overflow-auto p-3 wrap-anywhere whitespace-pre-wrap" data-testid="filter-json" aria-label="Generated filter JSON" tabindex="0">{shownJson || '(no filter: matches everything)'}</pre>
  </div>
</div>
