<script lang="ts">
  import { faceStyle } from './typography';
  import Widget from './Widget.svelte';
  import { legacy, nav, defaults, contrast, grows, type Theme } from './catalog';
  import { rows, balance, regions, type Cell } from './grid';
  import { modern, band, joined, palette, paint } from './look';
  import { fontStack, webfonts } from './catalog';
  import Art from './Art.svelte';
  import Buttons from './Buttons.svelte';
  import type { Snippet } from 'svelte';
  import type { WebPage, Block } from './site';
  import { articles, picture } from './delivery';
  import { art } from './art';
  import { condition, entering, motion, type Audience } from './animate';
  let {
    theme,
    page,
    index,
    active = -1,
    select,
    update,
    follow,
    editLink,
    href,
    device = '',
    sideways = false,
    target = '',
    pick,
    drop,
    start,
    adjust,
    advanced = false,
    dragging = false,
    fragment = false,
    play,
    toolbar,
    append
  }: {
    theme?: Theme;
    page: WebPage;
    index: number;
    active?: number;
    select?: (i: number) => void;
    update?: (i: number, b: Block, merge: boolean) => void;
    follow?: (id: string) => void;
    editLink?: (i: number) => void;
    href?: (id: string) => string;
    device?: string;
    /** Shows a phone on its side, which uses the tablet's columns. */
    sideways?: boolean;
    target?: string;
    pick?: (cell: Cell) => void;
    drop?: (cell: Cell, at?: number) => void;
    start?: (e: DragEvent, i: number) => void;
    adjust?: (r: number, widths: number[]) => void;
    advanced?: boolean;
    dragging?: boolean;
    fragment?: boolean;
    /** Animations and conditions run for this visitor. */
    play?: Audience;
    toolbar?: Snippet;
    /** Shown where a new row would land: at the end of the content, above the footer. */
    append?: Snippet;
  } = $props();
  function edit(node: HTMLElement, props: { i: number; key: 'heading' | 'text'; value: string }) {
    let data = props;
    function sync(p: typeof data) {
      data = p;
      if (document.activeElement !== node && node.textContent !== p.value) node.textContent = p.value;
    }
    let changed = false;
    function commit(e: Event) {
      const s = node.innerText.trim();
      const { key, i, value } = data;
      if ((!s && key === 'heading') || s.length > (key === 'heading' ? 240 : 12000)) {
        if (e.type === 'blur') node.textContent = value;
        return;
      }
      if (s !== value) {
        update?.(i, { ...page.blocks[i], [key]: s }, changed);
        changed = true;
      }
      if (e.type === 'blur') changed = false;
    }
    sync(props);
    node.addEventListener('input', commit);
    node.addEventListener('blur', commit);
    return {
      update: sync,
      destroy() {
        node.removeEventListener('input', commit);
        node.removeEventListener('blur', commit);
      }
    };
  }
  function ink(color: string) {
    return parseInt(color.slice(1, 3), 16) * 299 +
      parseInt(color.slice(3, 5), 16) * 587 +
      parseInt(color.slice(5), 16) * 114 >
      148000
      ? '#173930'
      : '#ffffff';
  }
  const titleIndex = $derived(
    page.blocks.findIndex((b) => legacy.includes(b.kind) && b.kind !== 'Button' && b.kind !== 'Image')
  );
  // The first large picture near the top decides how fast a page feels, so it never waits.
  const firstPicture = $derived(page.blocks.slice(0, 4).findIndex((b) => b.kind === 'Hero' || b.kind === 'Image'));
  const owned = $derived(page.blocks.map((b) => b.action));
  let over = $state('');
  function zone(node: HTMLElement, data: { cell: Cell; at?: number; key: string }) {
    function below(e: DragEvent) {
      const rect = node.getBoundingClientRect();
      return node.tagName === 'SECTION' && data.at !== undefined && e.clientY > rect.top + rect.height / 2;
    }
    function hover(e: DragEvent) {
      if (!drop) return;
      e.preventDefault();
      e.stopPropagation();
      over = below(e) ? 'after' + data.key : data.key;
    }
    function finish(e: DragEvent) {
      hover(e);
      over = '';
      drop?.(data.cell, below(e) ? data.at! + 1 : data.at);
    }
    function leave() {
      over = '';
    }
    function activate(e: MouseEvent) {
      if (
        data.at !== undefined &&
        node.tagName === 'SECTION' &&
        e.target instanceof Element &&
        !e.target.closest('button:not(.actions > button),input,select,textarea,[contenteditable],a,.floating')
      )
        select?.(data.at);
    }
    node.addEventListener('click', activate);
    node.addEventListener('dragover', hover);
    node.addEventListener('drop', finish);
    node.addEventListener('dragleave', leave);
    return {
      update: (v: typeof data) => (data = v),
      destroy() {
        node.removeEventListener('click', activate);
        node.removeEventListener('dragover', hover);
        node.removeEventListener('drop', finish);
        node.removeEventListener('dragleave', leave);
      }
    };
  }
  const layout = $derived(rows(page.grids));
  let resizing = $state<{ r: number; widths: number[] } | null>(null);
  function columns(r: number) {
    const g = layout[r].grid;
    return device === 'Phone' || device === 'Tablet' ? g[device] : g.spans;
  }
  function handle(e: PointerEvent, r: number, c: number) {
    const button = e.currentTarget as HTMLButtonElement;
    const parent = button.closest<HTMLElement>('.grid')!;
    const { gap } = layout[r].grid;
    const spans = columns(r) ?? layout[r].grid.spans;
    const step =
      (parent.getBoundingClientRect().width +
        (gap * parent.getBoundingClientRect().width) / parent.offsetWidth) /
      12;
    const initial = e.clientX;
    button.setPointerCapture(e.pointerId);
    button.onpointermove = (move) => {
      resizing = { r, widths: balance(spans, c, spans[c] + (move.clientX - initial) / step) };
    };
    button.onlostpointercapture = () => {
      resizing = null;
      button.onpointermove = null;
      button.onpointerup = null;
    };
    button.onpointerup = () => {
      if (resizing) adjust?.(r, resizing.widths);
      resizing = null;
    };
  }
  const t: Theme = $derived(theme ?? defaults);
  const fresh = $derived(modern(theme));
  const area = $derived(regions(page.grids, page.blocks));
  const roots = $derived(layout.flatMap((e, i) => (e.siblings === page.grids ? [i] : [])));
  const bands = $derived(
    roots.map((r) => {
      const { grid, start, size } = layout[r];
      return band(grid, page.blocks.slice(start, start + size));
    })
  );
  /** A section menu needs addresses for the parts of the page and stays in view. */
  const guided = $derived(page.blocks.some((b) => b.kind === 'Section menu'));
  const hasNav = $derived(page.blocks.some((b) => nav.includes(b.kind)));
  /** Hero styles belong to the new design. Earlier websites keep one style. */
  const hero = (b: Block) => (fresh && b.kind === 'Hero' ? (b.settings?.variant ?? 'split') : '');
  function surface(b: Block) {
    if (hero(b) === 'cover') return paint(palette(t, { image: 'cover' }));
    if (!fresh) return 'background:' + bg(b) + ';color:' + (theme && bg(b) === t.paper ? t.ink : ink(bg(b)));
    return b.settings?.override ? paint(palette(t, { tone: 'custom', color: b.color })) : undefined;
  }
  const live = $derived(!!href || !!play);
  const waiting = (b: Block) =>
    b.motions?.some((m) => entering.includes(m.effect) && ['view', 'load', 'delay'].includes(m.when));
  function perform(node: HTMLElement, b: Block) {
    if (!play) return;
    const running = [
      ...(b.show ? [condition(node, play)] : []),
      ...(b.motions ? [motion(node, play)] : [])
    ];
    return { destroy: () => running.forEach((r) => r.destroy()) };
  }
  function bg(b: Block) {
    return theme && !b.settings?.override && b.color === '#ffffff' ? t.paper : b.color;
  }
