<script lang="ts">
  import { displayName } from '#lib/collection-name.ts';
  import { local } from './time';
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
  import { vimeoVideo, youtubeVideo } from './video';
  import { menuParts } from './menu';
  import type { Block, WebPage } from './site';
  let {
    block,
    page,
    save,
    media,
    fresh = false
  }: {
    block: Block;
    page: WebPage;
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
  const lines = (s: string) => s.split('\n').map((v) => v.trim());
  /** What the details mean, for widgets that read them line by line. */
  const details: Partial<Record<Block['kind'], string>> = {
    Pricing: 'Price, then one benefit per line',
    Team: 'Role, then a few words',
    Timeline: 'Title, then what happened',
    'Comparison table': 'One value per column, one per line. Yes and no become symbols.',
    'Before and after': 'Picture description'
  };
  const k = $derived(block.kind),
    o = $derived(block.settings ?? {}),
    items = $derived(o.entries ?? []);
  /** Always exactly two pictures. */
  const pair = $derived(k === 'Before and after');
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
</script>

{#snippet toggle(key: 'autoplay' | 'loop' | 'countdown' | 'dismiss' | 'stick' | 'slides' | 'marquee' | 'zoom', label: string)}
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
    {k === 'Map' ? 'Map shape' : 'Video shape'}<select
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
{#snippet comeback()}
  <label>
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
    <small>A changed message shows again to everyone.</small>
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
{#if k === 'Testimonials'}{@render toggle('slides', 'Show one after another as slides')}{/if}
{#if k === 'Logo strip'}
  {@render toggle('marquee', 'Move the logos')}
  {#if o.marquee}<small>Visitors can stop it. It stays still for people who prefer less motion.</small>{/if}
{/if}
{#if k === 'Gallery'}
  {@render toggle('zoom', 'Open pictures full screen')}
  {#if o.zoom}<small>Works for entries with a picture from your library.</small>{/if}
{/if}
{#if k === 'Pricing'}
  <label>
    Highlighted plan<select
      value={o.pick ?? ''}
      onchange={(e) => patch({ pick: e.currentTarget.value === '' ? undefined : +e.currentTarget.value })}
    >
      <option value="">None</option>
      {#each items as item, i (i)}<option value={i}>{item.label || 'Plan ' + (i + 1)}</option>{/each}
    </select>
  </label>
  {#if o.pick !== undefined}<label>
      Words on it<input
        maxlength="40"
        placeholder="Most popular"
        value={o.tag ?? ''}
        onchange={(e) => patch({ tag: e.currentTarget.value.trim() || undefined })}
      />
    </label>{/if}
{/if}
{#if k === 'Comparison table'}<label>
    Columns, one per line<textarea
      rows="3"
      value={(o.heads ?? []).join('\n')}
      onchange={(e) => {
        const heads = lines(e.currentTarget.value).filter(Boolean).slice(0, 5);
        if (heads.length) patch({ heads: heads.map((h) => h.slice(0, 60)) });
        e.currentTarget.value = (o.heads ?? []).join('\n');
      }}></textarea>
  </label>{/if}
{#if repeatable.includes(k)}
  {#if !(k === 'Carousel' && fresh) && !['Comparison table', 'Timeline', 'Before and after'].includes(k)}<label>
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
        {details[k] ?? 'Details'}<textarea
          maxlength="2000"
          value={item.detail}
          onchange={(e) => edit(i, { detail: e.currentTarget.value })}></textarea>
      </label>
      {#if !['Tabs', 'FAQ', 'Accordion', 'Comparison table', 'Before and after'].includes(k) && (k !== 'Carousel' || fresh)}<label>
          Link (HTTPS)<input
            type="url"
            value={item.url}
            onchange={(e) => edit(i, { url: e.currentTarget.value })}
          />
        </label>{/if}
      {#if !['Tabs', 'FAQ', 'Accordion', 'Social links', 'Comparison table', 'Timeline'].includes(k)}
        <button onclick={() => media(i)}>Choose image</button>{#if item.image}<button
            onclick={() => edit(i, { image: '' })}
          >
            Clear image
          </button>{/if}{/if}
      <button disabled={!i} aria-label="Move entry up" onclick={() => move(i, i - 1)}><Icon name="chevron-up" size={16} /></button>
      <button disabled={i === items.length - 1} aria-label="Move entry down" onclick={() => move(i, i + 1)}>
        <Icon name="chevron-down" size={16} />
      </button>
      {#if !pair}<button onclick={() => patch({ entries: items.filter((_, j) => j !== i) })}>Remove entry</button>{/if}
    </details>
  {/each}
  {#if !pair}<button disabled={items.length >= 24} onclick={() => patch({ entries: [...items, entry()] })}>
      Add entry
    </button>{/if}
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
{#if k === 'Vimeo'}
  <label>
    Vimeo address<input
      type="url"
      placeholder="https://vimeo.com/"
      value={o.url ?? ''}
      onchange={(e) => patch({ url: e.currentTarget.value })}
    />
  </label>
  {#if o.url && !vimeoVideo(o.url)}<p role="alert">Use the address of one Vimeo video.</p>{/if}
  {@render shape()}
  <small>Visitors see the cover first. Vimeo loads after they press play.</small>
{/if}
{#if k === 'Audio'}<label>
    Audio file (HTTPS)<input type="url" value={o.url ?? ''} onchange={(e) => patch({ url: e.currentTarget.value })} />
  </label>{/if}
{#if k === 'Map'}
  <label>
    Map link or coordinates<input
      placeholder="35.0116, 135.7681"
      value={o.place ?? ''}
      onchange={(e) => patch({ place: e.currentTarget.value.trim() || undefined })}
    />
  </label>
  {@render shape()}
  <small>
    Paste a full Google Maps or OpenStreetMap link. Short links do not contain the place. The map loads from
    OpenStreetMap after visitors press Show map.
  </small>
{/if}
{#if k === 'Section menu'}
  <small>With the new design it stays at the top while people scroll, and a flash banner on the page scrolls away.</small>
  <fieldset>
    <legend>Sections in the menu</legend>
    {#each menuParts(page) as part (part.nodeId)}
      <label class="check">
        <input
          type="checkbox"
          checked={!o.omit?.includes(part.nodeId!)}
          onchange={(e) => {
            const rest = (o.omit ?? []).filter((id) => id !== part.nodeId);
            patch({ omit: e.currentTarget.checked ? rest : [...rest, part.nodeId!] });
          }}
        />{part.heading}
      </label>
    {:else}<small>Add sections with a heading first.</small>{/each}
  </fieldset>
{/if}
{#if k === 'Popup'}
  <label>
    Opens after (seconds)<input
      type="number"
      min="3"
      max="120"
      value={o.wait ?? 8}
      onchange={(e) => patch({ wait: Math.min(120, Math.max(3, Math.round(+e.currentTarget.value) || 8)) })}
    />
  </label>
  {@render time('from', 'Starts (your local time)')}
  {@render time('until', 'Ends (your local time)')}
  {@render comeback()}
  <small>Choose who sees it under Animation, Show only if.</small>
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
  {#if o.dismiss}{@render comeback()}{/if}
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
        </option>{#each data?.collections ?? [] as col (col.name)}{#if col.name !== 'studio_sites'}<option value={col.name}>
              {displayName(col)}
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
