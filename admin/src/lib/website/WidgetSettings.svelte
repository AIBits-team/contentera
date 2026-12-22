<script lang="ts">
  import Icon from '../components/Icon.svelte';
  import { api } from '../api';
  import { entry, repeatable, forms, feeds, nav, type Options, type Entry } from './catalog';
  import type { Block } from './site';
  let { block, save, media }: { block: Block; save: (b: Block) => void; media: (i: number) => void } =
    $props();
  const k = $derived(block.kind),
    o = $derived(block.settings ?? {}),
    items = $derived(o.entries ?? []);
  const schema = $derived(feeds.includes(k) || forms.includes(k) ? api.getSchema().catch(() => null) : null);
  function patch(delta: Options) {
    save({ ...block, settings: { ...o, ...delta } });
  }
  function edit(i: number, delta: Partial<Entry>) {
    patch({ entries: items.map((v, j) => (i === j ? { ...v, ...delta } : v)) });
  }
  function move(i: number, to: number) {
    const entries = [...items];
    entries.splice(to, 0, entries.splice(i, 1)[0]);
    patch({ entries });
  }
  function local(value?: string) {
    if (!value) return '';
    const d = new Date(value);
    return new Date(+d - d.getTimezoneOffset() * 60000).toISOString().slice(0, 16);
  }
</script>

