<script lang="ts">
  import { faceStyle } from './typography';
  import { own } from './own';
  import Widget from './Widget.svelte';
  import { legacy, nav, defaults, grows, type Theme } from './catalog';
  import Freeform from './Freeform.svelte';
  import { rows, balance, regions, type Cell } from './grid';
  import { basics, modern, band, joined, paint, versions } from './look';
  import LookSwitch from './LookSwitch.svelte';
  import { fontStack, textVariables, usualWeight } from './fontset';
  import Art from './Art.svelte';
  import Buttons from './Buttons.svelte';
  import type { Snippet } from 'svelte';
  import type { WebPage, Block } from './site';
  import { articles, picture } from './delivery';
  import { art } from './art';
  import { canvas, hasPart, isBox, styleClass } from './element';
  import { condition, entering, motion, type Audience } from './animate';
  import { getContext } from 'svelte';
  import { hidden, packKey, sectionFor, titleAt } from './themes';
  import type { OpenTheme } from './themed.svelte';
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
    append,
    freeform,
    island,
    drawn,
    dark
  }: {
    theme?: Theme;
    page: WebPage;
    index: number;
    active?: number;
    select?: (i: number) => void;
    update?: (i: number, b: Block, merge: boolean) => void;
    /** `path` is the address of an entry, for a content page. */
    follow?: (id: string, path?: string) => void;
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
    /** The editor's handles for a freeform row, by the number of its layout row. */
    freeform?: Snippet<[number]>;
    /** Widgets that run in the browser. The Astro engine puts each of them in place of its marker. */
    island?: (b: Block) => boolean;
    /** The sections that the website's theme drew. The compiler puts them in place of their markers. */
    drawn?: number[];
    /** In Studio, whether to show the dark version of a website that has both. */
    dark?: boolean;
  } = $props();
  let flipped = $state(false);
  /** In Studio, the theme of the website. */
  const opened = getContext<OpenTheme | undefined>(packKey);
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
  const titleIndex = $derived(titleAt(page.blocks));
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
  /** Whether the theme draws this element, and not Contentera. */
  function byTheme(i: number) {
    if (drawn) return drawn.includes(i);
    return fresh && !!opened?.pack && !!sectionFor(page.blocks[i], opened.pack.manifest);
  }
  /** Code and styles of the owner belong to the button or picture itself, unless a theme drew it. */
  const inner = (b: Block) => hasPart(b, page) && !byTheme(page.blocks.indexOf(b));
  const roots = $derived(layout.flatMap((e, i) => (e.siblings === page.grids ? [i] : [])));
  const bands = $derived(
    roots.map((r) => {
      const { grid, start, size } = layout[r];
      const found = band(grid, page.blocks.slice(start, start + size));
      // A theme that draws the whole row also decides about its edges and space.
      const alone = size > 0 && grid.spans.length === 1 && !grid.children && page.blocks.slice(start, start + size).every((_, k) => byTheme(start + k));
      return alone ? { ...found, tone: 'paper' as const, space: 'none' as const, full: true, ...grid.band } : found;
    })
  );
  /** A section menu needs addresses for the parts of the page and stays in view. */
  const guided = $derived(page.blocks.some((b) => b.kind === 'Section menu'));
  const hasNav = $derived(page.blocks.some((b) => nav.includes(b.kind)));
  /** Hero styles belong to the new design. Earlier websites keep one style. */
  const hero = (b: Block) => (fresh && b.kind === 'Hero' && !byTheme(page.blocks.indexOf(b)) ? (b.settings?.variant ?? 'split') : '');
  function surface(b: Block) {
    if (hero(b) === 'cover') return paint(t, { image: 'cover' });
    if (!fresh) return 'background:' + bg(b) + ';color:' + (theme && bg(b) === t.paper ? t.ink : ink(bg(b)));
    return b.settings?.override ? paint(t, { tone: 'custom', color: b.color }) : undefined;
  }
  /** What the owner chose for one element: colors, picture position, and sizes for each device */
  function sectionLook(b: Block) {
    const values: Record<string, string | undefined> = {
      '--focus': (b.settings?.focus ?? 50) + '%',
      '--fit': b.settings?.layout === 'Contain' ? 'contain' : 'cover'
    };
    for (const screen of ['Desktop', 'Tablet', 'Phone'] as const) {
      const r = b.responsive?.[screen];
      if (!r) continue;
      const set = (name: string, value?: string) => (values['--' + screen.toLowerCase() + '-' + name] = value);
      set('width', r.width ? r.width + '%' : undefined);
      set('padding', r.padding?.map((n) => n + 'px').join(' '));
      set('space', r.space !== undefined ? r.space + 'px' : undefined);
      set('align', r.align);
      set('size', r.size !== undefined ? r.size + 'px' : undefined);
      set('ink', r.ink);
    }
    return own(surface(b), values);
  }
  /** The class with the element's own styles. */
  function ownStyle(b: Block) {
    const name = styleClass(b);
    if (name) canvas.show?.(name, b.code!);
    return name;
  }
  /** Scripts look for this mark when the code belongs to what is inside the section. */
  const mark = (b: Block) => (b.code || b.events ? '' : undefined);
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
  /*
   * Classes. Those with `site:` are the website's own, see website.css. The others are the editor's,
   * and published pages do not carry them. Plain names such as `cell` are for scripts and tests.
   */
  const editing = $derived(!!select);
  const moving = $derived(live && page.blocks.some((b) => b.motions));
  const clean = $derived(editing && !advanced);
  /** The first design keeps its own look. */
  const choose = (first: string, redesigned: string) => (fresh ? redesigned : first);
  const root = $derived([
    'site:mx-auto site:my-0 site:wrap-anywhere site:[container:website/inline-size] site:[&_:focus-visible]:outline-3 site:[&_:focus-visible]:outline-brand site:[&_:focus-visible]:outline-offset-3',
    choose('site:rounded-[14px]', 'site:rounded-none site:font-body site:text-[calc(17px*var(--scale))]/[1.6]'),
    sideways
      ? 'site:max-w-[844px]'
      : device === 'Tablet'
        ? 'site:max-w-[720px]'
        : fresh
          ? 'site:max-w-none'
          : device === 'Phone'
            ? 'site:max-w-[390px]'
            : 'site:max-w-(--width)',
    /* Clipped, not scrollable: an element that slides in never widens the page. */
    editing ? 'site:overflow-visible' : fresh || moving ? 'site:overflow-clip' : 'site:overflow-hidden'
  ]);
  /** Published pages follow the visitor. In Studio the page shows one version at a time. */
  const both = $derived(versions(t).length > 1);
  const dusk = $derived(fresh && t.mode === 'dark' ? true : both && !href && (dark ?? flipped));
  const flips = $derived(both && t.mode === 'switch');
  const flip = $derived(href ? undefined : () => (flipped = !flipped));
  /** The owner's text styles */
  const styles = $derived(fresh ? textVariables(t) : undefined);
  /** The theme, as variables that website.css reads */
  const look = $derived(
    own(styles, {
      ...basics(t),
      '--body': fontStack(t.body ?? 'system-ui', true, t.fonts),
      '--weight': usualWeight(t.font, t.fonts),
      '--brand': 'var(--accent)',
      '--space': t.space + 'px',
      '--display': fontStack(t.font, fresh, t.fonts),
      '--scale': t.scale / 100,
      '--elevation': '0 ' + t.shadow / 2 + 'px ' + t.shadow + 'px #10182820',
      '--width': t.width + 'px',
      background: 'var(--paper)',
      color: 'var(--ink-base)',
      // A published page says this for the whole document.
      'color-scheme': fresh && t.mode && !href ? (dusk ? 'dark' : 'light') : undefined
    })
  );
  const face = $derived(theme ? 'site:font-display' : 'site:font-[Georgia]');
  const away =
    'site:[&:has(section[data-away]):not(:has(section:not([data-away])))]:hidden';
  const mast = $derived(
    'site:flex site:items-center site:gap-[9px] ' +
      choose(
        'site:py-[18px] site:px-[5%] site:font-[700] site:text-[21px]/[normal] ' + face,
        'site:flex-wrap site:max-w-[calc(var(--content)+2*var(--edge))] site:m-auto site:py-5 site:px-(--edge) site:font-display site:font-title site:text-[1.2em]/[1.2]'
      )
  );
  const mastLink =
    'site:p-0 site:border-0 site:bg-transparent site:font-body site:font-[500] site:text-[16px]/[44px] site:text-inherit site:no-underline site:cursor-pointer';
  function gridClass(nested: boolean) {
    return [
      'grid site:grid site:grid-cols-12',
      away,
      choose(
        'site:gap-(--gap)',
        'site:items-center site:gap-x-[max(var(--gap),var(--gutter))] site:gap-y-[max(var(--gap),28px)]'
      ),
      nested && 'site:w-full',
      editing && (nested ? 'mt-(--gap)' : !fresh && 'm-2.5')
    ];
  }
  function cellClass(cell: Cell, chosen: boolean, over: boolean) {
    const filled = !!cell.count || !!cell.children.length;
    /* A drawing on top of a card lines up with the drawings beside it, however long each card is. */
    const topped = fresh && cell.count > 1 && page.blocks[cell.start].kind === 'Animated drawing';
    return [
      'cell site:@container site:flex site:flex-col site:min-w-0',
      device === 'Tablet'
        ? 'site:col-[span_var(--mid)]'
        : device === 'Phone'
          ? 'site:col-[span_var(--narrow)]'
          : 'site:col-[span_var(--span)]',
      !editing && 'site:medium:col-[span_var(--mid)] site:narrow:col-[span_var(--narrow)]',
      topped && 'site:self-start',
      fresh ? 'site:gap-[max(var(--gap),20px)]' : editing ? 'site:gap-0' : 'site:gap-(--gap)',
      filled && 'filled',
      chosen && 'chosen',
      over && 'over',
      editing && 'relative has-[.active]:z-5',
      editing && !clean && 'p-1.25 outline-1 -outline-offset-1 outline-dashed outline-chart-2',
      clean && '[&:not(:hover):not(:focus-within)>.grip]:opacity-32',
      clean && !filled && 'min-h-13 justify-center',
      clean && dragging && !over && 'outline-1 -outline-offset-1 outline-dashed outline-accent',
      clean && dragging && over
        ? 'bg-selected outline-3 -outline-offset-1 outline-solid outline-accent'
        : over && 'bg-accent text-on-accent'
    ];
  }
  function slotClass(cell: Cell, chosen: boolean) {
    const filled = !!cell.count || !!cell.children.length;
    return [
      'slot max-w-full self-start p-1.25 text-center text-[11px] wrap-anywhere whitespace-normal',
      chosen ? 'bg-accent text-on-accent' : 'bg-selected text-link',
      clean && !filled ? 'min-h-12 w-full border border-dashed border-chart-2' : 'border-0',
      clean && filled && 'absolute z-2 opacity-0',
      clean &&
        filled &&
        (cell.children.length ? 'pointer-events-auto hover:opacity-100' : 'pointer-events-none'),
      clean && filled && !dragging && 'focus-visible:pointer-events-auto focus-visible:opacity-100'
    ];
  }
  /** What the owner chose for a widget on each screen. Studio shows one screen, visitors get their own. */
  const styled = $derived(
    'site:box-border site:w-(--measure,100%) site:mt-(--pad,0) ' +
      (device === 'Tablet'
        ? 'site:[--inner:var(--tablet-padding)] site:[--measure:var(--tablet-width)] site:[--sz:var(--tablet-size)] site:[--pad:var(--tablet-space)] site:[--ink:var(--tablet-ink)]'
        : device === 'Phone'
          ? 'site:[--inner:var(--phone-padding)] site:[--measure:var(--phone-width)] site:[--sz:var(--phone-size)] site:[--pad:var(--phone-space)] site:[--ink:var(--phone-ink)]'
          : 'site:[--inner:var(--desktop-padding)] site:[--measure:var(--desktop-width)] site:[--sz:var(--desktop-size)] site:[--pad:var(--desktop-space)] site:[--ink:var(--desktop-ink)]') +
      (editing || device
        ? ''
        : ' site:compact:[--inner:var(--tablet-padding)] site:compact:[--measure:var(--tablet-width)] site:compact:[--sz:var(--tablet-size)] site:compact:[--pad:var(--tablet-space)] site:compact:[--alignment:var(--tablet-align)] site:compact:[--ink:var(--tablet-ink)] site:phone:[--inner:var(--phone-padding)] site:phone:[--measure:var(--phone-width)] site:phone:[--sz:var(--phone-size)] site:phone:[--pad:var(--phone-space)] site:phone:[--alignment:var(--phone-align)] site:phone:[--ink:var(--phone-ink)]')
  );
  const aligned = $derived(
    device === 'Tablet'
      ? 'site:[--alignment:var(--tablet-align)]'
      : device === 'Phone'
        ? 'site:[--alignment:var(--phone-align)]'
        : 'site:[--alignment:var(--desktop-align)]'
  );
  function heroClass(b: Block) {
    if (!fresh) return 'site:grid site:grid-cols-[48%_52%] site:narrow:flex site:narrow:flex-col-reverse';
    const kind = hero(b);
    const gap = 'site:gap-[clamp(24px,4cqw,64px)] ';
    if (kind === 'center') return gap + 'site:flex site:flex-col site:items-stretch';
    const stack = 'site:grid site:items-center site:narrow:flex site:narrow:items-stretch ';
    if (kind === 'cover')
      return (
        gap +
        stack +
        'site:grid-cols-1 site:narrow:flex-col site:narrow:justify-center site:min-h-(--poster) site:overflow-hidden site:bg-[#000]!'
      );
    return (
      gap +
      stack +
      (kind === 'reverse' ? 'site:grid-cols-2 site:narrow:flex-col-reverse' : 'site:grid-cols-2 site:narrow:flex-col')
    );
  }
  function sectionClass(b: Block, i: number) {
    const kind = hero(b);
    const tinted = fresh && !!b.settings?.override;
    return [
      'site:relative',
      b.kind === 'Hero' && !byTheme(i) ? 'hero ' + heroClass(b) : 'site:block',
      'site:data-away:hidden',
      theme && !fresh && 'site:rounded-theme site:shadow-theme',
      tinted && 'tinted site:rounded-theme site:overflow-hidden',
      b.responsive && styled,
      kind === 'cover' && 'poster',
      kind === 'center' ? 'site:[--alignment:center]' : b.responsive && aligned,
      guided && 'site:scroll-mt-[76px]',
      /* A banner that is over, closed or meant for another screen leaves no gap. */
      !editing &&
        b.kind === 'Flash banner' &&
        'site:has-[.promo:is([hidden],[data-closed])]:hidden site:phone:has-[.promo.no-phone]:hidden site:tablet:has-[.promo.no-tablet]:hidden site:desktop:has-[.promo.no-desktop]:hidden',
      editing &&
        'group/part hover:outline-2 hover:-outline-offset-2 hover:outline-solid hover:outline-accent',
      editing && !clean && 'pt-6',
      active === i && 'active z-5 outline-3 -outline-offset-3 outline-solid outline-accent',
      (over === 'b' + i || over === 'afterb' + i) &&
        "after:pointer-events-none after:absolute after:left-[40%] after:z-4 after:rounded-[6px] after:bg-accent after:px-2 after:py-1 after:font-[system-ui] after:text-[12px]/[normal] after:font-normal after:text-on-accent after:content-['Insert_here']",
      over === 'b' + i && 'before-drop shadow-[inset_0_5px_var(--color-accent)] after:top-0',
      over === 'afterb' + i && 'after-drop shadow-[inset_0_-5px_var(--color-accent)] after:bottom-0'
    ];
  }
  function insideClass(b: Block) {
    const kind = hero(b);
    const compact = b.kind === 'Image';
    const padding = compact
      ? 'site:p-(--inner,0)'
      : theme && !fresh
        ? 'site:p-[var(--inner,min(var(--space),10%))]'
        : !fresh
          ? (b.kind === 'Hero' ? 'site:p-[var(--inner,15%_10%)]' : 'site:p-[var(--inner,5%)]') +
            ' site:narrow:p-[var(--inner,30px_22px)]'
          : b.settings?.override
            ? 'site:p-[var(--inner,clamp(22px,5cqw,44px))]'
            : kind === 'cover'
              ? 'site:p-[var(--inner,var(--section-lg)_var(--edge))] site:narrow:p-[var(--inner,64px_var(--edge))]'
              : 'site:p-(--inner,0)';
    return [
      'inside site:min-w-0',
      padding,
      theme && !fresh && 'site:text-[calc(16px*var(--scale))]',
      kind === 'reverse' && 'site:order-2',
      kind === 'cover' &&
        'site:relative site:z-1 site:w-full site:max-w-[calc(var(--content)+2*var(--edge))] site:mx-auto',
      kind === 'center'
        ? 'site:text-center'
        : b.responsive && 'site:[text-align:var(--alignment,inherit)]',
      b.responsive && 'site:text-(--ink,inherit)'
    ];
  }
  function headingClass(b: Block) {
    const big = b.kind === 'Hero';
    return [
      'heading site:mx-0',
      fresh
        ? 'site:mt-0 site:text-balance ' +
          (big
            ? 'site:font-headline site:font-hero site:tracking-hero'
            : 'site:font-display site:font-title site:tracking-title')
        : 'site:mt-2 site:mb-3.5 site:font-[400] site:tracking-[-0.04em] site:text-inherit ' + face,
      fresh
        ? big
          ? 'site:mb-4.5 site:text-[length:var(--sz,var(--h1))]/hero'
          : 'site:mb-3.5 site:text-[length:var(--sz,var(--h2))]/title'
        : big
          ? 'site:text-[length:var(--sz,clamp(34px,5.8cqw,78px))]/[1.08]'
          : 'site:text-[length:var(--sz,calc(clamp(25px,4cqw,52px)*var(--scale)))]/[1.08]',
      editing && 'hover:outline-1 hover:outline-dashed hover:outline-accent'
    ];
  }
  function copyClass(b: Block) {
    const kind = hero(b);
    return [
      'copy site:whitespace-pre-line',
      fresh
        ? 'site:my-0 ' +
          (kind ? 'site:text-[1.18em] ' : 'site:text-[length:var(--copy,1.06em)] ') +
          (kind === 'center'
            ? 'site:mx-auto site:max-w-[56ch]'
            : (b.responsive ? 'site:mx-(--center,0) ' : 'site:mx-0 ') +
              (kind ? 'site:max-w-[44ch]' : 'site:max-w-prose')) +
          (b.responsive ? ' site:text-(--ink,var(--muted))' : ' site:text-muted')
        : 'site:mx-0 site:mt-2.5 site:mb-4.5 ' +
          (theme ? 'site:text-[calc(16px*var(--scale))]' : 'site:text-[clamp(14px,1.65cqw,18px)]'),
      editing &&
        "empty:before:opacity-65 empty:before:content-['Add_text…'] hover:outline-1 hover:outline-dashed hover:outline-accent"
    ];
  }
  function coverClass(b: Block) {
    const kind = hero(b);
    const image = 'cover site:w-full site:[object-fit:var(--fit)] site:object-[center_var(--focus)] ';
    if (!fresh) return image + 'site:h-full site:min-h-[35cqw] site:narrow:h-[185px]';
    if (kind === 'cover') return image + 'site:absolute site:inset-0 site:h-full site:min-h-0 site:overflow-hidden';
    return (
      image +
      'site:h-auto site:min-h-0 site:rounded-theme site:overflow-hidden ' +
      (!kind
        ? 'site:aspect-[3/2]'
        : kind === 'center'
          ? 'site:aspect-[21/9] site:narrow:aspect-[4/3]'
          : sideways
            ? 'site:aspect-[16/9] site:max-h-60'
            : 'site:aspect-[4/3] site:short:aspect-[16/9] site:short:max-h-[62svh]')
    );
  }
  /** Formatted text of an entry. The website's own rules reset the space around its parts. */
  const prose =
    'prose site:whitespace-normal! site:[&>*]:my-0 site:[&>*+*]:mt-[1em] site:[&>h2]:mt-[1.6em]! site:[&>h3]:mt-[1.4em]! site:[&_:is(h2,h3)]:font-display site:[&_:is(h2,h3)]:font-title site:[&_:is(h2,h3)]:leading-[1.25] site:[&_h2]:text-[1.5em] site:[&_h3]:text-[1.2em] site:[&_:is(ul,ol)]:pl-[1.4em] site:[&_ul]:list-disc site:[&_ol]:list-decimal site:[&_li+li]:mt-[0.4em] site:[&_a]:text-inherit site:[&_a]:underline site:[&_a]:underline-offset-4 site:[&_figure]:mx-0 site:[&_img]:block site:[&_img]:max-w-full site:[&_img]:h-auto site:[&_img]:rounded-theme site:[&_figcaption]:mt-2 site:[&_figcaption]:text-[0.85em] site:[&_blockquote]:mx-0 site:[&_blockquote]:pl-[1em] site:[&_blockquote]:border-0 site:[&_blockquote]:border-l-3 site:[&_blockquote]:border-solid site:[&_blockquote]:border-brand site:[&_pre]:overflow-x-auto site:[&_pre]:p-4 site:[&_pre]:rounded-theme site:[&_pre]:bg-[#80808022] site:[&_code]:text-[0.9em] site:[&_table]:block site:[&_table]:overflow-x-auto site:[&_table]:border-collapse site:[&_:is(td,th)]:px-3 site:[&_:is(td,th)]:py-2 site:[&_:is(td,th)]:text-left site:[&_:is(td,th)]:border-b site:[&_:is(td,th)]:border-[#80808055]';
  const cta = $derived(
    'cta site:inline-block site:px-4 site:py-[11px] site:border site:border-[#ffffff85] site:text-[length:var(--sz,14px)] site:no-underline site:whitespace-normal ' +
      (theme && !fresh
        ? 'site:rounded-theme site:bg-brand site:text-on-brand'
        : 'site:rounded-[26px] site:bg-[#183c33] site:text-[#fff]')
  );
  const stories = $derived(
    'stories site:grid site:narrow:grid-cols-1 ' +
      choose(
        'site:grid-cols-3 site:gap-3',
        'site:grid-cols-[repeat(auto-fit,minmax(min(100%,var(--card-min)),1fr))] site:gap-(--card-gap) site:mt-7'
      )
  );
  const storyTitle = $derived(
    'site:block ' +
      choose(
        'site:mt-2 site:font-[400] site:text-[clamp(18px,2.5cqw,32px)]/[normal] ' + face,
        'site:mt-4 site:font-sub site:font-subtitle site:text-[length:var(--subheading-size,1.3em)]/[var(--subheading-line,1.2)] site:tracking-subtitle'
      )
  );
  const spaces: Record<string, string> = {
    none: 'site:[--band:0px]',
    small: 'site:[--band:var(--section-sm)]',
    medium: 'site:[--band:var(--section)]',
    large: 'site:[--band:var(--section-lg)]'
  };
  /** Banners and menus that stay in view do so outside the page's main part, or for all of it. */
  function bandClass(n: number) {
    const style = bands[n];
    const joins = joined(bands[n - 1], style);
    const outer = n < area.lead || n >= area.tail;
    return [
      'band site:relative site:pb-(--band)',
      spaces[style.space ?? 'medium'],
      away,
      !joins && 'site:pt-(--band)',
      style.full && 'full',
      style.tall && 'site:grid site:items-center site:min-h-[min(86vh,900px)]',
      style.image && 'site:bg-[#000]!',
      !editing &&
        'site:has-[.parts]:sticky site:has-[.parts]:top-0 site:has-[.parts]:z-5 site:has-[.parts]:border-b site:has-[.parts]:border-line',
      !editing &&
        outer &&
        (guided
          ? 'site:has-[.promo.stick]:static'
          : 'site:has-[.promo.stick]:sticky site:has-[.promo.stick]:top-0 site:has-[.promo.stick]:z-6')
    ];
  }
  function bg(b: Block) {
    return theme && !b.settings?.override && b.color === '#ffffff' ? t.paper : b.color;
  }
