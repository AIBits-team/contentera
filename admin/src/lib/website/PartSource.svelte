<!-- Where a part of a content page comes from: the same on every page, or a field of the entry. -->
<script lang="ts">
  import type { Snippet } from 'svelte';
  import type { Bound } from './entries';
  let { name, picture = false, bound, fields, save, children }: {
    name: string;
    picture?: boolean;
    bound?: Bound;
    /** The fields of the collection, by name. */
    fields: string[];
    save: (bound?: Bound) => void;
    /** The control for what is typed here. */
    children: Snippet;
  } = $props();
  const uid = $props.id();
  const label = (name: string) => {
    const text = name.replaceAll('_', ' ');
    return text.charAt(0).toUpperCase() + text.slice(1);
  };
  const pickClass = 'flex min-h-10 cursor-pointer items-center gap-2.5';
</script>

<div class="mb-4 border-b border-line-soft pb-4">
  <b class="mb-1 block font-label text-fg">{name}</b>
  <div role="radiogroup" aria-label={name + ' comes from'}>
    <label class={pickClass}>
      <input class="m-0 size-4.5 flex-none" type="radio" name={uid} checked={!bound} onchange={() => save()} />
      <span>{picture ? 'The same picture on every page' : 'Typed here, the same on every page'}</span>
    </label>
    <label class={pickClass}>
      <input class="m-0 size-4.5 flex-none" type="radio" name={uid} checked={!!bound} onchange={() => save({ field: fields[0] ?? '' })} />
      <span>The entry</span>
    </label>
  </div>
  {#if !bound}{@render children()}
  {:else}
    <label class="my-2 block">
      Field<select class="mt-1 block w-full min-w-0" value={bound.field} onchange={(e) => save({ ...bound, field: e.currentTarget.value })}>
        <option value="">Nothing, leave it out</option>
        {#each fields as f (f)}<option value={f}>{label(f)}</option>{/each}
      </select>
    </label>
    {#if bound.field && !picture}
      <label class="my-2 block">
        When the field is empty<select class="mt-1 block w-full min-w-0"
          value={bound.other === undefined ? 'hide' : 'other'}
          onchange={(e) => save({ field: bound.field, ...(e.currentTarget.value === 'other' ? { other: 'More soon' } : {}) })}
        >
          <option value="hide">Hide this part</option>
          <option value="other">Show other text</option>
        </select>
      </label>
      {#if bound.other !== undefined}<label class="my-2 block">
          Other text<input class="mt-1 block w-full" maxlength="2000" value={bound.other} onchange={(e) => save({ field: bound.field, other: e.currentTarget.value })} />
        </label>{/if}
    {/if}
  {/if}
</div>
