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
</script>

<div class="field" class:heading class:intro class:body data-field={field.name}>
  <label for={id}>
    <span class="name">{field.name.replaceAll('_',' ')}</span>
    {#if field.required}<span class="req" title="Required">required</span>{/if}
    {#if field.unique}<span class="req" title="Must be unique">unique</span>{/if}
  </label>
  {#if field.description}<p class="about">{field.description}</p>{/if}

  {#if field.kind === 'textarea'}
    <textarea {id} rows={intro ? 2 : 8} placeholder={intro ? 'Introduce the main idea in a sentence or two…' : body ? 'Start writing here…' : ''} {disabled} value={text} oninput={(e) => set(e.currentTarget.value)} aria-invalid={error ? 'true' : undefined} aria-describedby={error ? `${id}-err` : undefined}></textarea>
  {:else if field.kind === 'json'}
    <textarea {id} rows="6" class="mono" spellcheck="false" {disabled} value={text} oninput={(e) => set(e.currentTarget.value)} aria-invalid={error ? 'true' : undefined} aria-describedby={error ? `${id}-err` : undefined}></textarea>
  {:else if field.kind === 'checkbox'}
    <div class="check">
      <input {id} type="checkbox" {disabled} checked={values[field.name] === true} onchange={(e) => set(e.currentTarget.checked)} aria-describedby={error ? `${id}-err` : undefined} />
      <span>{values[field.name] === true ? 'Yes' : 'No'}</span>
    </div>
  {:else if field.kind === 'tristate'}
    <select {id} {disabled} value={text} onchange={(e) => set(e.currentTarget.value)} aria-invalid={error ? 'true' : undefined} aria-describedby={error ? `${id}-err` : undefined}>
      <option value="">Not set</option>
      <option value="true">Yes</option>
      <option value="false">No</option>
    </select>
  {:else if field.kind === 'datetime'}
    <input {id} type="datetime-local" step="1" {disabled} value={text} oninput={(e) => set(e.currentTarget.value)} aria-invalid={error ? 'true' : undefined} aria-describedby={error ? `${id}-err` : undefined} />
  {:else}
    <input
      {id}
      type="text"
      placeholder={heading ? (field.name==='title' ? 'Give your story a title' : 'Enter a name') : undefined}
      class:mono={field.kind === 'uuid'}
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
    <p class="hint">{field.type === 'string' ? text.length + ' / 255 characters' : hint}{field.hasDefault ? `, default ${JSON.stringify(field.default)}` : ''}</p>
  {/if}
</div>

<style>
  .field {
    display: grid;
    gap: var(--space-1);
    min-width: 0;
  }
  label {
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
  .about { margin:0; font-size:var(--text-sm); color:var(--text-muted); overflow-wrap:anywhere }
  .name::first-letter { text-transform: uppercase }
  .name { overflow-wrap:anywhere }
  .field :is(textarea, input:not([type=checkbox]), select) {
    padding: 12px 14px;
    border-radius: 10px;
    background:var(--bg);
    line-height:1.65;
    min-width:0;
  }
  .field :is(textarea,input,select):focus { background:var(--surface); border-color:var(--accent) }

  .field textarea { font:inherit; line-height:1.7 }
  .field textarea.mono { font-family:var(--font-mono) }
  .req {
    font-size: var(--text-sm);
    padding: 0 var(--space-2);
    border-radius: 999px;
    background: var(--surface-2);
    border: 1px solid var(--border);
  }
  input[type='text'],
  input[type='datetime-local'],
  select {
    width: 100%;
  }
  .field.heading input[type=text], .field:is(.intro,.body) textarea {
    background: transparent;
    padding: 6px 0;
    border: 0;
    border-radius: 4px;
    field-sizing: content;
    resize: vertical;
    min-height: 2.5rem;
    font-size: 1.06rem;
    line-height: 1.8;
    scroll-margin-top: 90px;
  }
  .field.heading input[type=text]:focus, .field:is(.intro,.body) textarea:focus {
    outline: 2px solid color-mix(in srgb,var(--accent) 45%,transparent);
    outline-offset: 6px;
  }
  .field.heading input[type=text] {
    field-sizing: fixed;
    min-width:0;
    min-height: 1.5em;
    font-size: clamp(1.65rem,3vw,2.4rem);
    font-weight: 700;
    letter-spacing: -.04em;
    line-height: 1.2;
    resize: none;
  }
  .field.intro textarea { color:var(--text-muted); font-size:1.15rem; line-height:1.6; min-height:3.6em }
  .field.body { padding-top:24px; border-top:1px solid var(--border) }
  .field.body textarea { min-height:15rem }
  .field:is(.heading,.intro,.body) .name { color:var(--text-muted); font-size:.82rem }
  .field:is(.heading,.intro,.body):focus-within .name { color:var(--accent) }
  .field .req { font-size:.75rem; font-weight:500; background:none; border:0; color:var(--text-muted); padding:0 }
  .field .req::before { content:'· '; }
  .field textarea::placeholder { color:var(--text-muted); opacity:.85 }
  .mono {
    font-family: var(--font-mono);
    font-size: var(--text-sm);
  }
  .check {
    display: flex;
    gap: var(--space-2);
    align-items: center;
  }
  .hint {
    margin: 0;
    font-size: var(--text-sm);
    color: var(--text-muted);
  }
</style>
