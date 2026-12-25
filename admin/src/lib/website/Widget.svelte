<script lang="ts">
  import type { Block, WebPage } from './site';
  import { staticDocument, nav, feeds, forms } from './catalog';
  import { drawingSources } from './drawing';
  import { picture } from './delivery';
  import { art } from './art';
  import Art from './Art.svelte';
  import Buttons from './Buttons.svelte';
  import LookSwitch from './LookSwitch.svelte';
  import Player from './Player.svelte';
  import Promo from './Promo.svelte';
  import Slides from './Slides.svelte';
  import { playback } from './behaviors';
  import { own } from './own';
  import { cover } from './video';
  import CompareTable from './CompareTable.svelte';
  import BeforeAfter from './BeforeAfter.svelte';
  import Popup from './Popup.svelte';
  import SectionMenu from './SectionMenu.svelte';
  import Viewer from './Viewer.svelte';
  import { float, marquee, zoom } from './behaviors';
  import Form from './Form.svelte';
  import DataWidget from './DataWidget.svelte';
  import EntryList from './EntryList.svelte';
  let {
    block,
    page,
    href,
    follow,
    editLink,
    phone,
    fresh = false,
    top = false,
    flips
  }: {
    block: Block;
    page: WebPage;
    href?: (id: string) => string;
    follow?: (id: string, path?: string) => void;
    editLink?: (i: number) => void;
    phone: boolean;
    fresh?: boolean;
    /** Its heading is the main one of the page. */
    top?: boolean;
    /** The header has the button for the dark version. */
    flips?: false | { flip?: () => void; dark: boolean };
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
  /** Classes for the design in use. The first design keeps its own look. */
  const pick = (first: string, redesigned: string) => (fresh ? redesigned : first);
  const row = 'site:flex site:flex-wrap site:items-center ';
  const press = $derived(
    'site:inline-block site:border-0 site:bg-brand site:text-on-brand site:no-underline site:underline-offset-4 site:cursor-pointer ' +
      pick(
        'site:px-4 site:py-[9px] site:rounded-theme',
        'site:min-h-11 site:px-5.5 site:py-2.5 site:rounded-button site:font-body site:font-[600] site:text-[1em]/[1.2]'
      )
  );
  const note = 'site:font-fine site:font-note site:text-[length:var(--small-size,smaller)]/[var(--small-line,inherit)] site:tracking-note';
  const tab = $derived(
    press +
      ' site:aria-[pressed=false]:bg-transparent site:aria-[pressed=false]:text-inherit site:aria-[pressed=false]:border site:aria-[pressed=false]:border-current'
  );
  const plain = 'site:text-inherit site:underline site:underline-offset-4 site:cursor-pointer';
  /** Links in a menu, a footer or a list of pages */
  const flat = $derived(
    pick(
      plain,
      'site:inline-flex site:items-center site:min-h-11 site:p-0 site:border-0 site:bg-transparent site:text-inherit site:font-body site:font-[500] site:text-[1em]/[1.2] site:no-underline site:underline-offset-4 site:cursor-pointer site:hover:underline'
    )
  );
  const title = $derived(
    pick(
      'site:block site:mx-0 site:my-[0.3em] site:font-display site:text-[1.85em]/[1.12]',
      kind === 'Card'
        ? 'site:block site:mx-0 site:mt-0 site:mb-3.5 site:font-sub site:font-subtitle site:text-[length:var(--subheading-size,1.45em)]/[var(--subheading-line,1.1)] site:tracking-(--subheading-spacing,-0.02em) site:text-balance'
        : 'site:block site:mx-0 site:mt-0 site:mb-3.5 site:font-display site:font-title site:text-(length:--h2)/title site:tracking-title site:text-balance'
    )
  );
  const strong = $derived(
    'site:block ' +
      pick('site:font-display ', 'site:font-sub ') +
      pick('site:mx-0 site:my-[0.3em] site:text-[1.35em]/[1.12]', 'site:mx-0 site:mt-0 site:mb-2 site:font-subtitle site:text-[length:var(--subheading-size,1.25em)]/[var(--subheading-line,1.25)] site:tracking-subtitle')
  );
  const words = $derived(
    'site:whitespace-pre-wrap' + pick('', ' site:[h2+&]:m-0 site:[h2+&]:max-w-prose site:[h2+&]:text-muted')
  );
  /** Pictures take the shape that their widget needs. */
  const shot = $derived.by(() => {
    if (kind === 'Before and after') return 'site:aspect-[16/9] site:m-0 site:overflow-hidden';
    if (kind === 'Logo' || kind === 'Author') return 'site:w-15 site:aspect-square site:m-0 site:rounded-theme';
    if (moving) return 'site:w-auto site:max-w-[180px] site:h-12 site:aspect-auto site:object-contain site:m-0';
    if (kind === 'Team')
      return 'site:w-30 site:aspect-square site:rounded-full site:overflow-hidden ' + pick('site:mb-2', 'site:mb-3.5');
    if (!fresh) return 'site:aspect-[16/10] site:mb-2 site:rounded-theme';
    if (kind === 'Logo strip') return 'site:w-[130px] site:h-12 site:aspect-auto site:object-contain site:mb-3.5 site:overflow-hidden';
    if (kind === 'Carousel')
      return 'site:w-full site:aspect-[16/9] site:max-h-[max(640px,44cqw)] site:mb-4 site:rounded-theme site:overflow-hidden';
    return (
      'site:aspect-[3/2] site:rounded-theme site:overflow-hidden ' +
      (kind === 'Card' ? 'site:mb-5' : kind === 'Gallery' ? 'site:mb-3.5' : 'site:mb-5.5')
    );
  });
  const photoShape = $derived(
    'site:block site:object-[center_var(--focus)] ' +
      (/site:w-/.test(shot) ? '' : 'site:w-full ') +
      (shot.includes('object-contain') ? '' : 'site:object-cover ') +
      shot
  );
  const cards = $derived(
    kind === 'Logo strip' && fresh
      ? 'site:flex site:flex-wrap site:items-center site:gap-x-[clamp(28px,5cqw,72px)] site:gap-y-4 site:mt-8'
      : 'site:grid ' +
          (fresh
            ? 'site:gap-(--card-gap) site:mt-8 ' +
              (kind === 'Stats'
                ? 'site:grid-cols-[repeat(auto-fit,minmax(min(100%,170px),1fr))]'
                : 'site:grid-cols-[repeat(auto-fit,minmax(min(100%,var(--card-min)),1fr))] site:slim:grid-cols-1')
            : 'site:gap-(--space) ' +
              (o.layout === 'Stack'
                ? 'site:grid-cols-1'
                : 'site:grid-cols-[repeat(auto-fit,minmax(min(100%,155px),1fr))]'))
  );
  const tile = $derived(
    ['Gallery', 'Logo strip', 'Team'].includes(kind)
      ? ''
      : kind === 'Stats' && fresh
        ? 'tile site:flex site:flex-col site:text-muted'
        : 'tile site:border site:rounded-theme site:shadow-theme ' +
          pick(
            'site:p-(--space) site:border-[#80808044]',
            'site:flex site:flex-col site:p-[clamp(22px,2.6cqw,34px)] site:bg-card site:border-line site:text-muted'
          )
  );
  const name = $derived(
    kind === 'Stats' && fresh
      ? 'site:block site:mx-0 site:mt-0 site:mb-2 site:font-display site:font-title site:text-[clamp(2.4rem,1.4rem+3cqw,4rem)]/none site:text-fg'
      : kind === 'Logo strip' && fresh
        ? 'site:block site:m-0 site:font-display site:font-title site:text-[1.25em]/[1.25] site:text-muted'
        : strong + (fresh && tile ? ' site:text-fg' : '')
  );
  const question = $derived(
    pick(
      'site:py-[0.8em] site:border-b site:border-[#80808066]',
      'site:group site:max-w-[860px] site:roomy:max-w-none site:border-b site:border-line'
    )
  );
  const summary = $derived(
    pick(
      'site:cursor-pointer site:font-[700]',
      "site:flex site:justify-between site:items-center site:gap-4 site:min-h-15 site:py-3 site:text-[1.06em] site:font-[600] site:list-none site:cursor-pointer site:[&::-webkit-details-marker]:hidden site:after:content-['+'] site:after:text-[1.5em]/none site:after:font-[400] site:group-open:after:content-['−']"
    )
  );
  const menu = $derived(
    (phone ? 'site:block ' : 'site:hidden site:slim:block ') +
      pick(
        'site:py-[0.8em] site:border-b site:border-[#80808066]',
        'site:group site:relative site:open:z-5 site:open:details-content:absolute site:open:details-content:right-0 site:open:details-content:top-[calc(100%+8px)] site:open:details-content:w-[min(76cqw,300px)] site:open:details-content:px-5 site:open:details-content:py-2.5 site:open:details-content:bg-card site:open:details-content:text-fg site:open:details-content:border site:open:details-content:border-line site:open:details-content:rounded-theme site:open:details-content:shadow-[0_16px_40px_#00000026]'
      )
  );
  const menuButton = $derived(
    pick(
      'site:cursor-pointer site:font-[700]',
      "site:flex site:justify-between site:items-center site:gap-4 site:min-h-11 site:px-4 site:border site:border-line site:rounded-[min(var(--round),22px)] site:text-[1em] site:font-[600] site:list-none site:cursor-pointer site:[&::-webkit-details-marker]:hidden site:after:content-['☰'] site:after:text-[1em]/none site:after:font-[400] site:group-open:after:content-['✕']"
    )
  );
  const menuLink = $derived(
    pick(
      'site:block site:m-2 site:text-inherit site:underline site:underline-offset-4 site:cursor-pointer',
      'site:flex site:items-center site:w-full site:m-0 site:min-h-12 site:p-0 site:border-0 site:bg-transparent site:text-inherit site:font-body site:font-[500] site:text-[1em]/[1.2] site:no-underline site:underline-offset-4 site:cursor-pointer site:hover:underline'
    )
  );
  const bar = $derived(
    'site:flex site:items-center ' +
      (kind === 'Footer'
        ? pick(
            'site:flex-col site:flex-wrap site:items-stretch site:gap-3 site:justify-between',
            'site:flex-wrap site:items-start site:justify-between site:gap-x-12 site:gap-y-5 site:slim:flex-col'
          )
        : kind === 'Call to action'
          ? pick(
              'site:flex-col site:flex-wrap site:items-stretch site:gap-3 site:justify-between',
              'site:flex-col site:flex-wrap site:justify-between site:text-center site:[--alignment:center]'
            )
          : 'site:justify-between site:gap-3 ' +
            (fresh && kind === 'Header' ? 'site:min-h-(--bar) site:flex-nowrap' : 'site:flex-wrap'))
  );
  const heading = $derived(
    !fresh
      ? strong
      : kind === 'Call to action'
        ? 'site:block site:mx-0 site:mt-0 site:mb-3 site:font-display site:font-title site:text-(length:--h2)/title site:tracking-title'
        : kind === 'Header'
          ? 'site:block site:m-0 site:font-display site:font-title site:text-[1.25em]/[1.25]'
          : kind === 'Footer'
            ? 'site:block site:mx-0 site:mt-0 site:mb-2 site:font-display site:font-title site:text-[1.25em]/[1.25]'
            : strong
  );
  const about = $derived(
    !fresh
      ? undefined
      : kind === 'Footer'
        ? 'site:max-w-[44ch] site:text-muted'
        : kind === 'Call to action'
          ? 'site:max-w-[56ch] site:text-muted'
          : undefined
  );
  const list = $derived(
    'site:flex site:flex-wrap site:items-center ' +
      (fresh && kind === 'Footer' ? 'site:gap-x-6 site:gap-y-0.5 site:ml-auto site:slim:ml-0' : 'site:gap-3')
  );
  /** A button group and the first design's call to action show their links as buttons. */
  const listed = $derived(
    kind === 'Button group' || kind === 'Call to action'
      ? press + (fresh ? ' site:inline-flex site:items-center site:hover:underline' : '')
      : flat
  );
  /** While editing, links are buttons, and the first design shows most of them that way. */
  const bare =
    'site:inline-block site:p-0 site:border-0 site:rounded-theme site:bg-transparent site:text-inherit site:no-underline site:cursor-pointer';
  const active = $derived(Math.min(step, Math.max(0, items.length - 1)));
  $effect(() => {
    if (kind !== 'Countdown' || !o.deadline) return;
    const timer = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(timer);
  });
</script>

{#snippet links(shape: string, edited = shape)}
  {#each page.links as link, i (i)}
    {#if href}<a class={shape} href={href(link.to)}>{link.label}</a>
    {:else}<button class={edited} onclick={() => (editLink ? editLink(i) : follow?.(link.to))}>{link.label}</button>{/if}
  {:else}{#if editLink}<button class={edited} onclick={() => editLink?.(-1)}>Add page link</button>{/if}{/each}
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
      class={[
        'site:block site:w-full site:object-cover site:rounded-theme',
        pick('site:aspect-[16/10] site:mb-2', 'site:aspect-[16/9] site:mt-6 site:mb-3.5 site:bg-[#000] site:overflow-hidden'),
        o.ratio === '9:16' && 'site:max-w-[400px] site:mx-auto',
        own({ 'aspect-ratio': o.ratio?.replace(':', '/') })
      ]}
      aria-label={block.heading}
      use:playback
    >
      <track kind="captions" label={items[0]?.label || 'Captions'} src={items[0]?.url || undefined} default />
    </video>{/key}
{/snippet}
{#snippet look()}{#if flips && kind === 'Header'}<LookSwitch {...flips} />{/if}{/snippet}
{#snippet media(id: string, alt: string, i: number)}
  {#if id}{#await picture(id)}<small>Loading…</small>{:then img}{#if gallery && !editLink}<a
          class="site:block site:text-inherit site:cursor-zoom-in"
          href={img.src}
          data-full={alt}
          aria-label={'Enlarge ' + (alt || img.alt || 'picture ' + (i + 1))}
        >
          {@render photo(img, alt)}
        </a>{:else}{@render photo(img, alt)}{/if}{:catch}<small>Image unavailable</small>{/await}
  {:else if fresh}<div class={shot}><Art n={i} label={alt} /></div>
  {:else}<img class={photoShape} src={art[i % 4]} {alt} />{/if}
{/snippet}
{#snippet photo(img: { src: string; alt: string; srcset?: string }, alt: string)}<img
        class={photoShape}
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
<div
  class={[
    'widget site:wrap-anywhere',
    pick('site:leading-[1.55]', 'site:leading-copy'),
    fresh &&
      (kind === 'FAQ' || kind === 'Accordion') &&
      'site:roomy:grid site:roomy:grid-cols-[minmax(0,1fr)_minmax(0,2fr)] site:roomy:grid-rows-[auto_1fr] site:roomy:gap-x-16',
    own({ '--focus': (o.focus ?? 50) + '%' })
  ]}
>
  {#if kind === 'HTML and CSS'}<iframe
      class="site:block site:w-full site:border-none"
      title={block.heading}
      sandbox=""
      srcdoc={staticDocument(block.text)}
      height={o.size ?? 180}
    ></iframe>
  {:else if kind === 'Animated drawing'}
    {@const { moving, still } = drawingSources(block.text)}
    <picture
      ><source media="(prefers-reduced-motion: reduce)" srcset={still} /><img
        class="site:block site:w-full site:h-auto site:rounded-theme"
        src={moving}
        alt={block.heading}
      /></picture
    >
  {:else if forms.includes(kind)}
    {#key kind + JSON.stringify(o)}<Form {block} publicView={!!href} />{/key}
  {:else if kind === 'Entry list'}
    <EntryList {block} {href} {follow} {fresh} {top} {title} {words} />
  {:else if feeds.includes(kind)}
    {#key kind + JSON.stringify(o)}<DataWidget {block} publicView={!!href} />{/key}
  {:else if nav.includes(kind)}
    <div
      class={bar}
      role={fresh && href
        ? kind === 'Header'
          ? 'banner'
          : kind === 'Footer'
            ? 'contentinfo'
            : undefined
        : undefined}
    >
      {#if kind !== 'Button group' && kind !== 'Menu'}<strong class={heading}>{block.heading}</strong>{/if}
      {#if block.text}<span class={about}>{block.text}</span>{/if}
      {#if fresh && kind === 'Call to action'}
        <Buttons {block} {page} {href} {follow} {editLink} />
      {:else}<nav class={list} aria-label={fresh && kind === 'Header' ? 'Main' : fresh && kind === 'Footer' ? 'Footer' : block.heading}>
        {#if fresh && !page.links.length && !editLink}{@render look()}{:else if kind === 'Header' || kind === 'Menu'}
          <div
            class={[
              phone ? 'site:hidden' : 'site:flex site:slim:hidden',
              'site:flex-wrap site:items-center',
              pick('site:gap-3', 'site:gap-x-6.5 site:gap-y-1')
            ]}
          >
            {@render links(flat, pick(bare, flat))}
          </div>
          {@render look()}
          <details class={menu}><summary class={menuButton}>Menu</summary>{@render links(menuLink, pick(press.replace('site:inline-block', 'site:block site:m-2'), menuLink))}</details>
        {:else}{@render links(listed, pick(press, listed))}{/if}
      </nav>{/if}
    </div>
  {:else if kind === 'Breadcrumbs'}
    <nav class={row + 'site:gap-3'} aria-label="Breadcrumbs">
      {#if href}<a
          class={flat}
          href={href(page.id).startsWith('/sites/')
            ? href(page.id).split('/').slice(0, 3).join('/') + '/'
            : '/'}
        >
          Home
        </a>{:else}Home{/if} / {page.name}
    </nav>
  {:else if kind === 'Logo' || kind === 'Author'}
    <div class={row + 'site:gap-3'}>
      {#if block.image && o.darkImage && fresh}
        <span class="site:contents site:dusk:hidden">{@render media(block.image, o.alt ?? '', 0)}</span>
        <span class="site:hidden site:dusk:contents">{@render media(o.darkImage, o.alt ?? '', 0)}</span>
      {:else if block.image}{@render media(block.image, o.alt ?? '', 0)}{/if}
      <div>
        <strong class={strong}>{block.heading}</strong>
        <div>{block.text}</div>
      </div>
    </div>
  {:else if kind === 'Badge' || kind === 'Icon'}<span class="site:inline-block site:px-4 site:py-[9px] site:rounded-theme site:bg-brand site:text-on-brand">{block.heading}</span>
  {:else if kind === 'Divider'}<hr />
  {:else if kind === 'Spacer'}<div class={own({ height: (o.size ?? 32) + 'px' })}></div>
  {:else if kind === 'Caption'}<small class={pick('', note) || undefined}>{block.heading}</small>
  {:else if kind === 'Rich text'}
    <h2 class={title}>{block.heading}</h2>
    {#each block.text.split('\n') as line, i (i)}
      {#if line.startsWith('## ')}<h3>{line.slice(3)}</h3>
      {:else}<div>
          {line.startsWith('- ') ? '• ' : ''}{#each line
            .replace(/^- /, '')
            .split('**') as part, k (k)}{#if k % 2}<strong class={strong.replace('site:block', 'site:inline')}>{part}</strong>{:else}{part}{/if}{/each}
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
    {#key !!editLink}<div
        class="float site:[&:popover-open]:fixed site:[&:popover-open]:inset-auto site:[&:popover-open]:right-[max(16px,env(safe-area-inset-right))] site:[&:popover-open]:bottom-[max(16px,env(safe-area-inset-bottom))] site:[&:popover-open]:m-0 site:[&:popover-open]:p-0 site:[&:popover-open]:border-0 site:[&:popover-open]:overflow-visible site:[&:popover-open]:bg-transparent site:[&:popover-open]:text-inherit site:[&_.actions]:m-0 site:[&:popover-open_.actions_:is(a,button)]:shadow-[0_6px_24px_#00000047] site:[&:popover-open_.outlined]:bg-paper site:[&:popover-open_.outlined]:text-ink"
        role="region"
        aria-label={block.heading}
        data-float
        use:visit={float}
      >
        <Buttons {block} {page} {href} {follow} {editLink} />
      </div>{/key}
  {:else if kind === 'Audio'}
    <h2 class={title}>{block.heading}</h2>
    {#if block.text}<p class={words}>{block.text}</p>{/if}
    {#if o.url}{#key o.url}<audio class="site:block site:w-full site:mt-5" controls preload="none" src={o.url} aria-label={block.heading}></audio>{/key}
    {:else if editLink}<p class={words}>Add an HTTPS audio address in Settings.</p>{/if}
  {:else if kind === 'YouTube' || kind === 'Vimeo' || kind === 'Map'}
    <h2 class={title}>{block.heading}</h2>
    <Player {block} editing={!!editLink} />
    {#if block.text}<p class={pick(words, 'site:mx-0 site:mt-3.5 site:mb-0 site:max-w-prose site:whitespace-pre-wrap site:text-muted')}>{block.text}</p>{/if}
  {:else if kind === 'Video'}
    <h2 class={title}>{block.heading}</h2>
    {#if o.url}
      {#if block.image}{#await picture(block.image)}<small>Loading…</small>{:then img}{@render film(
            cover(img)
          )}{:catch}{@render film()}{/await}
      {:else}{@render film()}{/if}{:else}<p class={words}>Add an HTTPS video address.</p>{/if}
    <p class={words}>{block.text}</p>
  {:else if kind === 'Countdown'}
    <h2 class={title}>{block.heading}</h2>
    {#if o.deadline}{@const seconds = Math.max(0, Math.ceil((Date.parse(o.deadline) - now) / 1000))}
      <strong class={strong}>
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
    {:else}<p class={words}>Choose an end date.</p>{/if}
  {:else if kind === 'Modal'}
    <button class={press} onclick={() => dialog?.showModal()}>{block.heading}</button>
    <dialog
      class="site:max-w-[min(88vw,480px)] site:p-7 site:border-none site:rounded-theme site:backdrop:bg-[#10132388]"
      bind:this={dialog}
      aria-label={block.heading}
    >
      <h2 class={title}>{block.heading}</h2>
      <p class={words}>{block.text}</p>
      <button class={press} onclick={() => dialog?.close()}>Close</button>
    </dialog>
  {:else if kind === 'Social links'}
    <nav class={row + 'site:gap-3'} aria-label="Social links">
      {#each items as item, i (i)}{#if item.url}<a class={flat} href={item.url} rel="noreferrer">
            {item.label}
          </a>{:else if editLink}<span>{item.label} · Add URL</span>{/if}{/each}
    </nav>
  {:else}
    {#if kind === 'Card' && block.image}{@render media(block.image, o.alt ?? '', 0)}{/if}
    <h2 class={title}>{block.heading}</h2>
    {#if block.text}<p class={words}>{block.text}</p>{/if}
    {#if kind === 'FAQ' || kind === 'Accordion'}
      <div class={fresh ? 'site:mt-8 site:roomy:mt-0 site:roomy:col-start-2 site:roomy:row-[1/span_2]' : undefined}>
        {#each items as item, i (i)}<details class={question}>
            <summary class={summary}>{item.label}</summary>
            <p class={pick(words, 'site:mx-0 site:mt-0 site:mb-5 site:max-w-prose site:whitespace-pre-wrap site:text-muted')}>{item.detail}</p>
          </details>{/each}
      </div>
    {:else if kind === 'Tabs'}
      <div class={row + pick('site:gap-3', 'site:gap-3 site:mt-8')}>
        {#each items as item, i (i)}<button class={tab} aria-pressed={active === i} onclick={() => (step = i)}>
            {item.label}
          </button>{/each}
      </div>
      <p class={words}>{items[active]?.detail ?? ''}</p>
    {:else if (fresh && kind === 'Carousel') || (kind === 'Testimonials' && o.slides)}
      {#if items.length}<Slides {block} {media} editing={!!editLink} quotes={kind === 'Testimonials'} />{/if}
    {:else if kind === 'Comparison table'}<CompareTable {block} />
    {:else if kind === 'Before and after'}<BeforeAfter {block} {media} />
    {:else if kind === 'Timeline'}
      <ol data-cards class="site:list-none site:m-0 site:mt-7 site:p-0">
        {#each items as item, i (i)}
          {@const [title, ...rest] = item.detail.split('\n')}
          <li
            class={[
              "site:relative site:pb-8 site:pl-8 site:border-l-2 site:last:border-transparent site:last:pb-0 site:before:content-[''] site:before:absolute site:before:-left-2 site:before:top-[5px] site:before:size-3.5 site:before:rounded-full site:before:bg-brand",
              pick('site:not-last:border-[var(--line,#80808055)]', 'site:not-last:border-line')
            ]}
          >
            <span class="site:font-[600]">{item.label}</span>
            {#if title}<strong class={pick('site:block site:mx-0 site:mt-1 site:mb-1.5 site:font-display site:text-[1.35em]/[1.12]', strong)}>{title}</strong>{/if}
            {#if rest.length}<p class="site:m-0 site:whitespace-pre-wrap site:text-[var(--muted,inherit)]">{rest.join('\n')}</p>{/if}
            {#if item.url}<a class={plain} href={item.url}>More about {title || item.label} →</a>{/if}
          </li>
        {/each}
      </ol>
    {:else if moving}
      {#key JSON.stringify(o) + !!editLink}<div class="marquee site:group site:flex site:items-center site:gap-4 site:min-h-12 site:mt-5" data-marquee use:visit={marquee}>
          <div class="site:flex-1 site:min-w-0 site:group-data-moving:overflow-hidden">
          <ul
            class="site:flex site:flex-wrap site:items-center site:gap-y-4 site:m-0 site:p-0 site:list-none site:group-data-moving:flex-nowrap site:group-data-moving:w-max site:group-data-moving:[animation:strip_var(--time)_linear_infinite] site:group-[:is([data-stopped],:hover,:focus-within)]:[animation-play-state:paused]"
            data-strip
          >
            {#each items as item, i (i)}<li class="site:flex-none site:pr-[clamp(28px,5cqw,72px)]">
                {#if item.image}{@render media(item.image, item.label, i)}{:else}<strong
                    class={['site:block site:m-0 site:font-display site:whitespace-nowrap', pick('site:text-[1.35em]/[1.12]', 'site:font-title site:text-[1.25em]/[1.25]')]}
                  >
                    {item.label}
                  </strong>{/if}
              </li>{/each}
          </ul>
          </div>
          <button
            class="site:flex-none site:grid site:place-items-center site:size-11 site:min-h-11 site:p-0 site:border site:border-current site:rounded-full site:bg-paper site:text-ink site:cursor-pointer site:[&[hidden]]:hidden"
            data-pause
            aria-label="Stop the strip"
            hidden
          >
            <svg aria-hidden="true" viewBox="0 0 24 24" width="20" height="20">
              <path class="site:group-data-stopped:hidden" d="M9 6v12M15 6v12" stroke="currentColor" stroke-width="2.4" stroke-linecap="round" />
              <path class="site:hidden site:group-data-stopped:block" d="M8 5v14l11-7z" fill="currentColor" />
            </svg>
          </button>
        </div>{/key}
    {:else if kind === 'Carousel' && items.length}
      {@const slide = items[active]}
      {@render media(slide.image, slide.label, active)}
      <div class={row + 'site:gap-3'}>
        <button
          class={press}
          aria-label="Previous slide"
          onclick={() => (step = (active + items.length - 1) % items.length)}
        >
          ←
        </button><span aria-live="polite">{slide.label} · {active + 1}/{items.length}</span><button
          class={press}
          aria-label="Next slide"
          onclick={() => (step = (active + 1) % items.length)}
        >
          →
        </button>
      </div>
      <p class={words}>{slide.detail}</p>
    {:else}
      {#key gallery + JSON.stringify(gallery ? items : 0)}<div class="site:contents" data-gallery={gallery ? '' : undefined} use:visit={gallery ? zoom : undefined}>
      <div data-cards class={cards}>
        {#each items as item, i (i)}
          <div class={[tile, kind === 'Pricing' && o.pick === i && 'site:relative site:outline-2 site:outline-brand']}>
            {#if kind === 'Pricing' && o.pick === i}<span class="site:self-start site:inline-block site:mb-3.5 site:px-3 site:py-1 site:rounded-[99px] site:bg-brand site:text-on-brand site:font-fine site:text-note site:font-[600]">{o.tag || 'Most popular'}</span>{/if}
            {#if kind === 'Gallery' || kind === 'Team' || item.image}{@render media(item.image, item.label, i)}{/if}
            {#if kind === 'Testimonials'}<blockquote class={pick('site:mx-0 site:mt-0 site:mb-[1em] site:italic', 'site:mx-0 site:mt-0 site:mb-5 site:font-display site:font-[500] site:text-[1.2em]/[1.45] site:text-fg')}>“{item.detail}”</blockquote>
              <b class={fresh ? 'site:mt-auto site:font-[500] site:text-fg' : undefined}>{item.label}</b>
            {:else}<strong class={name}>{item.label}</strong>
              {#if kind === 'Team'}
                {@const [role, ...intro] = item.detail.split('\n')}
                <div class="site:font-[600]">{role}</div>
                {#if intro.length}<p class={pick(words, 'site:m-0 site:whitespace-pre-wrap site:text-muted')}>{intro.join('\n')}</p>{/if}
              {:else if fresh && kind === 'Pricing'}
                {@const [price, ...points] = item.detail.split('\n').filter((l) => l.trim())}
                <div class="site:font-display site:font-title site:text-[2em]/[1.15] site:text-fg">{price ?? ''}</div>
                {#if points.length}<ul class="site:list-none site:mx-0 site:mt-4.5 site:mb-0 site:p-0 site:grid site:gap-2">
                    {#each points as point, k (k)}<li class="site:before:content-['✓'] site:before:font-[700] site:before:mr-2.5 site:before:text-fg">{point.replace(/^[-•]\s*/, '')}</li>{/each}
                  </ul>{/if}
              {:else}<div>{item.detail}</div>{/if}{/if}
            {#if item.url}<a class={fresh && tile
                  ? 'site:mt-auto site:pt-4.5 site:font-[600] site:text-fg site:underline site:underline-offset-4'
                  : plain} href={item.url}>{kind === 'Team' ? 'Meet' : kind === 'Pricing' && o.pick !== undefined ? 'Choose' : 'Explore'} {item.label} →</a>{/if}
          </div>
        {/each}
      </div>
      {#if gallery && !editLink}<Viewer label={block.heading} />{/if}
      </div>{/key}
    {/if}
  {/if}
</div>
