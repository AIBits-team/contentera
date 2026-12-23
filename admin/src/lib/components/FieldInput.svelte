<script lang="ts">
  import type { FormField, RawValues } from '#lib/items/form.ts';

  interface Props {
    field: FormField;
    values: RawValues;
    error?: string;
    uid: string;
    disabled?: boolean;
  }

  let { field, values, error, uid, disabled = false }: Props = $props();

  const id = $derived(`${uid}-${field.name}`);
  const text = $derived(typeof values[field.name] === 'string' ? (values[field.name] as string) : '');
  const heading = $derived(['title','name'].includes(field.name) && field.type==='string');
  const intro = $derived(field.name==='summary' && field.kind==='textarea');
  const body = $derived(['story','body','content'].includes(field.name) && field.kind==='textarea');
  const hint = $derived(
    field.kind === 'json'
      ? 'JSON value'
      : field.kind === 'decimal'
        ? 'Decimal number, e.g. 9.90'
        : field.kind === 'uuid'
          ? 'UUID'
          : field.type === 'integer'
            ? '32-bit whole number'
            : field.type === 'bigint'
              ? '64-bit whole number'
              : field.type === 'string'
                ? 'Up to 255 characters'
                : null
  );

  function set(v: string | boolean) {
    values[field.name] = v;
  }

  const reqClass =
    "rounded-[999px] border-0 bg-transparent p-0 text-xs font-medium text-muted before:content-['·_']";
</script>

