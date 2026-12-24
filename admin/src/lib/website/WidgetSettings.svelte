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
  import FormSettings from './FormSettings.svelte';
  import { menuParts } from './menu';
  import { elementLimits } from './element';
  import { codeNeeds, type Need } from './snippets';
  import type { Block, WebPage } from './site';
  import type { ThemeSection } from './themes';
  let {
    block,
    page,
    pages = [],
    save,
    media,
    fresh = false,
    code,
    drawn
  }: {
    block: Block;
    page: WebPage;
    pages?: WebPage[];
    save: (b: Block) => void;
    media: (i: number) => void;
    fresh?: boolean;
    /** Opens the Code tab. */
    code?: () => void;
    /** The section of the theme that draws this element. Settings for the standard look have no effect then. */
    drawn?: ThemeSection;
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
  const schema = $derived(feeds.includes(k) ? api.getSchema().catch(() => null) : null);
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
  <label class="mx-0 my-2 flex items-center gap-2">
    <input class="m-0 block w-auto min-w-0"
      type="checkbox"
      checked={!!o[key]}
      onchange={(e) => patch({ [key]: e.currentTarget.checked || undefined })}
    />{label}
  </label>
{/snippet}
{#snippet shape()}
  <label class="mx-0 my-2 block">
    {k === 'Map' ? 'Map shape' : 'Video shape'}<select class="block w-full min-w-0"
      value={o.ratio ?? '16:9'}
      onchange={(e) => patch({ ratio: e.currentTarget.value as Options['ratio'] })}
    >
      {#each ratios as ratio (ratio)}<option value={ratio}>{shapes[ratio]}</option>{/each}
    </select>
  </label>
{/snippet}
{#snippet time(key: 'from' | 'until', label: string)}
  <label class="mx-0 my-2 block">
    {label}<input class="block w-full"
      type="datetime-local"
      value={local(o[key])}
      onchange={(e) =>
        patch({ [key]: e.currentTarget.value ? new Date(e.currentTarget.value).toISOString() : undefined })}
    />
  </label>
{/snippet}
{#snippet comeback()}
  <label class="mx-0 my-2 block">
      After closing, show it again<select class="block w-full min-w-0"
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
    <small class="block leading-[1.4]">A changed message shows again to everyone.</small>
{/snippet}
{#if nav.includes(k)}<small class="block leading-[1.4]">Uses this page’s storyboard links. Manage them under Page actions.</small>{/if}
{#if k === 'Rich text'}<small class="block leading-[1.4]">Use **bold**, start a heading with ## or a list item with -.</small>{/if}
{#if k === 'Hero' && fresh && !drawn}
  <label class="mx-0 my-2 block">
    Banner style<select class="block w-full min-w-0"
      value={o.variant ?? 'split'}
      onchange={(e) => patch({ variant: e.currentTarget.value as Options['variant'] })}
    >
      {#each heroes as style (style)}<option value={style}>{styles[style]}</option>{/each}
    </select>
  </label>
  {#if o.variant === 'cover'}<label class="mx-0 my-2 block">
      Image shade · {o.shade ?? 55}%<input class="block w-full min-w-0"
        type="range"
        min="55"
        max="95"
        value={o.shade ?? 55}
        onchange={(e) => patch({ shade: +e.currentTarget.value })}
      />
    </label>{/if}
{/if}
{#if k === 'Carousel' && fresh}
  <label class="mx-0 my-2 block">
    Slides side by side<select class="block w-full min-w-0"
      value={o.columns ?? 1}
      onchange={(e) => patch({ columns: +e.currentTarget.value })}
    >
      {#each [1, 2, 3] as n (n)}<option value={n}>{n}</option>{/each}
    </select>
  </label>
  {@render toggle('autoplay', 'Change slides automatically')}
  {#if o.autoplay}<label class="mx-0 my-2 block">
      Seconds per slide · {o.every ?? 6}<input class="block w-full min-w-0"
        type="range"
        min="3"
        max="15"
        value={o.every ?? 6}
        onchange={(e) => patch({ every: +e.currentTarget.value })}
      />
    </label>
    <small class="block leading-[1.4]">Visitors can pause it. It stays still for people who prefer less motion.</small>{/if}
{/if}
{#if k === 'Testimonials' && !drawn}{@render toggle('slides', 'Show one after another as slides')}{/if}
{#if k === 'Logo strip' && !drawn}
  {@render toggle('marquee', 'Move the logos')}
  {#if o.marquee}<small class="block leading-[1.4]">Visitors can stop it. It stays still for people who prefer less motion.</small>{/if}
{/if}
{#if k === 'Gallery' && !drawn}
  {@render toggle('zoom', 'Open pictures full screen')}
  {#if o.zoom}<small class="block leading-[1.4]">Works for entries with a picture from your library.</small>{/if}
{/if}
{#if k === 'Pricing'}
  <label class="mx-0 my-2 block">
    Highlighted plan<select class="block w-full min-w-0"
      value={o.pick ?? ''}
      onchange={(e) => patch({ pick: e.currentTarget.value === '' ? undefined : +e.currentTarget.value })}
    >
      <option value="">None</option>
      {#each items as item, i (i)}<option value={i}>{item.label || 'Plan ' + (i + 1)}</option>{/each}
    </select>
  </label>
  {#if o.pick !== undefined}<label class="mx-0 my-2 block">
      Words on it<input class="block w-full"
        maxlength="40"
        placeholder="Most popular"
        value={o.tag ?? ''}
        onchange={(e) => patch({ tag: e.currentTarget.value.trim() || undefined })}
      />
    </label>{/if}
{/if}
{#if k === 'Comparison table'}<label class="mx-0 my-2 block">
    Columns, one per line<textarea class="block w-full min-w-0"
      rows="3"
      value={(o.heads ?? []).join('\n')}
      onchange={(e) => {
        const heads = lines(e.currentTarget.value).filter(Boolean).slice(0, 5);
        if (heads.length) patch({ heads: heads.map((h) => h.slice(0, 60)) });
        e.currentTarget.value = (o.heads ?? []).join('\n');
      }}></textarea>
  </label>{/if}
{#if repeatable.includes(k) || (k === 'Theme section' && drawn?.parts.includes('entries'))}
  {#if !drawn && !(k === 'Carousel' && fresh) && !['Comparison table', 'Timeline', 'Before and after'].includes(k)}<label class="mx-0 my-2 block">
      Layout<select class="block w-full min-w-0" value={o.layout ?? 'Grid'} onchange={(e) => patch({ layout: e.currentTarget.value })}>
        <option>Grid</option><option>Stack</option>
      </select>
    </label>{/if}
  {#each items as item, i (i)}
    <details class="px-0 py-2 [border-block-end:1px_solid_var(--color-line)]">
      <summary class="cursor-pointer">{i + 1}. {item.label || 'Untitled'}</summary>
      <label class="mx-0 my-2 block">
        {['Gallery', 'Carousel'].includes(k) ? 'Image description' : 'Label'}<input class="block w-full"
          maxlength="120"
          value={item.label}
          onchange={(e) => edit(i, { label: e.currentTarget.value })}
        />
      </label>
      <label class="mx-0 my-2 block">
        {details[k] ?? 'Details'}<textarea class="block w-full min-w-0"
          maxlength="2000"
          value={item.detail}
          onchange={(e) => edit(i, { detail: e.currentTarget.value })}></textarea>
      </label>
      {#if !['Tabs', 'FAQ', 'Accordion', 'Comparison table', 'Before and after'].includes(k) && (k !== 'Carousel' || fresh)}<label class="mx-0 my-2 block">
          Link (HTTPS)<input class="block w-full"
            type="url"
            value={item.url}
            onchange={(e) => edit(i, { url: e.currentTarget.value })}
          />
        </label>{/if}
      {#if !['Tabs', 'FAQ', 'Accordion', 'Social links', 'Comparison table', 'Timeline'].includes(k)}
        <button class="mx-0 my-0.75 p-1.5 text-sm" onclick={() => media(i)}>Choose image</button>{#if item.image}<button class="mx-0 my-0.75 p-1.5 text-sm"
            onclick={() => edit(i, { image: '' })}
          >
            Clear image
          </button>{/if}{/if}
      <button class="mx-0 my-0.75 p-1.5 text-sm" disabled={!i} aria-label="Move entry up" onclick={() => move(i, i - 1)}><Icon name="chevron-up" size={16} /></button>
      <button class="mx-0 my-0.75 p-1.5 text-sm" disabled={i === items.length - 1} aria-label="Move entry down" onclick={() => move(i, i + 1)}>
        <Icon name="chevron-down" size={16} />
      </button>
      {#if !pair}<button class="mx-0 my-0.75 p-1.5 text-sm" onclick={() => patch({ entries: items.filter((_, j) => j !== i) })}>Remove entry</button>{/if}
    </details>
  {/each}
  {#if !pair}<button class="mx-0 my-0.75 p-1.5 text-sm" disabled={items.length >= 24} onclick={() => patch({ entries: [...items, entry()] })}>
      Add entry
    </button>{/if}
{/if}
{#if ['Image', 'Hero', 'Logo', 'Author', 'Card', 'Carousel', 'Gallery'].includes(k) || (k === 'Theme section' && drawn?.parts.includes('image'))}
  {#if !['Gallery', 'Carousel'].includes(k)}<label class="mx-0 my-2 block">
      Image description<input class="block w-full" value={o.alt ?? ''} onchange={(e) => patch({ alt: e.currentTarget.value })} />
    </label>{/if}
  {#if !drawn}<label class="mx-0 my-2 block">
    Vertical focal point<input class="block w-full min-w-0"
      type="range"
      value={o.focus ?? 50}
      onchange={(e) => patch({ focus: +e.currentTarget.value })}
    />
  </label>{/if}
  {#if !drawn && (k === 'Hero' || k === 'Image')}<label class="mx-0 my-2 block">
      Crop<select class="block w-full min-w-0" value={o.layout ?? 'Wide'} onchange={(e) => patch({ layout: e.currentTarget.value })}>
        <option value="Wide">Fill</option><option>Contain</option>
      </select>
    </label>{/if}
{/if}
{#if k === 'Video'}
  <label class="mx-0 my-2 block">
    Video file (HTTPS)<input class="block w-full"
      type="url"
      value={o.url ?? ''}
      onchange={(e) => patch({ url: e.currentTarget.value })}
    />
  </label>
  <label class="mx-0 my-2 block">
    WebVTT captions (HTTPS)<input class="block w-full"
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
  <label class="mx-0 my-2 block">
    YouTube address<input class="block w-full"
      type="url"
      placeholder="https://www.youtube.com/watch?v="
      value={o.url ?? ''}
      onchange={(e) => patch({ url: e.currentTarget.value })}
    />
  </label>
  {#if o.url && !youtubeVideo(o.url)}<p role="alert">Use the address of one YouTube video.</p>{/if}
  {@render shape()}
  <small class="block leading-[1.4]">
    Visitors see the cover first. YouTube loads after they press play, so the page stays fast and YouTube sets
    no cookies before that.
  </small>
{/if}
{#if k === 'Vimeo'}
  <label class="mx-0 my-2 block">
    Vimeo address<input class="block w-full"
      type="url"
      placeholder="https://vimeo.com/"
      value={o.url ?? ''}
      onchange={(e) => patch({ url: e.currentTarget.value })}
    />
  </label>
  {#if o.url && !vimeoVideo(o.url)}<p role="alert">Use the address of one Vimeo video.</p>{/if}
  {@render shape()}
  <small class="block leading-[1.4]">Visitors see the cover first. Vimeo loads after they press play.</small>
{/if}
{#if k === 'Audio'}<label class="mx-0 my-2 block">
    Audio file (HTTPS)<input class="block w-full" type="url" value={o.url ?? ''} onchange={(e) => patch({ url: e.currentTarget.value })} />
  </label>{/if}
{#if k === 'Map'}
  <label class="mx-0 my-2 block">
    Map link or coordinates<input class="block w-full"
      placeholder="35.0116, 135.7681"
      value={o.place ?? ''}
      onchange={(e) => patch({ place: e.currentTarget.value.trim() || undefined })}
    />
  </label>
  {@render shape()}
  <small class="block leading-[1.4]">
    Paste a full Google Maps or OpenStreetMap link. Short links do not contain the place. The map loads from
    OpenStreetMap after visitors press Show map.
  </small>
{/if}
{#if k === 'Section menu'}
  <small class="block leading-[1.4]">With the new design it stays at the top while people scroll, and a flash banner on the page scrolls away.</small>
  <fieldset class="mx-0 my-2 border-0 p-0">
    <legend>Sections in the menu</legend>
    {#each menuParts(page) as part (part.nodeId)}
      <label class="mx-0 my-2 flex items-center gap-2">
        <input class="m-0 block w-auto min-w-0"
          type="checkbox"
          checked={!o.omit?.includes(part.nodeId!)}
          onchange={(e) => {
            const rest = (o.omit ?? []).filter((id) => id !== part.nodeId);
            patch({ omit: e.currentTarget.checked ? rest : [...rest, part.nodeId!] });
          }}
        />{part.heading}
      </label>
    {:else}<small class="block leading-[1.4]">Add sections with a heading first.</small>{/each}
  </fieldset>
{/if}
{#if k === 'Popup'}
  <label class="mx-0 my-2 block">
    Opens after (seconds)<input class="block w-full"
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
  <small class="block leading-[1.4]">Choose who sees it under Animation, Show only if.</small>
{/if}
{#if k === 'Flash banner'}
  <strong>When it shows</strong>
  {@render time('from', 'Starts (your local time)')}
  {@render time('until', 'Ends (your local time)')}
  {#if o.until}{@render toggle('countdown', 'Show the time left')}{/if}
  <fieldset class="mx-0 my-2 border-0 p-0">
    <legend>Show on</legend>
    {#each screens as screen (screen)}
      <label class="mx-0 my-2 flex items-center gap-2">
        <input class="m-0 block w-auto min-w-0"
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
{#if k === 'Countdown'}<label class="mx-0 my-2 block">
    End time (local)<input class="block w-full"
      type="datetime-local"
      value={local(o.deadline)}
      onchange={(e) =>
        patch({ deadline: e.currentTarget.value ? new Date(e.currentTarget.value).toISOString() : '' })}
    />
  </label>{/if}
{#if k === 'Animated drawing'}<small class="block leading-[1.4]">
    Paste an SVG drawing. Move its shapes with a style tag inside it. Scripts, links and other files are not
    allowed. The drawing stands still for visitors who ask for less motion.
  </small>{/if}
{#if k === 'Code'}
  {@const c = block.code}
  <small class="block leading-[1.4]">Screen readers say this name. The widget shows a small tool of your own, or one from another provider, at this place on the page.</small>
  <button onclick={() => code?.()}>Open the code</button>
  <label class="mx-0 my-2 block">
    Height<select
      value={c?.height ? 'fixed' : 'fits'}
      onchange={(e) => save({ ...block, code: { ...c, height: e.currentTarget.value === 'fixed' ? 420 : undefined } })}
    >
      <option value="fits">Fits its content</option><option value="fixed">Always the same</option>
    </select>
  </label>
  {#if c?.height}<label class="mx-0 my-2 block">
      Height in pixels<input
        type="number"
        min={elementLimits.height[0]}
        max={elementLimits.height[1]}
        value={c.height}
        onchange={(e) => {
          const [least, most] = elementLimits.height;
          const height = Math.min(most, Math.max(least, Math.round(Number(e.currentTarget.value)) || 420));
          e.currentTarget.value = String(height);
          save({ ...block, code: { ...c, height } });
        }}
      />
    </label>{/if}
  <label class="mx-0 my-2 block">
    When it may run<select value={c?.needs ?? 'marketing'} onchange={(e) => save({ ...block, code: { ...c, needs: e.currentTarget.value as Need } })}>
      {#each ['necessary', 'statistics', 'marketing'] as const as n (n)}<option value={n}>{codeNeeds[n].label}</option>{/each}
    </select>
  </label>
  <small class="block leading-[1.4]">
    {c?.needs === 'necessary' ? 'Right for a tool of your own that follows nobody.' : 'Until then, visitors see a short text and a button to accept.'}
  </small>
  <small class="mt-3 block leading-[1.4]"><b>It runs in a closed box.</b> It cannot see or change the rest of the page, read cookies or read what visitors type elsewhere.</small>
{/if}
{#if k === 'HTML and CSS'}<small class="block leading-[1.4]">
    Static preview. Use headings, paragraphs, lists, divs, class names and a style tag. Scripts and external
    assets are disabled.
  </small>
  <label class="mx-0 my-2 block">
    Frame height<input class="block w-full min-w-0"
      type="range"
      min="60"
      max="240"
      value={o.size ?? 180}
      onchange={(e) => patch({ size: +e.currentTarget.value })}
    />
  </label>{/if}
{#if k === 'Spacer'}<label class="mx-0 my-2 block">
    Height · {o.size ?? 32}px<input class="block w-full min-w-0"
      type="range"
      max="240"
      value={o.size ?? 32}
      onchange={(e) => patch({ size: +e.currentTarget.value })}
    />
  </label>{/if}
{#if forms.includes(k)}<FormSettings {block} {save} />{/if}
{#if k === 'Entry list'}
  {@const content = pages.filter((p) => p.entries)}
  {#if content.length}<label class="mx-0 my-2 block">
      Entries of<select class="block w-full min-w-0" value={o.of ?? ''} onchange={(e) => patch({ of: e.currentTarget.value || undefined })}>
        <option value="">Choose a content page</option>
        {#each content as p (p.id)}<option value={p.id}>{p.name}</option>{/each}
      </select>
    </label>
  {:else}<small class="block leading-[1.4]">Add a content page on the Storyboard first. Then choose it here.</small>{/if}
  {#if content.some((p) => p.id === o.of && p.entries!.list === page.id)}
    <small class="block leading-[1.4]">This page lists every entry. Change how many stand on each page under Change setup on the Storyboard.</small>
  {:else}<label class="mx-0 my-2 block">
      Entries to show<input class="block w-full" type="number" min="1" max="24" value={o.limit ?? 6} onchange={(e) => patch({ limit: +e.currentTarget.value })} />
    </label>{/if}
{/if}
{#if feeds.includes(k)}
  {#await schema}<small class="block leading-[1.4]">Loading collections…</small>{:then data}
    <label class="mx-0 my-2 block">
      Collection<select class="block w-full min-w-0"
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
      {@const fields = data?.collections.find((c) => c.name === o.source)?.fields ?? []}
      {#each ['titleField', 'bodyField', 'filterField'] as field (field)}
        <label class="mx-0 my-2 block">
          {field === 'titleField'
            ? 'Title field'
            : field === 'bodyField'
              ? 'Body field'
              : 'Filter field'}<select class="block w-full min-w-0"
            value={o[field as keyof Options] ?? ''}
            onchange={(e) => patch({ [field]: e.currentTarget.value })}
          >
            <option value="">Choose field</option>{#each fields as f (f.name)}<option>{f.name}</option>{/each}
          </select>
        </label>
      {/each}
      {#if o.filterField}<label class="mx-0 my-2 block">
          Match this value<input class="block w-full"
            value={o.match ?? ''}
            placeholder="Category, slug or identifier"
            onchange={(e) => patch({ match: e.currentTarget.value })}
          />
        </label>{/if}
      <label class="mx-0 my-2 block">
        Items per page<input class="block w-full"
          type="number"
          min="1"
          max="24"
          value={o.limit ?? 6}
          onchange={(e) => patch({ limit: +e.currentTarget.value })}
        />
      </label>
      <small class="block leading-[1.4]">Only publicly readable content appears.</small>
  {/await}
{/if}
