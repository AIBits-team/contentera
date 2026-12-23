<script lang="ts">
  import type { Block, WebPage } from './site';
  import { staticDocument, nav, feeds, forms } from './catalog';
  import { picture } from './delivery';
  import { art } from './art';
  import Art from './Art.svelte';
  import Buttons from './Buttons.svelte';
  import Player from './Player.svelte';
  import Promo from './Promo.svelte';
  import Slides from './Slides.svelte';
  import { playback } from './behaviors';
  import { cover } from './video';
  import CompareTable from './CompareTable.svelte';
  import BeforeAfter from './BeforeAfter.svelte';
  import Popup from './Popup.svelte';
  import SectionMenu from './SectionMenu.svelte';
  import Viewer from './Viewer.svelte';
  import { float, marquee, zoom } from './behaviors';
  import DataWidget from './DataWidget.svelte';
  let {
    block,
    page,
    href,
    follow,
    editLink,
    phone,
    fresh = false
  }: {
    block: Block;
    page: WebPage;
    href?: (id: string) => string;
    follow?: (id: string) => void;
    editLink?: (i: number) => void;
    phone: boolean;
    fresh?: boolean;
  } = $props();
  const kind = $derived(block.kind),
    o = $derived(block.settings ?? {}),
    items = $derived(o.entries ?? []);
  let step = $state(0),
    now = $state(Date.now()),
    dialog = $state<HTMLDialogElement>();
  const gallery = $derived(kind === 'Gallery' && !!o.zoom);
  const moving = $derived(kind === 'Logo strip' && !!o.marquee);
  /** Behaviors run for visitors. While editing, clicks select the widget. */
  function visit(node: HTMLElement, run?: (node: HTMLElement) => { destroy(): void }) {
    return run && !editLink ? run(node) : undefined;
  }
  const active = $derived(Math.min(step, Math.max(0, items.length - 1)));
  $effect(() => {
    if (kind !== 'Countdown' || !o.deadline) return;
    const timer = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(timer);
  });
</script>