<div class="field grid min-w-0 gap-2 [&.body]:border-t [&.body]:border-t-line-soft [&.body]:pt-6" class:heading class:intro class:body data-field={field.name}>
  <label class="flex flex-wrap items-baseline gap-2" for={id}>
    <span class="text-md font-medium wrap-anywhere text-fg first-letter:uppercase [.field:is(.heading,.intro,.body)_&]:text-sm [.field:is(.heading,.intro,.body)_&]:text-muted [.field:is(.heading,.intro,.body):focus-within_&]:text-link">{field.name.replaceAll('_',' ')}</span>
    {#if field.required}<span class={reqClass} title="Required">required</span>{/if}
    {#if field.unique}<span class={reqClass} title="Must be unique">unique</span>{/if}
  </label>
  {#if field.description}<p class="m-0 text-sm wrap-anywhere text-muted">{field.description}</p>{/if}

  {#if field.kind === 'textarea'}
    <textarea class="min-w-0 px-3.5 py-2.5 [font-family:inherit] [font-size:inherit] leading-[1.65] [font-weight:inherit] [font-style:inherit] placeholder:text-muted placeholder:opacity-85 [.body_&]:min-h-60! [.field:is(.intro,.body)_&]:[field-sizing:content] [.field:is(.intro,.body)_&]:min-h-10 [.field:is(.intro,.body)_&]:resize-y [.field:is(.intro,.body)_&]:[scroll-margin-top:90px] [.field:is(.intro,.body)_&]:rounded-[4px] [.field:is(.intro,.body)_&]:border-0 [.field:is(.intro,.body)_&]:bg-transparent [.field:is(.intro,.body)_&]:px-0 [.field:is(.intro,.body)_&]:py-1.5 [.field:is(.intro,.body)_&]:text-[1.06rem] [.field:is(.intro,.body)_&]:leading-[1.8] [.field:is(.intro,.body)_&]:focus:outline-2 [.field:is(.intro,.body)_&]:focus:outline-offset-6 [.field:is(.intro,.body)_&]:focus:outline-link/45 [.intro_&]:min-h-[3.6em]! [.intro_&]:text-[1.15rem]! [.intro_&]:leading-[1.6]! [.intro_&]:text-muted" {id} rows={intro ? 2 : 8} placeholder={intro ? 'Introduce the main idea in a sentence or two…' : body ? 'Start writing here…' : ''} {disabled} value={text} oninput={(e) => set(e.currentTarget.value)} aria-invalid={error ? 'true' : undefined} aria-describedby={error ? `${id}-err` : undefined}></textarea>
  {:else if field.kind === 'json'}
    <textarea {id} rows="6" class="min-w-0 px-3.5 py-2.5 font-mono [font-size:inherit] leading-[1.65] [font-weight:inherit] [font-style:inherit] placeholder:text-muted placeholder:opacity-85 [.body_&]:min-h-60! [.field:is(.intro,.body)_&]:[field-sizing:content] [.field:is(.intro,.body)_&]:min-h-10 [.field:is(.intro,.body)_&]:resize-y [.field:is(.intro,.body)_&]:[scroll-margin-top:90px] [.field:is(.intro,.body)_&]:rounded-[4px] [.field:is(.intro,.body)_&]:border-0 [.field:is(.intro,.body)_&]:bg-transparent [.field:is(.intro,.body)_&]:px-0 [.field:is(.intro,.body)_&]:py-1.5 [.field:is(.intro,.body)_&]:text-[1.06rem] [.field:is(.intro,.body)_&]:leading-[1.8] [.field:is(.intro,.body)_&]:focus:outline-2 [.field:is(.intro,.body)_&]:focus:outline-offset-6 [.field:is(.intro,.body)_&]:focus:outline-link/45 [.intro_&]:min-h-[3.6em]! [.intro_&]:text-[1.15rem]! [.intro_&]:leading-[1.6]! [.intro_&]:text-muted" spellcheck="false" {disabled} value={text} oninput={(e) => set(e.currentTarget.value)} aria-invalid={error ? 'true' : undefined} aria-describedby={error ? `${id}-err` : undefined}></textarea>
  {:else if field.kind === 'checkbox'}
    <div class="flex items-center gap-2">
      <input {id} type="checkbox" {disabled} checked={values[field.name] === true} onchange={(e) => set(e.currentTarget.checked)} aria-describedby={error ? `${id}-err` : undefined} />
      <span>{values[field.name] === true ? 'Yes' : 'No'}</span>
    </div>
  {:else if field.kind === 'tristate'}
    <select class="w-full min-w-0 px-3.5 py-2.5 leading-[1.65]" {id} {disabled} value={text} onchange={(e) => set(e.currentTarget.value)} aria-invalid={error ? 'true' : undefined} aria-describedby={error ? `${id}-err` : undefined}>
      <option value="">Not set</option>
      <option value="true">Yes</option>
      <option value="false">No</option>
    </select>
  {:else if field.kind === 'datetime'}
    <input class="w-full" {id} type="datetime-local" step="1" {disabled} value={text} oninput={(e) => set(e.currentTarget.value)} aria-invalid={error ? 'true' : undefined} aria-describedby={error ? `${id}-err` : undefined} />
  {:else}
    <input class="w-full [.heading_&]:[field-sizing:fixed] [.heading_&]:min-h-[1.5em] [.heading_&]:min-w-0 [.heading_&]:resize-none [.heading_&]:[scroll-margin-top:90px] [.heading_&]:rounded-[4px] [.heading_&]:border-0 [.heading_&]:bg-transparent [.heading_&]:px-0 [.heading_&]:py-1.5 [.heading_&]:text-[length:clamp(1.65rem,3vw,2.4rem)] [.heading_&]:leading-[1.2] [.heading_&]:font-semibold [.heading_&]:tracking-[-.04em] [.heading_&]:focus:outline-2 [.heading_&]:focus:outline-offset-6 [.heading_&]:focus:outline-link/45"
      {id}
      type="text"
      placeholder={heading ? (field.name==='title' ? 'Give your story a title' : 'Enter a name') : undefined}
      inputmode={field.kind === 'number' ? 'numeric' : field.kind === 'decimal' ? 'decimal' : undefined}
      maxlength={field.type === 'string' ? 255 : undefined}
      autocomplete="off"
      spellcheck={heading}
      {disabled}
      value={text}
      oninput={(e) => set(e.currentTarget.value)}
      aria-invalid={error ? 'true' : undefined}
      aria-describedby={error ? `${id}-err` : undefined}
    />
  {/if}

  {#if error}
    <p class="field-error" id="{id}-err">{error}</p>
  {:else if hint && (!heading || text.length > 215)}
    <p class="m-0 text-sm text-muted">{field.type === 'string' ? text.length + ' / 255 characters' : hint}{field.hasDefault ? `, default ${JSON.stringify(field.default)}` : ''}</p>
  {/if}
</div>