</script>

{#snippet link(j: number, b?: Block)}
  {@const look = [cta, b && hasPart(b, page) && ownStyle(b)]}
  {@const part = b && mark(b)}
  {@const l = page.links[j]}
  {#if l}
    {#if href}<a class={look} data-part={part} href={href(l.to)}>{l.label} →</a>
    {:else}<button
        disabled={!follow && !editLink}
        class={look}
        onclick={() => (editLink ? editLink(j) : follow?.(l.to))}
      >
        {l.label} →
      </button>{/if}
  {/if}
{/snippet}
<div
  class={['site', ...root, look]}
  class:themed={!!theme && !fresh}
  class:fresh
  class:dusk
  class:follows={both && !!href}
  class:outlines={fresh && t.buttons?.style === 'outlined'}
  class:own-width={!grows(t)}
  class:typed={!!styles}
  class:sideways
  class:guided
  class:moving
  class:phone={device === 'Phone'}
  class:tablet={device === 'Tablet'}
  class:simulated={!!device}
  class:editing
  class:clean
  class:dragging
>
  {#if !fragment && !page.blocks.some((b) => b.kind === 'Header')}<div class={mast}>
      <span class={'site:size-4.5 site:rounded-full ' + choose('site:bg-[#d96e44]', 'site:bg-accent')}></span>{page.name}
      {#if fresh && !hasNav && page.links.length}<nav class="site:flex site:flex-wrap site:gap-x-5.5 site:gap-y-1 site:ml-auto" aria-label="Pages">
          {#each page.links as l, j (j)}{#if href}<a class={mastLink} href={href(l.to)}>{l.label}</a>{:else}<button
                class={mastLink}
                onclick={() => (editLink ? editLink(j) : follow?.(l.to))}
              >
                {l.label}
              </button>{/if}{/each}
        </nav>{/if}
      {#if flips}<LookSwitch {flip} dark={dusk} last={hasNav || !page.links.length} />{/if}
    </div>{/if}
  {#snippet element(cell: Cell, i: number)}
    {@const b = page.blocks[i]}
    <section
      data-node={b.nodeId} data-agent-widget={select?(b.nodeId??'legacy-'+i):undefined}
      data-motion={live && b.motions ? JSON.stringify(b.motions) : undefined}
      data-show={live && b.show ? JSON.stringify(b.show) : undefined}
      data-enter={live && waiting(b) ? '' : undefined}
      use:perform={b}
      data-events={href && b.events ? JSON.stringify(b.events) : undefined}
      id={href && (fresh || guided) ? b.nodeId : undefined}
      class={[sectionClass(b, i), sectionLook(b), !inner(b) && ownStyle(b)]}
      use:zone={{ cell, at: i, key: 'b' + i }}
    >
      {#if active === i && toolbar}{@render toolbar()}{/if}
      <div class={insideClass(b)}>
        {#if select}<button
            class={[
              'selector absolute top-0 left-0 z-1 cursor-grab rounded-[0_0_7px] border-0 bg-accent px-2.25 py-1 text-[11px] text-on-accent hover:bg-accent-active',
              clean && 'max-w-full overflow-hidden whitespace-nowrap',
              clean &&
                active !== i &&
                'opacity-0 group-focus-within/part:opacity-100 group-hover/part:opacity-100',
              clean && dragging && 'pointer-events-none'
            ]}
            draggable="true"
            ondragstart={(e) => start?.(e, i)}
            onclick={() => select?.(i)}
          >
            {b.kind === 'Theme section' ? (opened?.pack && sectionFor(b, opened.pack.manifest)?.def.label) || b.own?.name : b.kind} · {i + 1}
          </button>{/if}
        {#if byTheme(i)}
          <div class={drawn && 'theme'} role={href && b.kind === 'Header' ? 'banner' : href && b.kind === 'Footer' ? 'contentinfo' : undefined}>
            {#if drawn}<contentera-theme data-n={i}></contentera-theme>
            {:else if opened?.pack}<opened.Part theme={opened} {page} {i} visit={!select} {follow} look={t} dark={dusk} {flip} />{/if}
          </div>
        {:else if b.kind === 'Theme section'}
          {#if !href}<div class="rounded-lg border border-dashed border-current p-6 text-center text-sm">
              <b class="block text-body">{b.heading}</b>
              {opened?.pack && !hidden(opened.site, b, opened.pack.manifest) ? 'This section is not ready yet.' : opened?.busy ? 'Loading the theme…' : 'Only another theme can draw this section. Visitors do not see it.'}
            </div>{/if}
        {:else if island?.(b)}
          <contentera-island data-n={i}></contentera-island>
        {:else if b.kind === 'Code'}
          {#if href}{#if isBox(b)}<contentera-box data-n={i}></contentera-box>{/if}
          {:else}<div class="rounded-lg border border-dashed border-current p-6 text-center text-sm">
              <b class="block text-body">{b.heading}</b>
              {!b.code?.html && !b.code?.js
                ? 'Add HTML or JavaScript in the Code tab.'
                : b.code.off
                  ? 'You turned this code off.'
                  : 'Code does not run while you edit. Try it on the test page.'}
            </div>{/if}
        {:else if !legacy.includes(b.kind)}
          <Widget block={b} {page} {href} {follow} {editLink} phone={device === 'Phone'} {fresh} top={i === titleIndex} flips={flips && { flip, dark: dusk }} />
          {#if fresh && b.kind === 'Card'}<Buttons block={b} {page} {href} {follow} {editLink} />{/if}
        {:else if b.kind === 'Button' && fresh && (b.buttons?.length || b.action !== undefined)}
          <Buttons block={b} {page} {href} {follow} {editLink} own={hasPart(b, page) ? ownStyle(b) : undefined} part={hasPart(b, page) ? mark(b) : undefined} />
        {:else if b.kind === 'Button'}
          {#if b.action !== undefined}{@render link(b.action, b)}{:else if select}<button
              class={[cta, ownStyle(b)]}
              onclick={() => select?.(i)}
            >
              Choose an action
            </button>{/if}
        {:else if b.kind !== 'Image'}
          {#if update && !b.fields?.heading}
            <div
              role="textbox"
              aria-label={'Heading ' + (i + 1)}
              tabindex="0"
              class={[headingClass(b), own(faceStyle(b.typography?.heading, t.fonts))]}
              contenteditable="plaintext-only"
              onfocus={() => select?.(i)}
              use:edit={{ i, key: 'heading', value: b.heading }}
            ></div>
          {:else if b.heading || !b.fields?.heading}
            <svelte:element
              this={i === titleIndex ? 'h1' : 'h2'}
              class={[headingClass(b), own(faceStyle(b.typography?.heading, t.fonts))]}
            >
              {#if b.typography?.heading?.href}<a
                  class="site:text-inherit"
                  href={b.typography.heading.href}
                >
                  {b.heading}
                </a>{:else}{b.heading}{/if}
            </svelte:element>
          {/if}
          {#if b.html}
            <!-- eslint-disable-next-line svelte/no-at-html-tags -- richHtml wrote it from a short list of tags. -->
            <div class={[copyClass(b), prose, own(faceStyle(b.typography?.text, t.fonts))]}>{@html b.html}</div>
          {:else if update && !b.fields?.text}
            {#if b.kind !== 'Heading'}<div
                role="textbox"
                aria-label={'Description ' + (i + 1)}
                tabindex="0"
                class={[copyClass(b), own(faceStyle(b.typography?.text, t.fonts))]}
                contenteditable="plaintext-only"
                onfocus={() => select?.(i)}
                use:edit={{ i, key: 'text', value: b.text }}
              ></div>{/if}
          {:else}
            {#if b.text && b.kind !== 'Heading'}<p class={[copyClass(b), own(faceStyle(b.typography?.text, t.fonts))]}>
                {#if b.typography?.text?.href}<a class="site:text-inherit" href={b.typography.text.href}>
                    {b.text}
                  </a>{:else}{b.text}{/if}
              </p>{/if}
          {/if}
        {/if}{#if b.kind === 'Articles'}
          {#await articles()}<small>Loading stories…</small>
          {:then items}
            <div class={stories}>
              {#each items as a, k (k)}<article>
                  {#if fresh}<div class="site:aspect-[3/2] site:rounded-theme site:overflow-hidden"><Art n={k + 1} /></div>{:else}<img
                      class="site:w-full site:h-[14cqw] site:object-cover site:rounded-[9px] site:narrow:h-40"
                      loading="lazy"
                      decoding="async"
                      src={art[(k + 1) % 4]}
                      alt=""
                    />{/if}<strong class={storyTitle}>
                    {a.title}
                  </strong>
                  <p class={fresh ? 'site:mx-0 site:mt-1.5 site:mb-0 site:text-muted' : undefined}>{a.summary}</p>
                </article>{:else}<p>No public articles yet.</p>{/each}
            </div>
          {:catch}<p>
              {select
                ? 'No public feed. Allow public reads of title and summary on articles to show stories.'
                : 'Stories are unavailable.'}
            </p>{/await}
        {/if}
        {#if fresh && ['Hero', 'Newsletter', 'Text'].includes(b.kind) && !byTheme(i)}<Buttons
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
      {#if (b.kind === 'Hero' || b.kind === 'Image') && !b.bare && !byTheme(i)}
        {#if b.image}
          {#await picture(b.image)}<span>Loading image…</span>{:then img}<img
              class={[coverClass(b), b.kind === 'Image' && ownStyle(b)]}
              data-part={b.kind === 'Image' ? mark(b) : undefined}
              src={img.src}
              srcset={img.srcset}
              sizes={img.srcset && (b.kind === 'Hero' && !['center', 'cover'].includes(hero(b))
                ? '(max-width:700px) 100vw, 50vw'
                : '100vw')}
              loading={img.srcset && i !== firstPicture ? 'lazy' : undefined}
              fetchpriority={img.srcset && i === firstPicture ? 'high' : undefined}
              alt={b.settings?.alt || img.alt}
            />{:catch}<span>{select ? 'Image unavailable to public visitors.' : ''}</span>{/await}
        {:else if fresh}<div class={[coverClass(b), b.kind === 'Image' && ownStyle(b)]} data-part={b.kind === 'Image' ? mark(b) : undefined}><Art n={index + i} label={b.settings?.alt} /></div>
        {:else}<img class={[coverClass(b), b.kind === 'Image' && ownStyle(b)]} data-part={b.kind === 'Image' ? mark(b) : undefined} src={art[index % 4]} alt={b.settings?.alt ?? ''} />{/if}
        {#if hero(b) === 'cover'}<div class={['site:absolute site:inset-0 site:bg-[#000]', own({ opacity: (b.settings?.shade ?? 55) / 100 })]}></div>{/if}
      {/if}
    </section>
  {/snippet}
  {#snippet draw(r: number)}{@const group = layout[r].group}{@const widths =
      resizing?.r === r ? resizing.widths : (columns(r) ?? layout[r].grid.spans)}
    <div class={[gridClass(layout[r].siblings !== page.grids), own({ '--gap': layout[r].grid.gap + 'px' })]}>
      {#each group as cell, c (c)}
        {@const key = r + '-' + c}
        <div
          class={[
            cellClass(cell, key === target, over === key),
            own({
              '--span': widths[c],
              '--mid':
                device === 'Tablet' && resizing?.r === r
                  ? widths[c]
                  : (layout[r].grid.Tablet?.[c] ?? (group.length === 1 ? 12 : 6)),
              '--narrow':
                device === 'Phone' && resizing?.r === r ? widths[c] : (layout[r].grid.Phone?.[c] ?? 12)
            })
          ]}
          use:zone={{ cell, key }}
        >
          {#if pick && !layout[r].grid.free}<button class={slotClass(cell, key === target)} onclick={() => pick?.(cell)}>
              Grid {r + 1} · Cell {c + 1} · {widths[c]}/12 {cell.count || cell.children.length
                ? ''
                : '+ Add widget'}
            </button>{/if}
          {#if adjust && columns(r) && widths[c] !== 12 && c < group.length - 1}
            <button
              class={[
                'grip absolute right-[calc(var(--gap)/-2-8px)] z-3 w-4 cursor-col-resize touch-none rounded-[6px] border-0 bg-accent px-0 py-1 text-on-accent hover:bg-accent-active hover:shadow-[0_0_0_3px_var(--color-selected)] focus-visible:bg-accent-active focus-visible:shadow-[0_0_0_3px_var(--color-selected)]',
                clean && !cell.count && !cell.children.length ? 'top-3' : 'top-10.5'
              ]}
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
          {#each { length: layout[r].grid.free ? 0 : cell.count }, k (k)}
            {@const i = cell.start + k}
            {#if select}<div
                class={[
                  'line',
                  k ? 'h-(--gap)' : 'h-1.25',
                  over === 'b' + i && 'over bg-accent text-on-accent'
                ]}
                use:zone={{ cell, at: i, key: 'b' + i }}
              ></div>{/if}
            {@render element(cell, i)}
          {/each}
          {#if layout[r].grid.free}<Freeform
              free={layout[r].grid.free}
              gap={layout[r].grid.gap}
              {editing}
              blocks={page.blocks.slice(cell.start, cell.start + cell.count)}
            >
              {#snippet part(k)}{@render element(cell, cell.start + k)}{/snippet}
              {#snippet tools()}{@render freeform?.(r)}{/snippet}
            </Freeform>{/if}
          {#if select && !clean && !layout[r].grid.free}<div
              class={[
                'end p-1.25 text-center text-[11px]',
                over === key ? 'over bg-accent text-on-accent' : 'bg-selected text-link'
              ]}
            >
              Drop here
            </div>{/if}
          {#each cell.children as child (child)}{@render draw(child)}{/each}
        </div>{/each}
    </div>{/snippet}
  {#snippet strip(r: number)}
    {@const n = roots.indexOf(r)}
    {@const style = bands[n]}
    <div
      class={[bandClass(n), own(paint(t, style))]}
    >
      {#if style.image}{#await picture(style.image) then img}<img
            class="site:absolute site:inset-0 site:w-full site:h-full site:object-cover"
            src={img.src}
            srcset={img.srcset}
            sizes={img.srcset && '100vw'}
            loading={img.srcset && n > 1 ? 'lazy' : undefined}
            alt=""
          />{:catch}<span></span>{/await}
        <div class={['site:absolute site:inset-0 site:bg-[#000]', own({ opacity: (style.shade ?? 55) / 100 })]}></div>{/if}
      <div
        class={[
          'wrap site:relative site:w-full site:text-body',
          !style.full && 'site:max-w-[calc(var(--content)+2*var(--edge))] site:mx-auto site:px-(--edge)'
        ]}
      >
        {@render draw(r)}
      </div>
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
  {#each page.links as l, j (l.to + j)}{#if !fresh && !hasNav && !owned.includes(j) && j > 0 && !(j === 1 && page.blocks.findIndex((part) => part.kind === 'Newsletter') > 0)}<div class="site:inline-block site:p-3">
        {@render link(j)}
      </div>{/if}{/each}
</div>
