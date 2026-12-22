<script lang="ts">
  import Icon from '../components/Icon.svelte';
  import { api } from '../api';
  import {
    entry,
    repeatable,
    forms,
    feeds,
    nav,
    heroes,
    ratios,
    screens,
    type Options,
    type Entry
  } from './catalog';
  import { youtubeVideo } from './video';
  import type { Block } from './site';
  let {
    block,
    save,
    media,
    fresh = false
  }: {
    block: Block;
    save: (b: Block) => void;
    media: (i: number) => void;
    fresh?: boolean;
  } = $props();
  const styles = {
    split: 'Picture on the right',
    reverse: 'Picture on the left',
    center: 'Centered text, wide picture below',
    cover: 'Text over a full-width picture'
  };
  const shapes = { '16:9': 'Wide (16:9)', '4:3': 'Classic (4:3)', '1:1': 'Square (1:1)', '9:16': 'Upright (9:16)' };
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

{#snippet toggle(key: 'autoplay' | 'loop' | 'countdown' | 'dismiss' | 'stick', label: string)}
  <label class="check">
    <input
      type="checkbox"
      checked={!!o[key]}
      onchange={(e) => patch({ [key]: e.currentTarget.checked || undefined })}
    />{label}
  </label>
{/snippet}
{#snippet shape()}
  <label>
    Video shape<select
      value={o.ratio ?? '16:9'}
      onchange={(e) => patch({ ratio: e.currentTarget.value as Options['ratio'] })}
    >
      {#each ratios as ratio (ratio)}<option value={ratio}>{shapes[ratio]}</option>{/each}
    </select>
  </label>
{/snippet}
{#snippet time(key: 'from' | 'until', label: string)}
  <label>
    {label}<input
      type="datetime-local"
      value={local(o[key])}
      onchange={(e) =>
        patch({ [key]: e.currentTarget.value ? new Date(e.currentTarget.value).toISOString() : undefined })}
    />
  </label>
{/snippet}
{#if nav.includes(k)}<small>Uses this page’s storyboard links. Manage them under Page actions.</small>{/if}
{#if k === 'Rich text'}<small>Use **bold**, start a heading with ## or a list item with -.</small>{/if}
{#if k === 'Hero' && fresh}
  <label>
    Banner style<select
      value={o.variant ?? 'split'}
      onchange={(e) => patch({ variant: e.currentTarget.value as Options['variant'] })}
    >
      {#each heroes as style (style)}<option value={style}>{styles[style]}</option>{/each}
    </select>
  </label>
  {#if o.variant === 'cover'}<label>
      Image shade · {o.shade ?? 55}%<input
        type="range"
        min="55"
        max="95"
        value={o.shade ?? 55}
        onchange={(e) => patch({ shade: +e.currentTarget.value })}
      />
    </label>{/if}
{/if}
{#if k === 'Carousel' && fresh}
  <label>
    Slides side by side<select
      value={o.columns ?? 1}
      onchange={(e) => patch({ columns: +e.currentTarget.value })}
    >
      {#each [1, 2, 3] as n (n)}<option value={n}>{n}</option>{/each}
    </select>
  </label>
  {@render toggle('autoplay', 'Change slides automatically')}
  {#if o.autoplay}<label>
      Seconds per slide · {o.every ?? 6}<input
        type="range"
        min="3"
        max="15"
        value={o.every ?? 6}
        onchange={(e) => patch({ every: +e.currentTarget.value })}
      />
    </label>
    <small>Visitors can pause it. It stays still for people who prefer less motion.</small>{/if}
{/if}
{#if repeatable.includes(k)}
  {#if !(k === 'Carousel' && fresh)}<label>
      Layout<select value={o.layout ?? 'Grid'} onchange={(e) => patch({ layout: e.currentTarget.value })}>
        <option>Grid</option><option>Stack</option>
      </select>
    </label>{/if}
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
      {#if !['Tabs', 'FAQ', 'Accordion'].includes(k) && (k !== 'Carousel' || fresh)}<label>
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
  {@render shape()}
  {@render toggle('autoplay', 'Play automatically without sound')}
  {@render toggle('loop', 'Repeat the video')}
{/if}
{#if k === 'YouTube'}
  <label>
    YouTube address<input
      type="url"
      placeholder="https://www.youtube.com/watch?v="
      value={o.url ?? ''}
      onchange={(e) => patch({ url: e.currentTarget.value })}
    />
  </label>
  {#if o.url && !youtubeVideo(o.url)}<p role="alert">Use the address of one YouTube video.</p>{/if}
  {@render shape()}
  <small>
    Visitors see the cover first. YouTube loads after they press play, so the page stays fast and YouTube sets
    no cookies before that.
  </small>
{/if}
{#if k === 'Flash banner'}
  <strong>When it shows</strong>
  {@render time('from', 'Starts (your local time)')}
  {@render time('until', 'Ends (your local time)')}
  {#if o.until}{@render toggle('countdown', 'Show the time left')}{/if}
  <fieldset>
    <legend>Show on</legend>
    {#each screens as screen (screen)}
      <label class="check">
        <input
          type="checkbox"
          checked={!o.hide?.includes(screen)}
          onchange={(e) => {
            const rest = (o.hide ?? []).filter((s) => s !== screen);
            patch({ hide: e.currentTarget.checked ? rest : [...rest, screen] });
          }}
        />{screen}
      </label>
    {/each}
  </fieldset>
  {@render toggle('dismiss', 'Visitors can close it')}
  {#if o.dismiss}<label>
      After closing, show it again<select
        value={o.again ?? 7}
        onchange={(e) => patch({ again: +e.currentTarget.value })}
      >
        <option value={0}>On the next visit</option>
        <option value={1}>After 1 day</option>
        <option value={7}>After 7 days</option>
        <option value={30}>After 30 days</option>
        <option value={365}>After 1 year</option>
      </select>
    </label>
    <small>A changed message shows again to everyone.</small>{/if}
  {#if fresh}{@render toggle('stick', 'Keep it at the top while scrolling')}{/if}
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
  .check {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .check input {
    width: auto;
    margin: 0;
  }
  fieldset {
    margin: 8px 0;
    padding: 0;
    border: 0;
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