{#snippet links()}
  {#each page.links as link, i (i)}
    {#if href}<a href={href(link.to)}>{link.label}</a>
    {:else}<button onclick={() => (editLink ? editLink(i) : follow?.(link.to))}>{link.label}</button>{/if}
  {:else}{#if editLink}<button onclick={() => editLink?.(-1)}>Add page link</button>{/if}{/each}
{/snippet}
{#snippet film(poster?: string)}
  {#key [o.url, o.autoplay, editLink].join()}<video
      controls
      preload={poster ? 'none' : 'metadata'}
      src={o.url}
      {poster}
      loop={o.loop || undefined}
      muted={o.autoplay || undefined}
      playsinline={o.autoplay || undefined}
      data-autoplay={o.autoplay && !editLink ? '' : undefined}
      style:aspect-ratio={o.ratio?.replace(':', '/')}
      class:upright={o.ratio === '9:16'}
      aria-label={block.heading}
      use:playback
    >
      <track kind="captions" label={items[0]?.label || 'Captions'} src={items[0]?.url || undefined} default />
    </video>{/key}
{/snippet}
{#snippet media(id: string, alt: string, i: number)}
  {#if id}{#await picture(id)}<small>Loading…</small>{:then img}{#if gallery && !editLink}<a
          class="full"
          href={img.src}
          data-full={alt}
          aria-label={'Enlarge ' + (alt || img.alt || 'picture ' + (i + 1))}
        >
          {@render photo(img, alt)}
        </a>{:else}{@render photo(img, alt)}{/if}{:catch}<small>Image unavailable</small>{/await}
  {:else if fresh}<div class="picture"><Art n={i} label={alt} /></div>
  {:else}<img src={art[i % 4]} {alt} />{/if}
{/snippet}
{#snippet photo(img: { src: string; alt: string; srcset?: string }, alt: string)}<img
        src={img.src}
        srcset={img.srcset}
        sizes={img.srcset &&
          (['Logo', 'Author'].includes(kind)
            ? '60px'
            : kind === 'Carousel'
              ? (o.columns ?? 1) > 1
                ? '(max-width:700px) 90vw, 50vw'
                : '100vw'
              : '(max-width:700px) 100vw, 50vw')}
        loading={img.srcset ? 'lazy' : undefined}
        alt={alt || img.alt}
      />{/snippet}
<div class={'widget' + (fresh ? ' fresh is-' + kind.toLowerCase().replaceAll(' ', '-') : '')} style:--focus={(o.focus ?? 50) + '%'}>
  {#if kind === 'HTML and CSS'}<iframe
      title={block.heading}
      sandbox=""
      srcdoc={staticDocument(block.text)}
      height={o.size ?? 180}
    ></iframe>
  {:else if feeds.includes(kind) || forms.includes(kind)}
    {#key kind + JSON.stringify(o)}<DataWidget {block} publicView={!!href} />{/key}
  {:else if nav.includes(kind)}
    <div
      class="navigation"
      role={fresh && href
        ? kind === 'Header'
          ? 'banner'
          : kind === 'Footer'
            ? 'contentinfo'
            : undefined
        : undefined}
      class:stack={kind === 'Footer' || kind === 'Call to action'}
      class:buttons={kind === 'Button group' || kind === 'Call to action'}
    >
      {#if kind !== 'Button group' && kind !== 'Menu'}<strong>{block.heading}</strong>{/if}
      {#if block.text}<span>{block.text}</span>{/if}
      {#if fresh && kind === 'Call to action'}
        <Buttons {block} {page} {href} {follow} {editLink} />
      {:else}<nav aria-label={fresh && kind === 'Header' ? 'Main' : fresh && kind === 'Footer' ? 'Footer' : block.heading}>
        {#if fresh && !page.links.length && !editLink}{:else if kind === 'Header' || kind === 'Menu'}
          <div class="full" class:hide={phone}>{@render links()}</div>
          <details class="mobile" class:show={phone}><summary>Menu</summary>{@render links()}</details>
        {:else}{@render links()}{/if}
      </nav>{/if}
    </div>
  {:else if kind === 'Breadcrumbs'}
    <nav aria-label="Breadcrumbs">
      {#if href}<a
          href={href(page.id).startsWith('/sites/')
            ? href(page.id).split('/').slice(0, 3).join('/') + '/'
            : '/'}
        >
          Home
        </a>{:else}Home{/if} / {page.name}
    </nav>
  {:else if kind === 'Logo' || kind === 'Author'}
    <div class="signature">
      {#if block.image}{@render media(block.image, o.alt ?? '', 0)}{/if}
      <div>
        <strong>{block.heading}</strong>
        <div>{block.text}</div>
      </div>
    </div>
  {:else if kind === 'Badge' || kind === 'Icon'}<span class="pill">{block.heading}</span>
  {:else if kind === 'Divider'}<hr />
  {:else if kind === 'Spacer'}<div style:height={(o.size ?? 32) + 'px'}></div>
  {:else if kind === 'Caption'}<small>{block.heading}</small>
  {:else if kind === 'Rich text'}
    <h2>{block.heading}</h2>
    {#each block.text.split('\n') as line, i (i)}
      {#if line.startsWith('## ')}<h3>{line.slice(3)}</h3>
      {:else}<div>
          {line.startsWith('- ') ? '• ' : ''}{#each line
            .replace(/^- /, '')
            .split('**') as part, k (k)}{#if k % 2}<strong>{part}</strong>{:else}{part}{/if}{/each}
        </div>{/if}
    {/each}
  {:else if kind === 'Flash banner'}
    <Promo {block} {page} {href} {follow} {editLink} />
  {:else if kind === 'Popup'}
    <Popup {block} {page} {href} {follow} {editLink} />
  {:else if kind === 'Section menu'}
    <SectionMenu {block} {page} {href} editing={!!editLink} />
  {:else if kind === 'Floating button'}
    {#if editLink}<small>Stays in the corner of the screen. Buttons can call, write or open a page.</small>{/if}
    {#key !!editLink}<div class="float" role="region" aria-label={block.heading} data-float use:visit={float}>
        <Buttons {block} {page} {href} {follow} {editLink} />
      </div>{/key}
  {:else if kind === 'Audio'}
    <h2>{block.heading}</h2>
    {#if block.text}<p>{block.text}</p>{/if}
    {#if o.url}{#key o.url}<audio controls preload="none" src={o.url} aria-label={block.heading}></audio>{/key}
    {:else if editLink}<p>Add an HTTPS audio address in Settings.</p>{/if}
  {:else if kind === 'YouTube' || kind === 'Vimeo' || kind === 'Map'}
    <h2>{block.heading}</h2>
    <Player {block} editing={!!editLink} />
    {#if block.text}<p class="after">{block.text}</p>{/if}
  {:else if kind === 'Video'}
    <h2>{block.heading}</h2>
    {#if o.url}
      {#if block.image}{#await picture(block.image)}<small>Loading…</small>{:then img}{@render film(
            cover(img)
          )}{:catch}{@render film()}{/await}
      {:else}{@render film()}{/if}{:else}<p>Add an HTTPS video address.</p>{/if}
    <p>{block.text}</p>
  {:else if kind === 'Countdown'}
    <h2>{block.heading}</h2>
    {#if o.deadline}{@const seconds = Math.max(0, Math.ceil((Date.parse(o.deadline) - now) / 1000))}
      <strong>
        {seconds
          ? Math.floor(seconds / 86400) +
            'd ' +
            (Math.floor(seconds / 3600) % 24) +
            'h ' +
            (Math.floor(seconds / 60) % 60) +
            'm ' +
            (seconds % 60) +
            's'
          : block.text || 'Ended'}
      </strong>
    {:else}<p>Choose an end date.</p>{/if}
  {:else if kind === 'Modal'}
    <button onclick={() => dialog?.showModal()}>{block.heading}</button>
    <dialog bind:this={dialog} aria-label={block.heading}>
      <h2>{block.heading}</h2>
      <p>{block.text}</p>
      <button onclick={() => dialog?.close()}>Close</button>
    </dialog>
  {:else if kind === 'Social links'}
    <nav aria-label="Social links">
      {#each items as item, i (i)}{#if item.url}<a href={item.url} rel="noreferrer">
            {item.label}
          </a>{:else if editLink}<span>{item.label} · Add URL</span>{/if}{/each}
    </nav>
  {:else}
    {#if kind === 'Card' && block.image}{@render media(block.image, o.alt ?? '', 0)}{/if}
    <h2>{block.heading}</h2>
    {#if block.text}<p>{block.text}</p>{/if}
    {#if kind === 'FAQ' || kind === 'Accordion'}
      <div class="questions">
        {#each items as item, i (i)}<details>
            <summary>{item.label}</summary>
            <p>{item.detail}</p>
          </details>{/each}
      </div>
    {:else if kind === 'Tabs'}
      <div class="line">
        {#each items as item, i (i)}<button aria-pressed={active === i} onclick={() => (step = i)}>
            {item.label}
          </button>{/each}
      </div>
      <p>{items[active]?.detail ?? ''}</p>
    {:else if (fresh && kind === 'Carousel') || (kind === 'Testimonials' && o.slides)}
      {#if items.length}<Slides {block} {media} editing={!!editLink} quotes={kind === 'Testimonials'} />{/if}
    {:else if kind === 'Comparison table'}<CompareTable {block} />
    {:else if kind === 'Before and after'}<BeforeAfter {block} {media} />
    {:else if kind === 'Timeline'}
      <ol data-cards class="moments">
        {#each items as item, i (i)}
          {@const [title, ...rest] = item.detail.split('\n')}
          <li>
            <span>{item.label}</span>
            {#if title}<strong>{title}</strong>{/if}
            {#if rest.length}<p>{rest.join('\n')}</p>{/if}
            {#if item.url}<a href={item.url}>More about {title || item.label} →</a>{/if}
          </li>
        {/each}
      </ol>
    {:else if moving}
      {#key JSON.stringify(o) + !!editLink}<div class="marquee" data-marquee use:visit={marquee}>
          <div class="window">
          <ul data-strip>
            {#each items as item, i (i)}<li>
                {#if item.image}{@render media(item.image, item.label, i)}{:else}<strong>{item.label}</strong>{/if}
              </li>{/each}
          </ul>
          </div>
          <button data-pause aria-label="Stop the strip" hidden>
            <svg aria-hidden="true" viewBox="0 0 24 24" width="20" height="20">
              <path class="on" d="M9 6v12M15 6v12" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" />
              <path class="off" d="M8 5v14l11-7z" fill="currentColor" />
            </svg>
          </button>
        </div>{/key}
    {:else if kind === 'Carousel' && items.length}
      {@const slide = items[active]}
      {@render media(slide.image, slide.label, active)}
      <div class="line">
        <button
          aria-label="Previous slide"
          onclick={() => (step = (active + items.length - 1) % items.length)}
        >
          ←
        </button><span aria-live="polite">{slide.label} · {active + 1}/{items.length}</span><button
          aria-label="Next slide"
          onclick={() => (step = (active + 1) % items.length)}
        >
          →
        </button>
      </div>
      <p>{slide.detail}</p>
    {:else}
      {#key gallery + JSON.stringify(gallery ? items : 0)}<div class="holder" data-gallery={gallery ? '' : undefined} use:visit={gallery ? zoom : undefined}>
      <div data-cards class="cards" class:stack={o.layout === 'Stack'}>
        {#each items as item, i (i)}
          <div class:tile={!['Gallery', 'Logo strip', 'Team'].includes(kind)} class:picked={kind === 'Pricing' && o.pick === i}>
            {#if kind === 'Pricing' && o.pick === i}<span class="tag">{o.tag || 'Most popular'}</span>{/if}
            {#if kind === 'Gallery' || kind === 'Team' || item.image}{@render media(item.image, item.label, i)}{/if}
            {#if kind === 'Testimonials'}<blockquote>“{item.detail}”</blockquote>
              <b>{item.label}</b>
            {:else}<strong>{item.label}</strong>
              {#if kind === 'Team'}
                {@const [role, ...about] = item.detail.split('\n')}
                <div class="role">{role}</div>
                {#if about.length}<p>{about.join('\n')}</p>{/if}
              {:else if fresh && kind === 'Pricing'}
                {@const [price, ...points] = item.detail.split('\n').filter((l) => l.trim())}
                <div class="price">{price ?? ''}</div>
                {#if points.length}<ul>
                    {#each points as point, k (k)}<li>{point.replace(/^[-•]\s*/, '')}</li>{/each}
                  </ul>{/if}
              {:else}<div>{item.detail}</div>{/if}{/if}
            {#if item.url}<a href={item.url}>{kind === 'Team' ? 'Meet' : kind === 'Pricing' && o.pick !== undefined ? 'Choose' : 'Explore'} {item.label} →</a>{/if}
          </div>
        {/each}
      </div>
      {#if gallery && !editLink}<Viewer label={block.heading} />{/if}
      </div>{/key}
    {/if}
  {/if}
</div>

<style>
  iframe {
    border: none;
    width: 100%;
    display: block;
  }
  .widget {
    line-height: 1.55;
    overflow-wrap: anywhere;
  }
  .navigation,
  .line,
  .signature,
  nav,
  .full {
    display: flex;
    align-items: center;
    gap: 12px;
    flex-wrap: wrap;
  }
  .navigation {
    justify-content: space-between;
  }
  .stack {
    display: flex;
    flex-direction: column;
    align-items: stretch;
  }
  .widget > div > strong {
    display: inline;
  }
  .mobile,
  .hide {
    display: none;
  }
  .show {
    display: block;
  }
  .mobile :is(button, a) {
    display: block;
    margin: 0.5rem;
  }
  .cards {
    display: grid;
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 155px), 1fr));
    gap: var(--space);
  }
  .cards.stack {
    grid-template-columns: 1fr;
  }
  .tile {
    padding: var(--space);
    border: 1px solid #80808044;
    border-radius: var(--round);
    box-shadow: var(--elevation);
  }
  img,
  video {
    display: block;
    width: 100%;
    border-radius: var(--round);
    aspect-ratio: 16/10;
    object-fit: cover;
    object-position: center var(--focus);
    margin-bottom: 8px;
  }
  .signature img {
    width: 60px;
    aspect-ratio: 1;
    margin: 0;
  }
  a,
  button {
    color: inherit;
    text-decoration: underline;
    text-underline-offset: 4px;
    cursor: pointer;
  }
  button,
  .pill,
  .buttons a {
    display: inline-block;
    border: none;
    border-radius: var(--round);
    padding: 9px 16px;
    background: var(--brand);
    color: var(--onbrand);
    text-decoration: none;
  }
  .full button {
    padding: 0;
    background: transparent;
    color: inherit;
  }
  button[aria-pressed='false'] {
    background: transparent;
    color: inherit;
    border: 1px solid;
  }
  details {
    border-bottom: 1px solid #80808066;
    padding: 0.8em 0;
  }
  summary {
    cursor: pointer;
    font-weight: bold;
  }
  h2,
  strong {
    font-family: var(--display);
    line-height: 1.12;
    margin: 0.3em 0;
    display: block;
  }
  h2 {
    font-size: 1.85em;
  }
  strong {
    font-size: 1.35em;
  }
  blockquote {
    margin: 0 0 1em;
    font-style: italic;
  }
  p {
    white-space: pre-wrap;
  }
  dialog {
    max-width: min(88vw, 480px);
    padding: 28px;
    border: none;
    border-radius: var(--round);
  }
  dialog::backdrop {
    background: #10132388;
  }
  .holder {
    display: contents;
  }
  a.full {
    display: block;
    cursor: zoom-in;
  }
  audio {
    display: block;
    width: 100%;
    margin-top: 20px;
  }
  .moments {
    list-style: none;
    margin: 28px 0 0;
    padding: 0;
  }
  .moments li {
    position: relative;
    padding: 0 0 32px 32px;
    border-left: 2px solid var(--line, #80808055);
  }
  .moments li:last-child {
    border-color: transparent;
    padding-bottom: 0;
  }
  .moments li::before {
    content: '';
    position: absolute;
    left: -8px;
    top: 5px;
    width: 14px;
    height: 14px;
    border-radius: 50%;
    background: var(--brand);
  }
  .moments span {
    font-weight: 600;
  }
  .moments strong {
    margin: 4px 0 6px;
  }
  .moments p,
  .is-team p {
    margin: 0;
    color: var(--muted, inherit);
  }
  .role {
    font-weight: 600;
  }
  .cards > div:has(> .role) > :global(:is(img, .picture)) {
    width: 120px;
    aspect-ratio: 1;
    border-radius: 50%;
    overflow: hidden;
  }
  .picked {
    position: relative;
    outline: 2px solid var(--brand);
  }
  .tag {
    align-self: flex-start;
    display: inline-block;
    margin-bottom: 14px;
    padding: 4px 12px;
    border-radius: 99px;
    background: var(--brand);
    color: var(--onbrand);
    font-size: 14px;
    font-weight: 600;
  }
  .marquee {
    display: flex;
    align-items: center;
    gap: 16px;
    min-height: 48px;
    margin-top: 20px;
  }
  .marquee ul {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 16px 0;
    margin: 0;
    padding: 0;
    list-style: none;
  }
  .marquee li {
    flex: none;
    padding-right: clamp(28px, 5cqw, 72px);
  }
  .marquee li strong {
    margin: 0;
    white-space: nowrap;
  }
  .marquee li :global(img) {
    width: auto;
    max-width: 180px;
    height: 48px;
    aspect-ratio: auto;
    object-fit: contain;
    margin: 0;
    border-radius: 0;
  }
  .window {
    flex: 1;
    min-width: 0;
  }
  .marquee:global([data-moving]) .window {
    overflow: hidden;
  }
  .marquee:global([data-moving]) ul {
    flex-wrap: nowrap;
    width: max-content;
    animation: strip var(--time) linear infinite;
  }
  .marquee:global(:is([data-stopped], :hover, :focus-within)) ul {
    animation-play-state: paused;
  }
  .marquee button[data-pause] {
    flex: none;
    display: grid;
    place-items: center;
    width: 44px;
    height: 44px;
    min-height: 44px;
    padding: 0;
    border-radius: 50%;
    background: var(--paper);
    color: var(--ink-base);
    border: 1px solid;
  }
  .marquee button[data-pause][hidden],
  .off,
  .marquee:global([data-stopped]) .on {
    display: none;
  }
  .marquee:global([data-stopped]) .off {
    display: block;
  }
  @keyframes strip {
    to {
      translate: -50%;
    }
  }
  .float:popover-open {
    position: fixed;
    inset: auto max(16px, env(safe-area-inset-right)) max(16px, env(safe-area-inset-bottom)) auto;
    margin: 0;
    padding: 0;
    border: 0;
    overflow: visible;
    background: none;
    color: inherit;
  }
  .float :global(.actions) {
    margin: 0;
  }
  .float:popover-open :global(.actions > *) {
    box-shadow: 0 6px 24px #00000047;
  }
  .float:popover-open :global(.outline) {
    background: var(--paper);
    color: var(--ink-base);
  }
  :global(body:has(.float:popover-open)) {
    padding-bottom: 80px;
  }
  @container (max-width:520px) {
    .mobile {
      display: block;
    }
    .full {
      display: none;
    }
  }

  /* Redesigned output, scoped so earlier websites keep their look. */
  .fresh {
    line-height: 1.6;
  }
  .fresh h2 {
    font: var(--weight) var(--h2) / 1.1 var(--display);
    letter-spacing: -0.02em;
    text-wrap: balance;
    margin: 0 0 14px;
  }
  .fresh h2 + p {
    margin: 0;
    max-width: 65ch;
    color: var(--muted);
  }
  .fresh strong {
    font: var(--weight) 1.25em/1.25 var(--display);
    margin: 0 0 8px;
  }
  .fresh button,
  .fresh .buttons a {
    min-height: 44px;
    padding: 10px 22px;
    font: 600 1em/1.2 var(--body);
    border-radius: min(var(--round), 24px);
  }
  .fresh img,
  .fresh video,
  .fresh .picture {
    border-radius: var(--round);
    margin: 0;
    overflow: hidden;
    aspect-ratio: 3/2;
  }
  .fresh video {
    aspect-ratio: 16/9;
    margin-block: 24px 14px;
    background: #000;
  }
  .fresh .signature :is(img, .picture) {
    width: 60px;
    aspect-ratio: 1;
  }
  .fresh .cards {
    gap: var(--card-gap);
    grid-template-columns: repeat(auto-fit, minmax(min(100%, var(--card-min)), 1fr));
  }
  .fresh .holder > .cards,
  .fresh .questions,
  .fresh h2 ~ .line,
  .fresh h2 ~ .picture {
    margin-top: 32px;
  }
  .fresh .tile {
    display: flex;
    flex-direction: column;
    padding: clamp(22px, 2.6cqw, 34px);
    background: var(--card);
    border-color: var(--line);
    color: var(--muted);
  }
  .fresh .tile :is(strong, b, .price, a) {
    color: var(--fg);
  }
  .fresh .tile > :is(img, .picture) {
    margin-bottom: 22px;
  }
  .fresh .tile > a {
    margin-top: auto;
    padding-top: 18px;
    font-weight: 600;
  }
  .fresh .cards > div:not(.tile) :is(img, .picture) {
    margin-bottom: 14px;
  }
  .is-stats .cards {
    grid-template-columns: repeat(auto-fit, minmax(min(100%, 170px), 1fr));
  }
  .is-stats .tile {
    background: none;
    border: 0;
    box-shadow: none;
    padding: 0;
  }
  .is-stats .tile strong {
    font-size: clamp(2.4rem, 1.4rem + 3cqw, 4rem);
    line-height: 1;
  }
  .is-pricing .price {
    font: var(--weight) 2em/1.15 var(--display);
  }
  .is-pricing ul {
    list-style: none;
    margin: 18px 0 0;
    padding: 0;
    display: grid;
    gap: 8px;
  }
  .is-pricing li::before {
    content: '✓';
    font-weight: 700;
    margin-right: 10px;
    color: var(--fg);
  }
  .is-testimonials blockquote {
    font: 500 1.2em/1.45 var(--display);
    font-style: normal;
    color: var(--fg);
    margin: 0 0 20px;
  }
  .is-testimonials .tile b {
    margin-top: auto;
    font-weight: 500;
    color: var(--muted);
  }
  .is-logo-strip .cards {
    display: flex;
    flex-wrap: wrap;
    align-items: center;
    gap: 16px clamp(28px, 5cqw, 72px);
  }
  .is-logo-strip .cards strong {
    margin: 0;
    color: var(--muted);
  }
  .is-logo-strip .cards :is(img, .picture) {
    width: 130px;
    height: 48px;
    aspect-ratio: auto;
    object-fit: contain;
    border-radius: 0;
  }
  .fresh details {
    max-width: 860px;
    padding: 0;
    border-color: var(--line);
  }
  .fresh summary {
    display: flex;
    justify-content: space-between;
    align-items: center;
    gap: 16px;
    min-height: 60px;
    padding-block: 12px;
    font-size: 1.06em;
    font-weight: 600;
    list-style: none;
  }
  .fresh summary::-webkit-details-marker {
    display: none;
  }
  .fresh summary::after {
    content: '+';
    font-size: 1.5em;
    font-weight: 400;
    line-height: 1;
  }
  .fresh details[open] > summary::after {
    content: '−';
  }
  .fresh details > p {
    margin: 0 0 20px;
    max-width: 65ch;
    color: var(--muted);
  }
  .is-header .navigation {
    min-height: var(--bar);
    flex-wrap: nowrap;
  }
  .is-header strong {
    margin: 0;
  }
  .is-header .full,
  .is-menu .full {
    gap: 4px 26px;
  }
  .fresh nav :is(a, button) {
    display: inline-flex;
    align-items: center;
    min-height: 44px;
    padding: 0;
    background: none;
    color: inherit;
    font: 500 1em/1.2 var(--body);
    text-decoration: none;
  }
  .fresh nav :is(a, button):hover {
    text-decoration: underline;
  }
  .fresh .buttons nav :is(a, button) {
    padding: 10px 22px;
    background: var(--brand);
    color: var(--onbrand);
    font-weight: 600;
  }
  .fresh .mobile {
    border: 0;
    position: relative;
  }
  .fresh .mobile > summary {
    min-height: 44px;
    padding: 0 16px;
    border: 1px solid var(--line);
    border-radius: min(var(--round), 22px);
    font-size: 1em;
  }
  .fresh .mobile > summary::after {
    content: '☰';
    font-size: 1em;
  }
  .fresh .mobile[open] > summary::after {
    content: '✕';
  }
  .fresh .mobile[open] {
    z-index: 5;
  }
  .fresh .mobile[open]::details-content {
    position: absolute;
    right: 0;
    top: calc(100% + 8px);
    width: min(76cqw, 300px);
    padding: 10px 20px;
    background: var(--card);
    color: var(--fg);
    border: 1px solid var(--line);
    border-radius: var(--round);
    box-shadow: 0 16px 40px #00000026;
  }
  .fresh .mobile :is(a, button) {
    display: flex;
    width: 100%;
    margin: 0;
    min-height: 48px;
  }
  .is-footer .navigation {
    display: flex;
    flex-direction: row;
    align-items: start;
    gap: 20px 48px;
  }
  .is-footer .navigation > span {
    color: var(--muted);
    max-width: 44ch;
  }
  .is-footer nav {
    gap: 2px 24px;
    margin-left: auto;
  }
  .is-call-to-action .navigation {
    align-items: center;
    text-align: center;
    gap: 0;
    --alignment: center;
  }
  .is-call-to-action strong {
    font-size: var(--h2);
    line-height: 1.1;
    letter-spacing: -0.02em;
    margin: 0 0 12px;
  }
  .is-call-to-action .navigation > span {
    max-width: 56ch;
    color: var(--muted);
  }
  .is-carousel .picture,
  .is-carousel img {
    aspect-ratio: 16/9;
    width: 100%;
    max-height: max(640px, 44cqw);
  }
  .fresh .upright,
  .upright {
    max-width: 400px;
    margin-inline: auto;
  }
  .fresh .after {
    margin: 14px 0 0;
    max-width: 65ch;
    color: var(--muted);
  }
  .is-card strong,
  .is-card h2 {
    font-size: 1.45em;
    margin-top: 0;
  }
  .is-card :is(img, .picture) {
    margin-bottom: 20px;
  }
  /* On wide screens the questions sit beside their title instead of leaving half the row empty. */
  @container (min-width: 1400px) {
    :is(.is-faq, .is-accordion) {
      display: grid;
      grid-template: auto 1fr / minmax(0, 1fr) minmax(0, 2fr);
      column-gap: 64px;
    }
    .fresh .questions {
      grid-area: 1/2 / span 2;
      margin-top: 0;
    }
    .fresh .questions details {
      max-width: none;
    }
  }
  @container (max-width:520px) {
    .fresh .cards:not(.is-stats .cards) {
      grid-template-columns: 1fr;
    }
    .is-footer .navigation {
      flex-direction: column;
    }
    .is-footer nav {
      margin-left: 0;
    }
  }
</style>
