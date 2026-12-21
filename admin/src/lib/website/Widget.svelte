<script lang="ts">
  import type { Block, WebPage } from './site';
  import { staticDocument, nav, feeds, forms } from './catalog';
  import { picture } from './delivery';
  import { art } from './art';
  import DataWidget from './DataWidget.svelte';
  let {
    block,
    page,
    href,
    follow,
    editLink,
    phone
  }: {
    block: Block;
    page: WebPage;
    href?: (id: string) => string;
    follow?: (id: string) => void;
    editLink?: (i: number) => void;
    phone: boolean;
  } = $props();
  const kind = $derived(block.kind),
    o = $derived(block.settings ?? {}),
    items = $derived(o.entries ?? []);
  let step = $state(0),
    now = $state(Date.now()),
    dialog = $state<HTMLDialogElement>();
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
{#snippet media(id: string, alt: string, i: number)}
  {#if id}{#await picture(id)}<small>Loading…</small>{:then img}<img
        src={img.src}
        alt={alt || img.alt}
      />{:catch}<small>Image unavailable</small>{/await}
  {:else}<img src={art[i % 4]} {alt} />{/if}
{/snippet}
<div class="widget" style:--focus={(o.focus ?? 50) + '%'}>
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
      class:stack={kind === 'Footer' || kind === 'Call to action'}
      class:buttons={kind === 'Button group' || kind === 'Call to action'}
    >
      {#if kind !== 'Button group' && kind !== 'Menu'}<strong>{block.heading}</strong>{/if}
      {#if block.text}<span>{block.text}</span>{/if}
      <nav aria-label={block.heading}>
        {#if kind === 'Header' || kind === 'Menu'}
          <div class="full" class:hide={phone}>{@render links()}</div>
          <details class="mobile" class:show={phone}><summary>Menu</summary>{@render links()}</details>
        {:else}{@render links()}{/if}
      </nav>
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
  {:else if kind === 'Video'}
    <h2>{block.heading}</h2>
    {#if o.url}
      <video controls preload="metadata" src={o.url} aria-label={block.heading}>
        <track
          kind="captions"
          label={items[0]?.label || 'Captions'}
          src={items[0]?.url || undefined}
          default
        />
      </video>{:else}<p>Add an HTTPS video address.</p>{/if}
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
      {#each items as item, i (i)}<details>
          <summary>{item.label}</summary>
          <p>{item.detail}</p>
        </details>{/each}
    {:else if kind === 'Tabs'}
      <div class="line">
        {#each items as item, i (i)}<button aria-pressed={active === i} onclick={() => (step = i)}>
            {item.label}
          </button>{/each}
      </div>
      <p>{items[active]?.detail ?? ''}</p>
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
      <div class="cards" class:stack={o.layout === 'Stack'}>
        {#each items as item, i (i)}
          <div class:tile={kind !== 'Gallery' && kind !== 'Logo strip'}>
            {#if kind === 'Gallery' || item.image}{@render media(item.image, item.label, i)}{/if}
            {#if kind === 'Testimonials'}<blockquote>“{item.detail}”</blockquote>
              <b>{item.label}</b>
            {:else}<strong>{item.label}</strong>
              <div>{item.detail}</div>{/if}
            {#if item.url}<a href={item.url}>Explore {item.label} →</a>{/if}
          </div>
        {/each}
      </div>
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
  @container (max-width:520px) {
    .mobile {
      display: block;
    }
    .full {
      display: none;
    }
  }
</style>