</script>

{#snippet link(j: number)}
  {@const l = page.links[j]}
  {#if l}
    {#if href}<a class="cta" href={href(l.to)}>{l.label} →</a>
    {:else}<button
        disabled={!follow && !editLink}
        class="cta"
        onclick={() => (editLink ? editLink(j) : follow?.(l.to))}
      >
        {l.label} →
      </button>{/if}
  {/if}
{/snippet}
<div
  class="site"
  class:themed={!!theme && !fresh}
  class:fresh
  class:own-width={!grows(t)}
  class:sideways
  style:--accent={t.accent}
  style:--paper={t.paper}
  style:--ink-base={t.ink}
  style:--body={fontStack(t.body ?? 'system-ui', true)}
  style:--weight={t.font === 'Georgia' || webfonts[t.font] === 'serif' ? 500 : 700}
  style:--brand={t.accent}
  style:--onbrand={contrast(t.accent, '#ffffff') >= 4.5 ? 'white' : 'black'}
  style:--round={t.radius + 'px'}
  style:--space={t.space + 'px'}
  style:--display={fontStack(t.font, fresh)}
  style:--scale={t.scale / 100}
  style:--elevation={'0 ' + t.shadow / 2 + 'px ' + t.shadow + 'px #10182820'}
  style:--width={t.width + 'px'}
  style:background={t.paper}
  style:color={t.ink}
  class:guided
  class:moving={live && page.blocks.some((b) => b.motions)}
  class:phone={device === 'Phone'}
  class:tablet={device === 'Tablet'}
  class:simulated={!!device}
  class:editing={!!select}
  class:clean={!!select && !advanced}
  class:dragging
>
  {#if !fragment && !page.blocks.some((b) => b.kind === 'Header')}<div class="mast">
      <span></span>{page.name}
      {#if fresh && !hasNav && page.links.length}<nav aria-label="Pages">
          {#each page.links as l, j (j)}{#if href}<a href={href(l.to)}>{l.label}</a>{:else}<button
                onclick={() => (editLink ? editLink(j) : follow?.(l.to))}
              >
                {l.label}
              </button>{/if}{/each}
        </nav>{/if}
    </div>{/if}
  {#snippet draw(r: number)}{@const group = layout[r].group}{@const widths =
      resizing?.r === r ? resizing.widths : (columns(r) ?? layout[r].grid.spans)}
    <div class="grid" style:--gap={layout[r].grid.gap + 'px'}>
      {#each group as cell, c (c)}
        {@const key = r + '-' + c}
        <div
          class="cell"
          class:chosen={key === target}
          class:over={over === key}
          style:--span={widths[c]}
          style:--mid={device === 'Tablet' && resizing?.r === r
            ? widths[c]
            : (layout[r].grid.Tablet?.[c] ?? (group.length === 1 ? 12 : 6))}
          style:--narrow={device === 'Phone' && resizing?.r === r
            ? widths[c]
            : (layout[r].grid.Phone?.[c] ?? 12)}
          class:filled={!!cell.count || !!cell.children.length}
          use:zone={{ cell, key }}
        >
          {#if pick}<button class="slot" onclick={() => pick?.(cell)}>
              Grid {r + 1} · Cell {c + 1} · {widths[c]}/12 {cell.count || cell.children.length
                ? ''
                : '+ Add widget'}
            </button>{/if}
          {#if adjust && columns(r) && widths[c] !== 12 && c < group.length - 1}
            <button
              class="grip"
              aria-label={'Resize grid ' + (r + 1) + ' columns ' + (c + 1) + ' and ' + (c + 2)}
              title="Drag or use the arrow keys"
              onpointerdown={(e) => handle(e, r, c)}
              onkeydown={(e) => {
                if (e.key === 'ArrowLeft' || e.key === 'ArrowRight') {
                  e.preventDefault();
                  adjust?.(r, balance(widths, c, widths[c] + (e.key === 'ArrowRight' ? 1 : -1)));
                }
              }}
            >
              ⋮
            </button>
          {/if}
          {#each page.blocks.slice(cell.start, cell.start + cell.count) as b, k (k)}
            {@const i = cell.start + k}
            {#if select}<div
                class="line"
                class:over={over === 'b' + i}
                use:zone={{ cell, at: i, key: 'b' + i }}
              ></div>{/if}
            <section
              data-node={b.nodeId}
              data-motion={live && b.motions ? JSON.stringify(b.motions) : undefined}
              data-show={live && b.show ? JSON.stringify(b.show) : undefined}
              data-enter={live && waiting(b) ? '' : undefined}
              use:perform={b}
              id={href && (fresh || guided) ? b.nodeId : undefined}
              class:tinted={fresh && !!b.settings?.override}
              class:active={active === i}
              use:zone={{ cell, at: i, key: 'b' + i }}
              class:before={over === 'b' + i}
              class:after={over === 'afterb' + i}
              style:--desktop-width={b.responsive?.Desktop?.width
                ? b.responsive.Desktop.width + '%'
                : undefined}
              style:--desktop-padding={b.responsive?.Desktop?.padding?.map((n) => n + 'px').join(' ')}
              style:--phone-width={b.responsive?.Phone?.width ? b.responsive.Phone.width + '%' : undefined}
              style:--phone-padding={b.responsive?.Phone?.padding?.map((n) => n + 'px').join(' ')}
              style:--tablet-width={b.responsive?.Tablet?.width ? b.responsive.Tablet.width + '%' : undefined}
              style:--tablet-padding={b.responsive?.Tablet?.padding?.map((n) => n + 'px').join(' ')}
              class:styled={!!b.responsive}
              style:--desktop-space={b.responsive?.Desktop?.space !== undefined
                ? b.responsive.Desktop.space + 'px'
                : undefined}
              style:--desktop-align={b.responsive?.Desktop?.align}
              style:--desktop-size={b.responsive?.Desktop?.size !== undefined
                ? b.responsive.Desktop.size + 'px'
                : undefined}
              style:--desktop-ink={b.responsive?.Desktop?.ink}
              style:--tablet-space={b.responsive?.Tablet?.space !== undefined
                ? b.responsive.Tablet.space + 'px'
                : undefined}
              style:--tablet-align={b.responsive?.Tablet?.align}
              style:--tablet-size={b.responsive?.Tablet?.size !== undefined
                ? b.responsive.Tablet.size + 'px'
                : undefined}
              style:--tablet-ink={b.responsive?.Tablet?.ink}
              style:--phone-space={b.responsive?.Phone?.space !== undefined
                ? b.responsive.Phone.space + 'px'
                : undefined}
              style:--phone-align={b.responsive?.Phone?.align}
              style:--phone-size={b.responsive?.Phone?.size !== undefined
                ? b.responsive.Phone.size + 'px'
                : undefined}
              style:--phone-ink={b.responsive?.Phone?.ink}
              class:hero={b.kind === 'Hero'}
              class:reverse={hero(b) === 'reverse'}
              class:center={hero(b) === 'center'}
              class:poster={hero(b) === 'cover'}
              style={surface(b)}
              style:--focus={(b.settings?.focus ?? 50) + '%'}
              style:--fit={b.settings?.layout === 'Contain' ? 'contain' : 'cover'}
            >
              {#if active === i && toolbar}{@render toolbar()}{/if}
              <div class="inside" class:compact={b.kind === 'Image'}>
                {#if select}<button
                    class="selector"
                    draggable="true"
                    ondragstart={(e) => start?.(e, i)}
                    onclick={() => select?.(i)}
                  >
                    {b.kind} · {i + 1}
                  </button>{/if}
                {#if !legacy.includes(b.kind)}
                  <Widget block={b} {page} {href} {follow} {editLink} phone={device === 'Phone'} {fresh} />
                  {#if fresh && b.kind === 'Card'}<Buttons block={b} {page} {href} {follow} {editLink} />{/if}
                {:else if b.kind === 'Button' && fresh && (b.buttons?.length || b.action !== undefined)}
                  <Buttons block={b} {page} {href} {follow} {editLink} />
                {:else if b.kind === 'Button'}
                  {#if b.action !== undefined}{@render link(b.action)}{:else if select}<button
                      class="cta"
                      onclick={() => select?.(i)}
                    >
                      Choose an action
                    </button>{/if}
                {:else if b.kind !== 'Image'}
                  {#if update}
                    <div
                      role="textbox"
                      aria-label={'Heading ' + (i + 1)}
                      tabindex="0"
                      class="heading"
                      style={faceStyle(b.typography?.heading)}
                      contenteditable="plaintext-only"
                      onfocus={() => select?.(i)}
                      use:edit={{ i, key: 'heading', value: b.heading }}
                    ></div>
                    {#if b.kind !== 'Heading'}<div
                        role="textbox"
                        aria-label={'Description ' + (i + 1)}
                        tabindex="0"
                        class="copy"
                        style={faceStyle(b.typography?.text)}
                        contenteditable="plaintext-only"
                        onfocus={() => select?.(i)}
                        use:edit={{ i, key: 'text', value: b.text }}
                      ></div>{/if}
                  {:else}
                    <svelte:element
                      this={i === titleIndex ? 'h1' : 'h2'}
                      class="heading"
                      style={faceStyle(b.typography?.heading)}
                    >
                      {#if b.typography?.heading?.href}<a
                          style="color:inherit"
                          href={b.typography.heading.href}
                        >
                          {b.heading}
                        </a>{:else}{b.heading}{/if}
                    </svelte:element>
                    {#if b.text && b.kind !== 'Heading'}<p class="copy" style={faceStyle(b.typography?.text)}>
                        {#if b.typography?.text?.href}<a style="color:inherit" href={b.typography.text.href}>
                            {b.text}
                          </a>{:else}{b.text}{/if}
                      </p>{/if}
                  {/if}
                {/if}{#if b.kind === 'Articles'}
                  {#await articles()}<small>Loading stories…</small>
                  {:then items}
                    <div class="stories">
                      {#each items as a, k (k)}<article>
                          {#if fresh}<div class="shot"><Art n={k + 1} /></div>{:else}<img
                              loading="lazy"
                              decoding="async"
                              src={art[(k + 1) % 4]}
                              alt=""
                            />{/if}<strong>
                            {a.title}
                          </strong>
                          <p>{a.summary}</p>
                        </article>{:else}<p>No public articles yet.</p>{/each}
                    </div>
                  {:catch}<p>
                      {select
                        ? 'No public feed. Allow public reads of title and summary on articles to show stories.'
                        : 'Stories are unavailable.'}
                    </p>{/await}
                {/if}
                {#if fresh && ['Hero', 'Newsletter', 'Text'].includes(b.kind)}<Buttons
                    block={b}
                    {page}
                    {href}
                    {follow}
                    {editLink}
                  />{/if}
                {#if !fresh && !hasNav && i === 0 && !owned.includes(0)}{@render link(0)}{/if}
                {#if !fresh && !hasNav && b.kind === 'Newsletter' && !owned.includes(1) && i > 0 && i === page.blocks.findIndex((part) => part.kind === 'Newsletter')}{@render link(
                    1
                  )}{/if}
              </div>
              {#if b.kind === 'Hero' || b.kind === 'Image'}
                {#if b.image}
                  {#await picture(b.image)}<span>Loading image…</span>{:then img}<img
                      class="cover"
                      src={img.src}
                      srcset={img.srcset}
                      sizes={img.srcset && (b.kind === 'Hero' && !['center', 'cover'].includes(hero(b))
                        ? '(max-width:700px) 100vw, 50vw'
                        : '100vw')}
                      loading={img.srcset && i !== firstPicture ? 'lazy' : undefined}
                      fetchpriority={img.srcset && i === firstPicture ? 'high' : undefined}
                      alt={b.settings?.alt || img.alt}
                    />{:catch}<span>{select ? 'Image unavailable to public visitors.' : ''}</span>{/await}
                {:else if fresh}<div class="cover"><Art n={index + i} label={b.settings?.alt} /></div>
                {:else}<img class="cover" src={art[index % 4]} alt={b.settings?.alt ?? ''} />{/if}
                {#if hero(b) === 'cover'}<div class="veil" style:opacity={(b.settings?.shade ?? 55) / 100}></div>{/if}
              {/if}
            </section>
          {/each}
          {#if select}<div class="end" class:over={over === key}>Drop here</div>{/if}
          {#each cell.children as child (child)}{@render draw(child)}{/each}
        </div>{/each}
    </div>{/snippet}
  {#snippet strip(r: number)}
    {@const n = roots.indexOf(r)}
    {@const style = bands[n]}
    <div
      class={'band space-' + (style.space ?? 'medium')}
      class:full={style.full}
      class:tall={style.tall}
      class:joined={joined(bands[n - 1], style)}
      class:framed={!!style.image}
      style={paint(palette(t, style))}
    >
      {#if style.image}{#await picture(style.image) then img}<img
            class="backdrop"
            src={img.src}
            srcset={img.srcset}
            sizes={img.srcset && '100vw'}
            loading={img.srcset && n > 1 ? 'lazy' : undefined}
            alt=""
          />{:catch}<span></span>{/await}
        <div class="shade" style:opacity={(style.shade ?? 55) / 100}></div>{/if}
      <div class="wrap site:text-body">{@render draw(r)}</div>
    </div>
  {/snippet}
  {#if fresh}
    {#each roots.slice(0, area.lead) as r (r)}{@render strip(r)}{/each}
    <svelte:element this={href ? 'main' : 'div'}>
      {#each roots.slice(area.lead, area.tail) as r (r)}{@render strip(r)}{/each}
      {@render append?.()}
    </svelte:element>
    {#each roots.slice(area.tail) as r (r)}{@render strip(r)}{/each}
  {:else}{#each append ? roots.slice(0, area.tail) : roots as r (r)}{@render draw(r)}{/each}
    {#if append}{@render append()}{#each roots.slice(area.tail) as r (r)}{@render draw(r)}{/each}{/if}{/if}
  {#each page.links as l, j (l.to + j)}{#if !fresh && !hasNav && !owned.includes(j) && j > 0 && !(j === 1 && page.blocks.findIndex((part) => part.kind === 'Newsletter') > 0)}<div
        class="extra"
      >
        {@render link(j)}
      </div>{/if}{/each}
</div>

<style>
  .themed .inside:not(.compact) {
    padding: var(--inner, min(var(--space), 10%));
  }
  .themed section {
    box-shadow: var(--elevation);
    border-radius: var(--round);
  }
  .themed .heading,
  .themed .mast,
  .themed .stories strong {
    font-family: var(--display);
  }
  .themed .heading {
    font-size: calc(clamp(25px, 4cqw, 52px) * var(--scale));
  }
  .themed .copy,
  .themed .inside {
    font-size: calc(16px * var(--scale));
  }
  .themed .cta {
    background: var(--brand);
    color: var(--onbrand);
    border-radius: var(--round);
  }
  .site :global(:focus-visible) {
    outline: 3px solid var(--brand);
    outline-offset: 3px;
  }

  .grid {
    display: grid;
    grid-template-columns: repeat(12, minmax(0, 1fr));
    gap: var(--gap);
  }
  .cell {
    grid-column: span var(--span);
    min-width: 0;
    container-type: inline-size;
    display: flex;
    flex-direction: column;
    gap: var(--gap);
  }
  .grip {
    position: absolute;
    top: 42px;
    right: calc(var(--gap) / -2 - 8px);
    z-index: 3;
    cursor: col-resize;
    touch-action: none;
    width: 16px;
    padding: 4px 0;
    background: var(--editor-accent);
    color: white;
    border: none;
    border-radius: 6px;
  }
  .grip:hover,
  .grip:focus-visible {
    background: var(--accent-active);
    box-shadow: 0 0 0 3px var(--selected);
  }
  .slot {
    max-width: 100%;
    overflow-wrap: anywhere;
    white-space: normal;
  }
  .grid .grid {
    margin: 0;
    width: 100%;
  }
  .editing .cell > .grid {
    margin-top: var(--gap);
  }
  .editing .cell {
    position: relative;
    outline: 1px dashed var(--chart-2);
    outline-offset: -1px;
    padding: 5px;
    gap: 0;
  }
  .editing > .grid {
    margin: 10px;
  }
  .slot,
  .end {
    background: var(--selected);
    color: var(--link);
    font-size: 11px;
    padding: 5px;
    border: none;
    text-align: center;
  }
  .slot {
    align-self: flex-start;
  }
  .chosen > .slot,
  .over {
    background: var(--editor-accent);
    color: white;
  }
  section + .line {
    height: var(--gap);
  }
  .before {
    box-shadow: inset 0 5px var(--editor-accent);
  }
  .line {
    height: 5px;
  }
  .selector {
    cursor: grab;
    z-index: 1;
  }
  .tablet {
    max-width: 720px;
  }
  .tablet .grid {
    grid-template-columns: repeat(12, minmax(0, 1fr));
  }
  .tablet .cell {
    grid-column: span var(--mid);
  }
  .phone .grid {
    grid-template-columns: repeat(12, minmax(0, 1fr));
  }
  .phone .cell {
    grid-column: span var(--narrow);
  }
  @container (max-width:900px) {
    .site:not(.editing) .grid {
      grid-template-columns: repeat(12, minmax(0, 1fr));
    }
    .site:not(.editing) .cell {
      grid-column: span var(--mid);
    }
  }
  @container (max-width:560px) {
    .site:not(.editing) .grid {
      grid-template-columns: repeat(12, minmax(0, 1fr));
    }
    .site:not(.editing) .cell {
      grid-column: span var(--narrow);
    }
  }
  .site.editing {
    overflow: visible;
  }
  .editing section {
    padding-top: 24px;
  }
  .editing .cell:has(.active),
  .editing .active {
    z-index: 5;
  }

  .site {
    container-type: inline-size;
    margin: 0 auto;
    background: #fff;
    color: #19372e;
    max-width: var(--width);
    overflow: hidden;
    border-radius: 14px;
    overflow-wrap: anywhere;
  }
  /* Clipped, not scrollable: an element that slides in never widens the page. */
  .site.moving {
    overflow: clip;
  }
  section:global([data-away]),
  :is(.band, .grid):has(section:global([data-away])):not(:has(section:not(:global([data-away])))) {
    display: none;
  }
  .phone {
    max-width: 390px;
  }
  .mast {
    display: flex;
    gap: 9px;
    padding: 18px 5%;
    align-items: center;
    font: bold 21px Georgia;
  }
  .mast span {
    border-radius: 50%;
    width: 18px;
    height: 18px;
    background: #d96e44;
  }
  section {
    display: block;
    position: relative;
  }
  .hero {
    display: grid;
    grid-template-columns: 48% 52%;
  }
  .inside {
    padding: var(--inner, 5%);
    min-width: 0;
  }
  .inside.compact {
    padding: var(--inner, 0);
  }
  .hero .inside {
    padding: var(--inner, 15% 10%);
  }
  .cover {
    width: 100%;
    height: 100%;
    min-height: 35cqw;
    object-fit: var(--fit);
    object-position: center var(--focus);
  }
  .active {
    outline: 3px solid var(--editor-accent);
    outline-offset: -3px;
  }
  .selector {
    position: absolute;
    left: 0;
    top: 0;
    padding: 4px 9px;
    background: var(--editor-accent);
    color: white;
    border: 0;
    font-size: 11px;
    border-radius: 0 0 7px;
  }
  .selector:hover {
    background: var(--accent-active);
  }
  .heading {
    font: normal clamp(25px, 4cqw, 52px)/1.08 Georgia;
    letter-spacing: -0.04em;
    color: inherit;
    margin: 8px 0 14px;
  }
  .hero .heading {
    font-size: clamp(34px, 5.8cqw, 78px);
  }
  .copy {
    white-space: pre-wrap;
    margin: 10px 0 18px;
    font-size: clamp(14px, 1.65cqw, 18px);
  }
  [contenteditable]:hover {
    outline: 1px dashed var(--editor-accent);
  }
  .copy[contenteditable]:empty:before {
    content: 'Add text…';
    opacity: 0.65;
  }
  .cta {
    display: inline-block;
    background: #183c33;
    color: white;
    border-radius: 26px;
    border: 1px solid #ffffff85;
    padding: 11px 16px;
    font-size: 14px;
    text-decoration: none;
    white-space: normal;
  }
  .extra {
    display: inline-block;
    padding: 12px;
  }
  .stories {
    display: grid;
    grid-template-columns: repeat(3, minmax(0, 1fr));
    gap: 12px;
  }
  .stories img {
    width: 100%;
    height: 14cqw;
    object-fit: cover;
    border-radius: 9px;
  }
  .stories strong {
    display: block;
    font: normal clamp(18px, 2.5cqw, 32px) Georgia;
    margin-top: 8px;
  }
  @container (max-width:560px) {
    .hero {
      display: flex;
      flex-direction: column-reverse;
    }
    .cover {
      height: 185px;
    }
    .inside,
    .hero .inside {
      padding: var(--inner, 30px 22px);
    }
    .stories {
      grid-template-columns: 1fr;
    }
    .stories img {
      height: 160px;
    }
  }

  .clean .cell {
    outline: none;
    padding: 0;
  }
  .clean .cell:not(.filled) > .grip {
    top: 12px;
  }
  .clean .cell:has(> .grid) > .slot {
    pointer-events: auto;
  }
  .clean .cell:has(> .grid) > .slot:hover {
    opacity: 1;
  }
  .editing section.active .selector {
    opacity: 1;
  }
  .clean .selector {
    max-width: 100%;
    overflow: hidden;
    white-space: nowrap;
  }
  .clean .cell.chosen:not(.filled) > .slot {
    background: var(--editor-accent);
    color: white;
  }
  .clean .filled > .slot,
  .clean .filled > .end {
    position: absolute;
    opacity: 0;
    pointer-events: none;
    z-index: 2;
  }
  .clean:not(.dragging) .filled > .slot:focus-visible {
    opacity: 1;
    pointer-events: auto;
  }
  .clean .end {
    display: none;
  }
  .clean.dragging .cell {
    outline: 1px dashed var(--editor-accent);
  }
  .clean.dragging .cell.over {
    outline: 3px solid var(--editor-accent);
    background: var(--selected);
  }
  .clean.dragging .selector {
    pointer-events: none;
  }
  .clean .cell:not(.filled) {
    min-height: 52px;
    justify-content: center;
  }
  .clean .cell:not(.filled) > .slot {
    width: 100%;
    min-height: 48px;
    border: 1px dashed var(--chart-2);
  }
  .clean section {
    padding-top: 0;
  }
  .clean section:not(:hover):not(:focus-within):not(.active) .selector {
    opacity: 0;
  }
  .clean .cell:not(:hover):not(:focus-within) > .grip {
    opacity: 0.32;
  }
  .editing section:hover {
    outline: 2px solid var(--editor-accent);
    outline-offset: -2px;
  }
  .editing section.before {
    box-shadow: inset 0 5px var(--editor-accent);
  }
  .editing section.after {
    box-shadow: inset 0 -5px var(--editor-accent);
  }
  .editing section:is(.before, .after)::after {
    content: 'Insert here';
    position: absolute;
    left: 40%;
    color: white;
    background: var(--editor-accent);
    font: 12px system-ui;
    padding: 4px 8px;
    border-radius: 6px;
    z-index: 4;
    pointer-events: none;
  }
  .before::after {
    top: 0;
  }
  .after::after {
    bottom: 0;
  }
  .site.tablet {
    max-width: 720px;
  }
  .site {
    container-name: website;
  }
  .styled {
    --inner: var(--desktop-padding);
    --measure: var(--desktop-width);
    --sz: var(--desktop-size);
    --pad: var(--desktop-space);
    --alignment: var(--desktop-align);
    --ink: var(--desktop-ink);
  }
  .tablet .styled {
    --inner: var(--tablet-padding);
    --measure: var(--tablet-width);
    --sz: var(--tablet-size);
    --pad: var(--tablet-space);
    --alignment: var(--tablet-align);
    --ink: var(--tablet-ink);
  }
  .phone .styled {
    --inner: var(--phone-padding);
    --measure: var(--phone-width);
    --sz: var(--phone-size);
    --pad: var(--phone-space);
    --alignment: var(--phone-align);
    --ink: var(--phone-ink);
  }
  @container website (max-width:900px) {
    .site:not(.editing):not(.simulated) .styled {
      --inner: var(--tablet-padding);
      --measure: var(--tablet-width);
      --sz: var(--tablet-size);
      --pad: var(--tablet-space);
      --alignment: var(--tablet-align);
      --ink: var(--tablet-ink);
    }
  }
  @container website (max-width:560px) {
    .site:not(.editing):not(.simulated) .styled {
      --inner: var(--phone-padding);
      --measure: var(--phone-width);
      --sz: var(--phone-size);
      --pad: var(--phone-space);
      --alignment: var(--phone-align);
      --ink: var(--phone-ink);
    }
  }
  .styled {
    width: var(--measure, 100%);
    box-sizing: border-box;
    margin-top: var(--pad, 0);
  }
  .styled .inside {
    text-align: var(--alignment, inherit);
    color: var(--ink, inherit);
  }
  .site .styled .heading {
    font-size: var(--sz, calc(clamp(25px, 4cqw, 52px) * var(--scale, 1)));
  }
  .site .styled.hero .heading {
    font-size: var(--sz, clamp(34px, 5.8cqw, 78px));
  }
  .site .styled .cta {
    font-size: var(--sz, 14px);
  }
  .copy {
    white-space: pre-line;
  }

  /* Redesigned output. Every rule is scoped to .fresh so earlier websites keep their look. */
  .fresh {
    max-width: none;
    border-radius: 0;
    overflow: clip;
    font-family: var(--body);
    font-size: calc(17px * var(--scale));
    line-height: 1.6;
  }
  .band {
    position: relative;
    padding-block: var(--band);
    --band: var(--section);
  }
  .space-none {
    --band: 0px;
  }
  .space-small {
    --band: var(--section-sm);
  }
  .space-large {
    --band: var(--section-lg);
  }
  .joined {
    padding-top: 0;
  }
  .tall {
    min-height: min(86vh, 900px);
    display: grid;
    align-items: center;
  }
  .wrap {
    position: relative;
    width: 100%;
    max-width: calc(var(--content) + 2 * var(--edge));
    margin-inline: auto;
    padding-inline: var(--edge);
  }
  .full > .wrap {
    max-width: none;
    padding-inline: 0;
  }
  .backdrop,
  .shade {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    object-fit: cover;
  }
  .shade {
    background: #000;
  }
  .framed {
    background: #000 !important;
  }
  .fresh.site .grid {
    column-gap: max(var(--gap), var(--gutter));
    row-gap: max(var(--gap), 28px);
    align-items: center;
  }
  .fresh .cell {
    gap: max(var(--gap), 20px);
  }
  .fresh .inside {
    padding: var(--inner, 0);
  }
  .fresh .tinted {
    border-radius: var(--round);
    overflow: hidden;
  }
  .fresh .tinted .inside:not(.compact) {
    padding: var(--inner, clamp(22px, 5cqw, 44px));
  }
  .fresh .heading {
    font-family: var(--display);
    font-weight: var(--weight);
    font-size: var(--h2);
    line-height: 1.1;
    letter-spacing: -0.02em;
    text-wrap: balance;
    margin: 0 0 14px;
  }
  .fresh.site .styled .heading {
    font-size: var(--sz, var(--h2));
  }
  .fresh .copy {
    font-size: 1.06em;
    max-width: 65ch;
    margin: 0;
    color: var(--muted);
  }
  .fresh .styled .copy {
    color: var(--ink, var(--muted));
    margin-inline: var(--center, 0);
  }
  .fresh .hero {
    grid-template-columns: minmax(0, 1fr) minmax(0, 1fr);
    gap: clamp(24px, 4cqw, 64px);
    align-items: center;
  }
  .fresh .hero .inside {
    padding: var(--inner, 0);
  }
  .fresh.site .hero .heading,
  .fresh.site .styled.hero .heading {
    font-size: var(--sz, var(--h1));
    line-height: 1.04;
    margin-bottom: 18px;
  }
  .fresh .hero .copy {
    font-size: 1.18em;
    max-width: 44ch;
  }
  .fresh .cover {
    height: auto;
    min-height: 0;
    aspect-ratio: 4/3;
    border-radius: var(--round);
    overflow: hidden;
  }
  .fresh .reverse .inside {
    order: 2;
  }
  .fresh .center {
    display: flex;
    flex-direction: column;
    align-items: stretch;
    --alignment: center;
  }
  .fresh .center .inside {
    text-align: center;
  }
  .fresh .center .copy {
    margin-inline: auto;
    max-width: 56ch;
  }
  .fresh .center .cover {
    aspect-ratio: 21/9;
  }
  .fresh .poster {
    display: grid;
    grid-template-columns: minmax(0, 1fr);
    align-items: center;
    min-height: var(--poster);
    overflow: hidden;
    background: #000 !important;
  }
  .fresh .poster .inside {
    position: relative;
    z-index: 1;
    width: 100%;
    max-width: calc(var(--content) + 2 * var(--edge));
    margin-inline: auto;
    padding: var(--inner, var(--section-lg) var(--edge));
  }
  .fresh .poster .cover,
  .veil {
    position: absolute;
    inset: 0;
    width: 100%;
    height: 100%;
    aspect-ratio: auto;
    border-radius: 0;
  }
  .veil {
    background: #000;
  }
  @media (max-height: 500px) and (orientation: landscape) {
    .fresh .hero:not(.center, .poster) > .cover {
      aspect-ratio: 16/9;
      max-height: 62svh;
    }
  }
  .sideways .hero:not(.center, .poster) > .cover {
    aspect-ratio: 16/9;
    max-height: 240px;
  }
  .site.sideways {
    max-width: 844px;
  }
  /* A banner that is over, closed or meant for another screen leaves no gap. */
  .site:not(.editing) section:has(:global(.promo:is([hidden], [data-closed]))) {
    display: none;
  }
  @container website (max-width:560px) {
    .site:not(.editing) section:has(:global(.promo.no-phone)) {
      display: none;
    }
  }
  @container website (min-width:560.02px) and (max-width:900px) {
    .site:not(.editing) section:has(:global(.promo.no-tablet)) {
      display: none;
    }
  }
  @container website (min-width:900.02px) {
    .site:not(.editing) section:has(:global(.promo.no-desktop)) {
      display: none;
    }
  }
  .fresh:not(.editing) > .band:has(:global(.promo.stick)) {
    position: sticky;
    top: 0;
    z-index: 6;
  }
  .fresh:not(.editing) .band:has(:global(.parts)) {
    position: sticky;
    top: 0;
    z-index: 5;
    border-bottom: 1px solid var(--line);
  }
  .fresh.guided:not(.editing) > .band:has(:global(.promo.stick)) {
    position: static;
  }
  .guided section {
    scroll-margin-top: 76px;
  }
  .fresh .compact + .cover {
    aspect-ratio: 3/2;
  }
  .fresh .stories {
    grid-template-columns: repeat(auto-fit, minmax(min(100%, var(--card-min)), 1fr));
    gap: var(--card-gap);
    margin-top: 28px;
  }
  .fresh .stories .shot {
    aspect-ratio: 3/2;
    border-radius: var(--round);
    overflow: hidden;
  }
  .fresh .stories strong {
    font: var(--weight) 1.3em/1.2 var(--display);
    margin-top: 16px;
  }
  .fresh .stories p {
    margin: 6px 0 0;
    color: var(--muted);
  }
  .fresh .mast {
    max-width: calc(var(--content) + 2 * var(--edge));
    margin: auto;
    padding: 20px var(--edge);
    font: var(--weight) 1.2em/1.2 var(--display);
    flex-wrap: wrap;
  }
  .fresh .mast span {
    background: var(--accent);
  }
  .mast nav {
    display: flex;
    flex-wrap: wrap;
    gap: 4px 22px;
    margin-left: auto;
  }
  .mast nav :is(a, button) {
    font: 500 16px/44px var(--body);
    color: inherit;
    background: none;
    border: 0;
    padding: 0;
    text-decoration: none;
    cursor: pointer;
  }
  @container (max-width:560px) {
    .fresh .hero {
      display: flex;
      flex-direction: column;
      align-items: stretch;
    }
    .fresh .hero .inside,
    .fresh .inside {
      padding: var(--inner, 0);
    }
    .fresh .reverse {
      flex-direction: column-reverse;
    }
    .fresh .poster {
      justify-content: center;
    }
    .fresh .poster .inside {
      padding: var(--inner, 64px var(--edge));
    }
    .fresh .center .cover {
      aspect-ratio: 4/3;
    }
    .fresh .cover {
      height: auto;
    }
    .fresh .stories {
      grid-template-columns: 1fr;
    }
  }
</style>