{#if nav.includes(k)}<small>Uses this page’s storyboard links. Manage them under Page actions.</small>{/if}
{#if k === 'Rich text'}<small>Use **bold**, start a heading with ## or a list item with -.</small>{/if}
{#if repeatable.includes(k)}
  <label>
    Layout<select value={o.layout ?? 'Grid'} onchange={(e) => patch({ layout: e.currentTarget.value })}>
      <option>Grid</option><option>Stack</option>
    </select>
  </label>
  {#each items as item, i (i)}
    <details>
      <summary>{i + 1}. {item.label || 'Untitled'}</summary>
      <label>
        {['Gallery', 'Carousel'].includes(k) ? 'Image description' : 'Label'}<input
          maxlength="120"
          value={item.label}
          onchange={(e) => edit(i, { label: e.currentTarget.value })}
        />
      </label>
      <label>
        Details<textarea
          maxlength="2000"
          value={item.detail}
          onchange={(e) => edit(i, { detail: e.currentTarget.value })}></textarea>
      </label>
      {#if !['Tabs', 'FAQ', 'Accordion', 'Carousel'].includes(k)}<label>
          Link (HTTPS)<input
            type="url"
            value={item.url}
            onchange={(e) => edit(i, { url: e.currentTarget.value })}
          />
        </label>{/if}
      {#if !['Tabs', 'FAQ', 'Accordion', 'Social links'].includes(k)}
        <button onclick={() => media(i)}>Choose image</button>{#if item.image}<button
            onclick={() => edit(i, { image: '' })}
          >
            Clear image
          </button>{/if}{/if}
      <button disabled={!i} aria-label="Move entry up" onclick={() => move(i, i - 1)}><Icon name="chevron-up" size={16} /></button>
      <button disabled={i === items.length - 1} aria-label="Move entry down" onclick={() => move(i, i + 1)}>
        <Icon name="chevron-down" size={16} />
      </button>
      <button onclick={() => patch({ entries: items.filter((_, j) => j !== i) })}>Remove entry</button>
    </details>
  {/each}
  <button disabled={items.length >= 24} onclick={() => patch({ entries: [...items, entry()] })}>
    Add entry
  </button>
{/if}
{#if ['Image', 'Hero', 'Logo', 'Author', 'Card', 'Carousel', 'Gallery'].includes(k)}
  {#if !['Gallery', 'Carousel'].includes(k)}<label>
      Image description<input value={o.alt ?? ''} onchange={(e) => patch({ alt: e.currentTarget.value })} />
    </label>{/if}
  <label>
    Vertical focal point<input
      type="range"
      value={o.focus ?? 50}
      onchange={(e) => patch({ focus: +e.currentTarget.value })}
    />
  </label>
  {#if k === 'Hero' || k === 'Image'}<label>
      Crop<select value={o.layout ?? 'Wide'} onchange={(e) => patch({ layout: e.currentTarget.value })}>
        <option value="Wide">Fill</option><option>Contain</option>
      </select>
    </label>{/if}
{/if}
{#if k === 'Video'}
  <label>
    Video file (HTTPS)<input
      type="url"
      value={o.url ?? ''}
      onchange={(e) => patch({ url: e.currentTarget.value })}
    />
  </label>
  <label>
    WebVTT captions (HTTPS)<input
      type="url"
      value={items[0]?.url ?? ''}
      onchange={(e) => patch({ entries: [{ ...entry('Captions'), url: e.currentTarget.value }] })}
    />
  </label>
{/if}
{#if k === 'Countdown'}<label>
    End time (local)<input
      type="datetime-local"
      value={local(o.deadline)}
      onchange={(e) =>
        patch({ deadline: e.currentTarget.value ? new Date(e.currentTarget.value).toISOString() : '' })}
    />
  </label>{/if}
{#if k === 'HTML and CSS'}<small>
    Static preview. Use headings, paragraphs, lists, divs, class names and a style tag. Scripts and external
    assets are disabled.
  </small>
  <label>
    Frame height<input
      type="range"
      min="60"
      max="240"
      value={o.size ?? 180}
      onchange={(e) => patch({ size: +e.currentTarget.value })}
    />
  </label>{/if}
{#if k === 'Spacer'}<label>
    Height · {o.size ?? 32}px<input
      type="range"
      max="240"
      value={o.size ?? 32}
      onchange={(e) => patch({ size: +e.currentTarget.value })}
    />
  </label>{/if}
{#if feeds.includes(k) || forms.includes(k)}
  {#await schema}<small>Loading collections…</small>{:then data}
    <label>
      {forms.includes(k) ? 'Response collection' : 'Collection'}<select
        value={o.source ?? ''}
        onchange={(e) => patch({ source: e.currentTarget.value })}
      >
        <option value="">
          Choose collection
        </option>{#each data?.collections ?? [] as col (col.name)}{#if col.name !== 'studio_sites'}<option>
              {col.name}
            </option>{/if}{/each}
      </select>
    </label>
    {#if feeds.includes(k)}
      {@const fields = data?.collections.find((c) => c.name === o.source)?.fields ?? []}
      {#each ['titleField', 'bodyField', 'filterField'] as field (field)}
        <label>
          {field === 'titleField'
            ? 'Title field'
            : field === 'bodyField'
              ? 'Body field'
              : 'Filter field'}<select
            value={o[field as keyof Options] ?? ''}
            onchange={(e) => patch({ [field]: e.currentTarget.value })}
          >
            <option value="">Choose field</option>{#each fields as f (f.name)}<option>{f.name}</option>{/each}
          </select>
        </label>
      {/each}
      {#if o.filterField}<label>
          Match this value<input
            value={o.match ?? ''}
            placeholder="Category, slug or identifier"
            onchange={(e) => patch({ match: e.currentTarget.value })}
          />
        </label>{/if}
      <label>
        Items per page<input
          type="number"
          min="1"
          max="24"
          value={o.limit ?? 6}
          onchange={(e) => patch({ limit: +e.currentTarget.value })}
        />
      </label>
      <small>Only publicly readable content appears.</small>
    {:else}
      <small>
        Use a dedicated collection with public create permission for email, consent{[
          'Contact',
          'Registration'
        ].includes(k)
          ? ', name'
          : ''}{k === 'Contact' ? ', message' : ''}. Keep responses private.
      </small>
      <label>
        Consent text<input
          value={o.consent ?? ''}
          onchange={(e) => patch({ consent: e.currentTarget.value })}
        />
      </label>
      <label>
        Success message<input
          value={o.success ?? ''}
          onchange={(e) => patch({ success: e.currentTarget.value })}
        />
      </label>
    {/if}
  {/await}
{/if}

<style>
  label {
    display: block;
    margin: 8px 0;
  }
  input,
  select,
  textarea {
    display: block;
    width: 100%;
    min-width: 0;
  }
  details {
    padding: 8px 0;
    border-block-end: 1px solid var(--border);
  }
  summary {
    cursor: pointer;
  }
  button {
    padding: 6px;
    font-size: 13px;
    margin: 3px 0;
  }
  small {
    display: block;
    line-height: 1.4;
  }
</style>
