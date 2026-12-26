<script lang="ts">
  import { beforeNavigate } from '$app/navigation';
  import { setContext, tick, untrack, type Snippet } from 'svelte';
  import { api, describeError, type Item } from '../api';
  import { library } from '../studio/media';
  import { imageSource } from '../studio/content';
  import Icon from '../components/Icon.svelte';
  import type { IconName } from '../components/icons.ts';
  import Dialog from '../components/kit/Dialog.svelte';
  import Environments from './Environments.svelte';
  import Engine from './Engine.svelte';
  import ContentPages from './ContentPages.svelte';
  import ContentInfo from './ContentInfo.svelte';
  import PartSource from './PartSource.svelte';
  import { baseOf, fieldsFor, survey, type Fields } from './entries';
  import { Shelf } from './stock.svelte.ts';
  import Publish from './Publish.svelte';
  import Connections from './Connections.svelte';
  let environment = $state(false),
    publishing = $state(false),
    badge = $state({ text: '', tone: '' });
  import Checks from './Checks.svelte';
  import MotionPanel from './MotionPanel.svelte';
  import MotionPicker from './MotionPicker.svelte';
  import AddContent from './AddContent.svelte';
  import VisitorTester from './VisitorTester.svelte';
  import { play, type Audience } from './animate';
  import type { Motion } from './motion';
  // The visitor that Test flow pretends to be.
  let audience = $state.raw<Audience>({});
  let replays = $state(0);
  import Templates from './Templates.svelte';
  import { insertSection, templatePage, type PageTemplate, type Section } from './templates';
  import ThemeToggle from '../components/kit/ThemeToggle.svelte';
  let boardAI = $state(false);
  function arrange() {
    change((s) => {
      const rows = Math.max(2, Math.ceil(Math.sqrt(s.pages.length - 1)));
      s.pages.forEach((p, i) => {
        p.x = i ? 410 * (1 + Math.floor((i - 1) / rows)) : 0;
        p.y = i
          ? Math.min(rows, s.pages.length - 1) > 1
            ? ((i - 1) % rows) * 290
            : 0
          : Math.max(0, Math.min(rows, s.pages.length - 1) - 1) * 145;
      });
    });
  }
  function toggleLink(i: number) {
    const other = site.pages[i];
    const existing = page.links.filter((l) => l.to === other.id);
    if (
      existing.length &&
      !window.confirm('Remove all links to ' + other.name + ' and detach their buttons?')
    )
      return;
    change((s) => {
      const p = s.pages[index];
      if (!existing.length) p.links.push({ to: other.id, label: other.name });
      else for (let j = p.links.length - 1; j >= 0; j--) if (p.links[j].to === other.id) unlink(p, j);
    });
  }
  import Board from './Board.svelte';
  import {
    regions,
    rows,
    nest,
    cells,
    locate,
    place,
    move as reposition,
    rearrange,
    freeRow,
    remove,
    row,
    resize,
    shiftRow,
    valid,
    type Cell
  } from './grid';
  import { reading, shape, store as places, unit, type Rect } from './free';
  import { measure, pixels, type Session } from './arrange';
  import FreeTools, { type Arrangement } from './FreeTools.svelte';
  import FreeHandles from './FreeHandles.svelte';
  import FreeControls from './FreeControls.svelte';
  import Library from './Library.svelte';
  import Handles from './Handles.svelte';
  import DesignControls from './DesignControls.svelte';
  import ThemePanel from './ThemePanel.svelte';
  import ThemeChoice from './ThemeChoice.svelte';
  import ThemeFields from './ThemeFields.svelte';
  import WithTheme from './WithTheme.svelte';
  import { OpenTheme } from './themed.svelte';
  import { hidden, ownKind, packKey, sectionFor, type PartName } from './themes';
  import Answers from './Answers.svelte';
  import { hasForms } from './answers';
  import { forms } from './catalog';
  import FontPanel from './FontPanel.svelte';
  import { loadSaved } from './fontfiles';
  import WidgetSettings from './WidgetSettings.svelte';
  import ActionsPanel from './ActionsPanel.svelte';
  import CodePanel from './CodePanel.svelte';
  import SearchControls from './SearchControls.svelte';
  import SectionControls from './SectionControls.svelte';
  import ButtonControls from './ButtonControls.svelte';
  import UpgradeDesign from './UpgradeDesign.svelte';
  import { modern, type Band } from './look';
  import { always, pushers } from './buttons';
  import { previews, type Device, type Appearance } from './responsive';
  import './canvas';
  import Page from './Page.svelte';
  import Assistant from './Assistant.svelte';
  import {
    collection,
    summary,
    parseSite,
    editableSite,
    makePage,
    kinds,
    section,
    type Site,
    type Block,
    type Kind
  } from './site';
  import { loadSite, saveSite, checkCurrent, snapshots, type Loaded } from './storage';
  const rail: [string, IconName][] = [
    ['Widgets', 'add'],
    ['Layout', 'overview'],
    ['Design', 'edit'],
    ['Animation', 'clock'],
    ['Theme', 'sun']
  ];
  let {
    initial,
    initialSite,
    name,
    answers = '',
    close
  }: { initial: Loaded | null; initialSite: Site; name: string; /** Open the answers in this collection. */ answers?: string; close: () => void } = $props();
  type Step = { site: Site; r: number; c: number; part: number; pageId: string };
  let future = $state.raw<Step[]>([]);
  let auto = $state(true),
    saving = $state(false),
    autosaveError = $state(''),
    savedAt = $state('');
  let version = $state(0),
    zoom = $state(100),
    fit = $state(false),
    nativeWidth = $state(false),
    available = $state(0),
    wide = $state(false);
  let site = $state.raw(untrack(() => initial ? initialSite : editableSite(initialSite))),
    loaded = $state.raw(untrack(() => initial)),
    past = $state.raw<Step[]>([]);
  let view = $state<'board' | 'editor' | 'connections' | 'answers' | 'publish' | 'test'>(untrack(() => (answers ? 'answers' : 'board'))),
    origin = $state<'board' | 'editor' | 'connections' | 'publish'>('board'),
    start = 0;
  let visitor = $state<HTMLDivElement>();
  let history = $state<number[]>([]),
    index = $state(0),
    part = $state(0),
    device = $state<Device>('Desktop'),
    /** An extra screen size that shows the settings of `device`. */
    extra = $state<(typeof previews)[number]>(),
    drag = $state.raw<number | Kind | Block | number[] | null>(null);
  const redesigned = $derived(modern(site.theme));
  const deviceWidth = $derived(
    extra?.width
      ? extra.width
      : device === 'Phone'
      ? 390
      : device === 'Tablet'
        ? 720
        : redesigned
          ? Math.max(1280, site.theme!.width + 160)
          : (site.theme?.width ?? 1280)
  );
  const scale = $derived(fit && available ? Math.min(1, available / deviceWidth) : zoom / 100);
  let mode = $state('A'),
    tab = $state('Widgets'),
    selected = $state(false),
    settings = $state(false),
    r = $state(0),
    c = $state(0),
    custom = $state('12'),
    search = $state(''),
    widgetName = $state(''),
    filing = $state(false);
  /** A second card under the toolbar. Settings hide it. */
  let popup = $state<'' | 'text' | 'motion'>('');
  const lettered = ['Hero', 'Heading', 'Text', 'Newsletter', 'Articles'];
  let layers = $state(true);
  let inspector = $state(true);

  function styleWidget(patch: Appearance | null) {
    const responsive = { ...current.responsive };
    if (patch) responsive[device] = { ...appearance, ...patch };
    else delete responsive[device];
    update(part, { ...current, responsive });
  }
  const opened = new OpenTheme();
  setContext(packKey, opened);
  $effect(() => void opened.use(site));
  $effect(() => void loadSaved(site.theme?.fonts, opened.pack));
  let stopMotion = () => {};
  /** Shows one animation on the canvas, without waiting for its trigger or conditions. */
  async function perform(m: Motion) {
    stopMotion();
    await tick();
    const node = document.querySelector<HTMLElement>('.canvas section.active');
    if (node) stopMotion = play(node, m);
  }
  function toggle(name: typeof popup) {
    popup = popup === name && !settings ? '' : name;
    settings = false;
  }
  /** New rows go above the footer. */
  const ending = () => regions(page.grids, page.blocks).tail;
  function appendRow(widths?: number[]) {
    const at = ending();
    change((s) => s.pages[index].grids.splice(at, 0, widths ? row(widths) : freeRow()));
    if (error) return;
    pick(layoutRows.filter((n) => n.siblings === page.grids)[at].group[0]);
    inspector = true;
    tab = 'Widgets';
    panel = wide || matchMedia('(max-width:920px)').matches ? 'style' : '';
    void tick().then(() => document.querySelector('.canvas .chosen')?.scrollIntoView({ block: 'center' }));
  }

  /* Freeform rows. FreeTools reports what people drag, the functions below save it. */
  let snap = $state(true),
    columns = $state(false);
  let lastTag = '',
    lastTime = 0;
  /** Two changes with the same tag shortly after each other are one step to undo. */
  function together(tag?: string) {
    const merge = !!tag && tag === lastTag && Date.now() - lastTime < 900;
    lastTag = tag ?? '';
    lastTime = Date.now();
    return merge;
  }
  function arrangeRow(r: number, a: Arrangement, settling = false) {
    const next = parseSite(site);
    const p = next.pages[index];
    const target = rows(p.grids)[r].grid;
    const free = target.free!;
    let id = a.id;
    try {
      if (a.added !== undefined) {
        const part = typeof a.added === 'string' ? section(a.added) : a.added;
        const from = typeof part === 'number' ? remove(p, part) : part;
        const at = rows(p.grids).findIndex((x) => x.grid === target);
        place(p, from, cells(p.grids)[at][0]);
        id = a.list.length - 1;
      }
      const list = places(a.list, a.width);
      list.forEach((r, i) => {
        if (r.over) free.Desktop[i].over = true;
        else delete free.Desktop[i].over;
      });
      if (a.list.length)
        free[device] = device === 'Desktop' ? list : list.map(({ x, y, w, h }) => ({ x, y, w, h }));
      if (a.min !== undefined) free.min = { ...free.min, [device]: Math.round((a.min / a.width) * unit) };
      const pos = rows(p.grids).findIndex((x) => x.grid === target);
      const order = reading(free.Desktop);
      if (device === 'Desktop' && !free.own && !settling && order.some((k, i) => k !== i)) {
        rearrange(p, pos, order);
        id = order.indexOf(id);
      }
      const typing = settling ? null : document.activeElement?.closest('.canvas .selector');
      apply(next, settling || together(a.tag));
      if (error || settling) return;
      if (id < 0) pick(layoutRows[pos].group[0]);
      else choose(layoutRows[pos].start + id);
      if (tab === 'Widgets' && a.added !== undefined) tab = 'Layout';
      if (typing) void tick().then(() => freeElement(pos, id)?.querySelector<HTMLElement>('.selector')?.focus());
      if (a.added !== undefined) void settle(pos);
    } catch (e) {
      error = String(e);
    }
  }
  const freeRoot = (r: number) => document.querySelector<HTMLElement>('.canvas [data-row="' + r + '"]')?.parentElement;
  const freeElement = (r: number, k: number) => freeRoot(r)?.querySelector<HTMLElement>('[data-el="' + k + '"]');
  /** Changes the arrangement of the row from the panel or the toolbar. */
  function rework(edit: (s: Session, k: number) => Rect[], more: Partial<Arrangement> = {}) {
    const { r } = cell;
    const root = freeRoot(r),
      node = layoutRows[r],
      { free } = node.grid;
    if (!root || !free) return;
    const k = selected ? part - node.start : -1;
    const session = measure(root, {
      saved: free.Desktop,
      blocks: page.blocks.slice(node.start, node.start + node.size),
      gap: node.grid.gap,
      snap: false
    });
    let list: Rect[];
    try {
      list = edit(session, k);
    } finally {
      session.end();
    }
    arrangeRow(r, { list, width: session.width, id: k, ...more });
  }
  /** After words or sizes changed: the elements below keep their distance. Not a step of its own. */
  async function settle(r: number) {
    await tick();
    const root = freeRoot(r),
      node = layoutRows[r],
      free = node?.grid.free,
      list = free?.[device];
    if (!root || !list?.length || root.dataset.live !== undefined) return;
    const session = measure(root, {
      saved: free!.Desktop,
      blocks: page.blocks.slice(node.start, node.start + node.size),
      gap: node.grid.gap,
      snap: false
    });
    const { width } = session;
    const from = pixels(list, width).map((r, i) => ({ ...r, ...(free!.Desktop[i].over ? { over: true as const } : {}) }));
    const next = session.attach(from, session.push(session.reflow(from, from)));
    session.end();
    if (next.some((r, i) => Math.abs(r.h - from[i].h) > 1 || Math.abs(r.y - from[i].y) > 1))
      arrangeRow(r, { list: next, width, id: -1 }, true);
  }
  function copy() {
    const settings = current.settings && { ...current.settings, shared: undefined, revision: undefined };
    const twin = { ...current, settings };
    if (!freeRect) return insert(twin, locate(page, part), part + 1);
    // Just below the original, or a step beside it when it may overlap.
    rework(
      (s, k) => {
        const b = s.list[k];
        const step = b.over ? { x: Math.min(b.x + 24, s.width - b.w), y: b.y + 24 } : { x: b.x, y: b.y + b.h + grid.gap };
        return s.push([...s.list, { ...b, ...step }], s.list.length);
      },
      { added: twin }
    );
  }
  function overlap() {
    rework((s, k) => {
      const list = s.list.with(k, { ...s.list[k], over: s.list[k].over ? undefined : true });
      return list[k].over ? list : s.land(list, k, list[k]);
    });
  }
  function changeFree(edit: (g: typeof grid) => void) {
    change((s) => edit(rows(s.pages[index].grids)[cell.r].grid));
  }
  /** Opens the test page for the code of elements, and comes back to the editor. */
  let trying = $state(false);
  function tryCode() {
    trying = true;
    view = 'connections';
  }
  function openElement(id: string, i: number, to: 'Actions' | 'Code') {
    edit(Math.max(0, site.pages.findIndex((p) => p.id === id)));
    choose(i);
    showDesign(to);
    void tick().then(() => document.querySelector('.canvas section.active')?.scrollIntoView({ block: 'center' }));
  }
  function showDesign(to: 'Design' | 'Animation' | 'Actions' | 'Code' = 'Design') {
    inspector = true;
    tab = to;
    panel = wide || matchMedia('(max-width:920px)').matches ? 'style' : '';
    settings = false;
  }
  import Workspace from '../agent/Workspace.svelte';
  import { guard, type Focus } from '../agent/workspace';
  import { propose as suggestWidget } from './assistant';
  import {auth} from '../stores/auth.svelte';
  import {project,summary as widgetSummary,type Change} from './living';
  let previewsOnCanvas=$state.raw<Change[]>([]);
  const liveCanvas=$derived.by(()=>{
    if(!previewsOnCanvas.length)return shown;
    const clone=structuredClone($state.snapshot(shown));
    try{
      for(const patch of previewsOnCanvas)project(clone,patch);
      return clone;
    }catch{return shown}
  });
  let workspace = $state<Workspace>();
  function widgetTargets(): Focus[] {
    return page.blocks.flatMap((block, i) => {
      const key = block.nodeId ?? 'legacy-' + i;
      if (['Code', 'Theme section', 'HTML and CSS', 'Animated drawing'].includes(block.kind)) return [];
      const element = document.querySelector<HTMLElement>('[data-agent-widget="' + key + '"]');
      if (!element) return [];
      const snapshot = JSON.stringify(block),
        pageId = page.id;
      const indexOfBlock = () => page.blocks.findIndex((b, j) => (b.nodeId ?? 'legacy-' + j) === key);
      function valid() {
        guard(page.id === pageId && !busy && JSON.stringify(page.blocks[indexOfBlock()]) === snapshot);
      }
      const screen=device;
      const copy = (b: typeof block)=>widgetSummary(b,screen);
      return [
        {
          key,
          label: i + 1 + ' · ' + (block.heading || block.kind).slice(0, 36),
          element,
          before: copy(block),
          hints: ['Shorten', 'Make it inviting', 'Add text below', ...(i?['Move up']:[]), ...(i+1<page.blocks.length?['Move down']:[]), 'Resize', 'Remove widget'],
          async generate(prompt: string, signal: AbortSignal, stream: (delta: string) => void) {
            valid();
            if (['Remove widget','Move up','Move down'].includes(prompt)) return prompt;
            if(prompt==='Resize')return JSON.stringify({...JSON.parse(copy(block)),width:block.responsive?.[screen]?.width===75?100:75});
            const adding = prompt === 'Add text below';
            const next = await suggestWidget(
              site,
              adding
                ? 'Write a complementary short paragraph and heading for a new text block below this one'
                : prompt,
              { page: pageId, index: indexOfBlock() },
              signal,
              undefined,
              stream
            );
            valid();
            return (adding ? 'Add text below\n' : '') + copy(next.pages[index].blocks[indexOfBlock()]);
          },
          apply(value: string) {
            valid();
            const previous = parseSite(site),
              next = parseSite(site),
              p = next.pages[index];
            project(p,{key,value});
            apply(editableSite(next));
            if (error) throw Error(error);
            const after = JSON.stringify(site);
            return () => {
              guard(!busy && JSON.stringify(site) === after);
              apply(previous);
            };
          }
        }
      ];
    });
  }
  function ask() {
    settings = false;
    if (!selected) {
      const first = page.blocks.findIndex((b) => ['Text', 'Heading', 'Hero'].includes(b.kind));
      choose(first < 0 ? part : first);
      settings = false;
    }
    workspace?.open();

  }
  function focusPart(i: number) {
    choose(i);
    panel = '';
    void tick().then(() =>
      document.querySelector('.canvas section.active')?.scrollIntoView({ block: 'center' })
    );
  }
  // Others are entries of the selected widget.
  const targets = { cover: -1, section: -2, pageShare: -3, siteShare: -4, icon: -5, appIcon: -6, darkLogo: -7 };
  let mediaEntry = targets.cover;
  function starter(types: Kind[]) {
    let first = 0;
    change((s) => {
      const p = s.pages[index],
        { siblings, index: i, start, size } = rows(p.grids)[cell.r];
      first = start + size;
      siblings.splice(i + 1, 0, ...types.map(() => row([12], 1)));
      p.blocks.splice(first, 0, ...types.map((k) => section(k)));
    });
    if (!error) {
      choose(first);
      panel = '';
    }
  }
  function sharedPages(id: string) {
    return site.pages.filter((p) => p.blocks.some((b) => b.settings?.shared === id));
  }
  function share() {
    const id = current.settings?.shared ?? crypto.randomUUID();
    const revision =
      Math.max(
        0,
        ...site.pages.flatMap((p) =>
          p.blocks.filter((b) => b.settings?.shared === id).map((b) => b.settings?.revision ?? 0)
        )
      ) + 1;
    change((s) => {
      for (const p of s.pages) {
        const match =
          p.id === page.id
            ? part
            : p.blocks.findIndex((b) =>
                current.settings?.shared ? b.settings?.shared === id : b.kind === current.kind
              );
        const next = { ...current, settings: { ...current.settings, shared: id, revision } };
        if (match >= 0) p.blocks[match] = next;
        else if (!current.settings?.shared) {
          if (current.kind !== 'Footer') {
            p.grids.unshift(row([12], 1));
            p.blocks.unshift(next);
          } else {
            p.grids.push(row([12], 1));
            p.blocks.push(next);
          }
        }
      }
    });
  }
  function matches(name: string) {
    return name.toLowerCase().includes(search.trim().toLowerCase());
  }
  function saveWidget() {
    change((s) => {
      s.widgets ??= [];
      s.widgets.push({ name: widgetName, block: { ...current, action: undefined } });
    });
    if (!error) {
      tab = 'Widgets';
      widgetName = search = '';
      settings = false;
    }
  }

  const spans = $derived(custom.trim().split(/[ ,]+/).map(Number));
  const page = $derived(site.pages[index]);
  /** The entries that fill content pages and lists on the canvas. */
  const shelf = new Shelf();
  $effect(() => shelf.load(site));
  $effect(() => shelf.detail(site));
  const filled = (p: Site['pages'][number]) => shelf.show(site, p);
  const shown = $derived(filled(page));
  const contents = $derived(site.pages.some((p) => p.entries));
  /** What the cards of content pages and their lists say on the Storyboard. */
  const notes = $derived.by(() => {
    if (!contents) return {};
    const { counts } = survey(site, shelf.stock);
    const many = (n: number) => (n === 1 ? '1 page' : n.toLocaleString('en') + ' pages');
    const found: Record<string, string> = {};
    for (const { page: p, entries, lists, topicPages } of counts) {
      const known = !!shelf.stock[p.id];
      found[p.id] = known ? many(entries) + ', one design' : 'One design';
      if (p.entries!.list) found[p.entries!.list] = known ? 'List, ' + many(lists + topicPages) : 'List';
    }
    return found;
  });
  /** The fields that the entry on the canvas has, the usual ones first. */
  let fieldNames = $state.raw<Record<string, string[]>>({});
  $effect(() => {
    if (contents)
      api.getSchema().then(
        (s) => (fieldNames = Object.fromEntries(s.collections.map((c) => [c.name, c.fields.map((f) => f.name)]))),
        () => {}
      );
  });
  const bindable = $derived(page.entries ? [...new Set([...fieldsFor(page), ...(fieldNames[page.entries.source] ?? [])])] : []);
  /** These have words or a picture of their own that an entry can replace. */
  const fixed = ['Header', 'Footer', 'Button', 'HTML and CSS', 'Animated drawing', 'Entry list', 'Spacer', 'Divider'];
  const fills = $derived(!!page.entries && !fixed.includes(page.blocks[part]?.kind) && !forms.includes(page.blocks[part]?.kind));
  const dialogField = 'mb-4 grid gap-1.5 text-sm font-label';
  function bindPart(key: keyof Fields, bound?: Fields[typeof key]) {
    const fields = { ...current.fields, [key]: bound };
    if (!bound) delete fields[key];
    update(part, { ...current, fields: Object.keys(fields).length ? fields : undefined });
  }
  /** The canvas shows the entry. What it fills in is not part of the design. */
  function typed(i: number, b: Block, merge: boolean) {
    const { heading, text, image, settings, fields } = page.blocks[i];
    update(i, { ...b, settings, heading: fields?.heading ? heading : b.heading, text: fields?.text ? text : b.text, image }, merge);
  }
  const layoutRows = $derived(rows(page.grids));
  const entry = $derived(layoutRows[Math.min(r, layoutRows.length - 1)]);
  const grid = $derived(entry.grid);
  const cell = $derived(entry.group[Math.min(c, grid.counts.length - 1)]);
  // The full-width section that holds the selected cell.
  const strip = $derived(
    layoutRows
      .slice(0, cell.r + 1)
      .filter((n) => n.siblings === page.grids)
      .at(-1)!
  );
  /** The place of the selected element, if it stands in a freeform row. */
  const freeRect = $derived(
    selected && entry.grid.free ? entry.grid.free.Desktop[part - entry.start] : undefined
  );
  function styleSection(value?: Band) {
    change((s) => {
      const target = s.pages[index].grids[strip.index];
      if (value) target.band = value;
      else delete target.band;
    });
  }
  function pick(x: Cell) {
    r = x.r;
    c = x.c;
    selected = settings = false;
    const target = layoutRows[x.r].grid;
    custom = deviceWidths(target);
  }
  function deviceWidths(target: typeof grid) {
    const widths = device === 'Desktop' ? target.spans : (target[device] ?? target.spans);
    return valid(widths) ? widths.join(' ') : target.spans.join(' ');
  }
  function choose(i: number) {
    widgetName = '';
    if (part !== i) popup = '';
    part = i;
    pick(locate(page, i));
    selected = true;
    settings = mode === 'B' && tab !== 'Design';
  }
  function beginDrag(e: DragEvent, value: number | Kind | Block | number[]) {
    drag = value;
    e.dataTransfer?.setData('text/plain', String(value));
  }
  function insert(value: Kind | number | Block, x?: Cell, at?: number) {
    let i = 0;
    change((s) => {
      const p = s.pages[index];
      const part = typeof value === 'string' ? section(value) : value;
      // A flash banner belongs above everything else, unless it was dropped somewhere.
      if (!x && typeof part === 'object' && part.kind === 'Flash banner') {
        p.grids.unshift(row([12], 1));
        p.blocks.unshift(part);
      } else i = place(p, part, x ?? cell, at);
    });
    if (!error) {
      choose(i);
      panel = '';
      void tick().then(() =>
        document.querySelector('.canvas section.active')?.scrollIntoView({ block: 'center' })
      );
      const { r } = locate(page, i);
      if (layoutRows[r].grid.free) void settle(r);
    }
  }
  function drop(x: Cell, at?: number) {
    if (Array.isArray(drag)) inside(drag, x);
    else if (drag !== null) insert(drag, x, at);
    drag = null;
  }
  function inside(widths: number[], x = cell) {
    let pos = 0;
    change((s) => (pos = nest(s.pages[index].grids, x, widths)));
    if (!error) {
      pick(layoutRows[pos].group[0]);
      tab = 'Widgets';
    }
  }
  function adjust(pos: number, widths: number[]) {
    change((s) => {
      const target = rows(s.pages[index].grids)[pos].grid;
      if (device === 'Desktop') resize(target, widths);
      else if (widths.length === target.spans.length) target[device] = widths;
      else throw Error('Change the number of columns on Desktop.');
    });
    if (!error) pick(layoutRows[pos].group[0]);
  }
  /** Without widths the new row is a freeform row. It always stands on its own, never inside a column. */
  function layout(widths?: number[], replace = false) {
    if (replace && widths) {
      adjust(cell.r, widths);
      return;
    }
    let pos = 0;
    change((s) => {
      const grids = s.pages[index].grids;
      const { siblings, index: i } = widths ? rows(grids)[cell.r] : { siblings: grids, index: strip.index };
      const next = widths ? row(widths) : freeRow();
      siblings.splice(i + 1, 0, next);
      pos = rows(grids).findIndex((x) => x.grid === next);
    });
    if (!error) {
      pick(layoutRows[pos].group[0]);
      tab = 'Widgets';
    }
  }
  function reorder(to: number) {
    let pos = 0;
    change((s) => (pos = shiftRow(s.pages[index], cell.r, to)));
    if (!error) pick(layoutRows[pos].group[0]);
  }
  function unlink(p: Site['pages'][number], i: number) {
    p.links.splice(i, 1);
    for (const b of p.blocks)
      if (b.action === i) delete b.action;
      else if (b.action !== undefined && b.action > i) b.action--;
  }
  /** Keeps the toolbar above the selected element and its card beside it, inside the canvas. */
  function float(node: HTMLElement) {
    const anchor = node.parentElement!;
    // The top layer: animations and rounded corners of the website do not touch the tools.
    node.showPopover?.();
    let box = anchor.getBoundingClientRect();
    let later: ReturnType<typeof setTimeout>;
    function position() {
      // A preview moves the element. The tools stay where they were until it ends.
      if (anchor.getAnimations().some((a) => a.playState === 'running')) {
        clearTimeout(later);
        later = setTimeout(position, 150);
      } else box = anchor.getBoundingClientRect();
      const bounds = anchor.closest('.canvas')!.getBoundingClientRect();
      const quick = node.querySelector<HTMLElement>('.quick')!;
      const card = node.querySelector<HTMLElement>('.sheet');
      const roof = bounds.top + (anchor.closest('.canvas')?.querySelector('.tools')?.clientHeight ?? 52) + 6;
      const tall = quick.offsetHeight;
      // Elements of a freeform row can be small. The tools go below them instead of covering them.
      const second = anchor.closest('.free') ? box.bottom + 14 : box.top + 34;
      const wanted = box.top - tall - 8 >= roof ? box.top - tall - 8 : second;
      const top = Math.max(roof, Math.min(wanted, bounds.bottom - tall - 8));
      const left = Math.max(bounds.left + 8, Math.min(box.left, bounds.right - quick.offsetWidth - 8));
      node.style.top = top + 'px';
      node.style.left = left + 'px';
      node.style.visibility = !card && (box.bottom < bounds.top + 48 || box.top > bounds.bottom) ? 'hidden' : 'visible';
      if (!card) return;
      const width = card.offsetWidth;
      const side =
        box.right + width + 16 < bounds.right
          ? box.right + 8
          : box.left - width - 16 > bounds.left
            ? box.left - width - 8
            : bounds.right - width - 12;
      card.style.left = Math.max(bounds.left + 8, side) + 'px';
      const under = top + tall + 8;
      const room = bounds.bottom - under - 12;
      // Low on the screen the card opens upwards.
      const up = room < 320 && top - roof > room;
      card.style.maxHeight = Math.min(560, up ? top - roof - 8 : room) + 'px';
      card.style.top = (up ? Math.max(roof, top - card.offsetHeight - 8) : under) + 'px';
    }
    const observer = new ResizeObserver(position);
    const watch = () => {
      const card = node.querySelector('.sheet');
      if (card) observer.observe(card);
      position();
    };
    const cards = new MutationObserver(watch);
    cards.observe(node, { childList: true });
    observer.observe(node);
    observer.observe(anchor);
    window.addEventListener('scroll', position, true);
    window.addEventListener('resize', position);
    watch();
    return {
      destroy() {
        clearTimeout(later);
        observer.disconnect();
        cards.disconnect();
        window.removeEventListener('scroll', position, true);
        window.removeEventListener('resize', position);
      }
    };
  }

  let dialog = $state(''),
    panel = $state(''),
    error = $state(''),
    notice = $state(''),
    busy = $state(false);
  let source = $state(0),
    link = $state(-1),
    dest = $state(''),
    label = $state(''),
    path = $state(''),
    title = $state(''),
    preview = $state(0);
  let images = $state<Item[]>([]),
    versions = $state.raw<Awaited<ReturnType<typeof snapshots>>>([]);
  const current = $derived(page.blocks[part]);
  /** The section of the theme that draws the selected element. */
  const drawn = $derived(redesigned ? sectionFor(current, opened.pack?.manifest)?.def : undefined);
  /** What people call an element. */
  const nameOf = (b: Block) =>
    b.kind === ownKind ? ((opened.pack?.manifest.id === b.own?.theme && opened.pack?.manifest.sections[b.own!.name]?.label) || b.own?.name || b.kind) : b.kind;
  /** Whether people fill in this part of the selected element. A section of a theme lists its parts. */
  const asks = (p: PartName) => current.kind !== ownKind || !!drawn?.parts.includes(p);
  const appearance = $derived(current.responsive?.[device] ?? {});
  const dirty = $derived(!loaded || JSON.stringify(site) !== JSON.stringify(loaded.site));
  const pending = $derived(loaded && (!loaded.published || loaded.version > 0));
  $effect(() => {
    if (
      environment ||
      !auto ||
      !loaded ||
      !dirty ||
      saving ||
      busy ||
      dialog ||
      autosaveError ||
      view === 'publish' ||
      view === 'test'
    )
      return;
    const draft = site,
      original = loaded;
    const id = setTimeout(async () => {
      saving = true;
      try {
        const saved = await saveSite(draft, name, original);
        if (JSON.stringify(saved.site) !== JSON.stringify(draft))
          throw Error('Another revision is available. Reopen the site before saving.');
        loaded = saved;
        savedAt = new Date().toLocaleTimeString();
      } catch (e) {
        autosaveError = e instanceof Error ? e.message : describeError(e);
        auto = false;
      } finally {
        saving = false;
      }
    }, 3500);
    return () => clearTimeout(id);
  });
  function currentStep(): Step {
    return { site, r, c, part, pageId: page.id };
  }
  function addTemplate(item: Section) {
    const parent = layoutRows
      .slice(0, cell.r + 1)
      .filter((n) => n.siblings === page.grids)
      .at(-1)!;
    const offset = parent.start + parent.size;
    change((next) => insertSection(next.pages[index], item, parent.index + 1, offset));
    if (!error) focusPart(offset);
  }
  function createTemplate(item: PageTemplate, title: string, path: string) {
    change((next) => {
      const connected = templatePage(item, title, path, next.pages.length, name);
      next.pages.push(connected);
      next.pages[index].links.push({ label: title, to: connected.id });
      connected.links.push({ label: page.name, to: page.id });
    });
    if (!error) edit(site.pages.length - 1);
  }
  function revisionName(action: string) {
    switch (action) {
      case 'item.create':
        return 'Created';
      case 'item.update':
        return 'Edited';
      case 'item.publish':
        return 'Published';
      case 'item.unpublish':
        return 'Unpublished';
      default:
        return action.replace(/^item\./, '').replaceAll('_', ' ');
    }
  }
  function toggleScreen() {
    if (wide) {
      wide = false;
      if (document.fullscreenElement) void document.exitFullscreen().catch(() => {});
    } else {
      wide = true;
      void document.documentElement.requestFullscreen?.().catch(() => {});
    }
  }
  /** The extra sizes are often larger than the panel, so they start scaled to fit. */
  function show(option: (typeof previews)[number]) {
    if (option.width || extra) {
      fit = !!option.width;
      nativeWidth = false;
      zoom = 100;
    }
    extra = option.width ? option : undefined;
    device = option.device;
    custom = deviceWidths(grid);
  }
  function resizeView(amount: number) {
    zoom = Math.max(25, Math.min(200, Math.round(scale * 100) + amount));
    if (fit) nativeWidth = true;
    fit = false;
  }
  beforeNavigate((n) => {
    if (busy || saving || (dirty && !window.confirm('Leave without saving your website changes?')))
      n.cancel();
  });
  function exit() {
    if (saving) return;
    if (!dirty || window.confirm('Discard unsaved changes and return to websites?')) close();
  }
  function apply(next: Site, merge = false) {
    if (busy) return;
    try {
      const checked = editableSite(next);
      if (!merge || future.length) past = [...past.slice(-29), currentStep()];
      future = [];
      site = checked;
      normalize();
      error = '';
      dialog = '';
      notice = '';
    } catch (e) {
      error = String(e);
    }
  }
  function normalize() {
    index = Math.max(0, Math.min(index, site.pages.length - 1));
    part = Math.min(part, page.blocks.length - 1);
  }
  function change(edit: (s: Site) => void) {
    const next = parseSite(site);
    try {
      edit(next);
    } catch (e) {
      error = String(e);
      return;
    }
    apply(next);
  }
  function undo(redo = false) {
    if (busy || view === 'test') return;
    const step = (redo ? future : past).at(-1);
    if (!step) return;
    if (redo) {
      past = [...past, currentStep()];
      future = future.slice(0, -1);
    } else {
      future = [...future, currentStep()];
      past = past.slice(0, -1);
    }
    site = step.site;
    index = Math.max(
      0,
      site.pages.findIndex((p) => p.id === step.pageId)
    );
    selected = settings = false;
    panel = '';
    r = step.r;
    c = step.c;
    part = step.part;
    normalize();
    custom = deviceWidths(grid);
    notice = redo ? 'Redone' : 'Undone';
    error = '';
  }
  async function task(fn: () => Promise<void>) {
    if (busy) return;
    busy = true;
    error = '';
    notice = '';
    try {
      await fn();
    } catch (e) {
      error = e instanceof Error ? e.message : describeError(e);
    } finally {
      busy = false;
    }
  }
  async function store() {
    if (saving) throw Error('Autosave is still working. Try again in a moment.');
    loaded = await saveSite(site, name, loaded);
    site = loaded.site;
    autosaveError = '';
    savedAt = '';
    normalize();
    return loaded;
  }
  function save() {
    if (saving) return;
    void task(async () => {
      await store();
      notice = 'Draft saved';
    });
  }
  /** Save what is on the canvas and make it the version that may go live. */
  async function approve() {
    if (!loaded || dirty) await store();
    if (pending) {
      if (!loaded!.canPublish) throw Error('A publisher must approve this website.');
      await checkCurrent(loaded!);
      await api.transitionItem(collection, loaded!.id, 'publish', loaded!.version);
      loaded = await loadSite(loaded!.id);
      site = loaded.site;
    }
    return loaded!;
  }
  function openPublish() {
    selected = settings = false;
    notice = panel = '';
    view = 'publish';
  }
  function edit(i: number) {
    index = i;
    part = 0;
    r = c = 0;
    selected = settings = false;
    search = widgetName = '';
    custom = deviceWidths(page.grids[0]);
    tab = 'Widgets';
    view = 'editor';
    void tick().then(() => document.querySelector('.canvas')?.scrollTo(0, 0));
    panel = '';
  }
  function openPage(i = -1) {
    source = i;
    title = i < 0 ? '' : site.pages[i].name;
    path = i < 0 ? '' : site.pages[i].entries ? baseOf(site.pages[i]) : site.pages[i].path;
    dialog = i < 0 ? 'kind' : 'page';
    error = '';
  }
  function submitPage() {
    const next = parseSite(site);
    if (source < 0) {
      const p = makePage(title.trim(), path.trim(), next.pages.length);
      next.pages.push(p);
      next.pages[index].links.push({ label: title.trim(), to: p.id });
    } else {
      next.pages[source].name = title.trim();
      const p = next.pages[source];
      // Only the shared part of the address can change. The entry gives the rest.
      p.path = p.entries ? path.trim() + p.path.slice(p.path.lastIndexOf('/')) : path.trim();
    }
    apply(next);
    if (!error && source < 0) {
      if (view === 'editor') edit(next.pages.length - 1);
      else index = next.pages.length - 1;
    }
  }
  let bindButton = false;
  function connect(i: number, j = -1, to?: string, bind = false) {
    bindButton = bind;
    source = i;
    link = j;
    const p = site.pages[i];
    label = p.links[j]?.label ?? 'Learn more';
    dest = to ?? p.links[j]?.to ?? site.pages.find((q) => q.id !== p.id)?.id ?? '';
    dialog = 'link';
    error = '';
  }
  function submitLink() {
    change((s) => {
      const links = s.pages[source].links;
      if (bindButton && link < 0) s.pages[source].blocks[part].action = links.length;
      links[link < 0 ? links.length : link] = { label: label.trim(), to: dest };
    });
  }
  function move(i: number, j: number) {
    if (i < 0 || j < 0 || j >= page.blocks.length || i === j) return;
    let to = j;
    change((s) => (to = reposition(s.pages[index], i, j)));
    if (!error) choose(to);
  }
  function update(i: number, b: Block, merge = false) {
    const next = parseSite(site);
    next.pages[index].blocks[i] = b;
    apply(next, merge);
    const { r } = locate(page, i);
    if (layoutRows[r].grid.free) void settle(r);
  }
  function add(kind: Kind) {
    insert(kind);
  }
  function test() {
    origin = view === 'board' || view === 'connections' ? view : 'editor';
    start = index;
    history = [];
    if (origin === 'board') index = 0;
    part = 0;
    r = c = 0;
    selected = settings = false;
    view = 'test';
    panel = '';
  }
  /** Search settings save one by one, so their dialog stays open. */
  function describe(edit: (s: Site) => void) {
    change(edit);
    dialog = 'seo';
  }
  function chooseImage(image: string) {
    if (mediaEntry === targets.section) styleSection({ ...strip.grid.band, image });
    else if (mediaEntry === targets.pageShare)
      describe((s) => (s.pages[index].seo = { ...s.pages[index].seo, image }));
    else if (mediaEntry === targets.siteShare) describe((s) => (s.seo = { ...s.seo, image }));
    else if (mediaEntry === targets.icon) describe((s) => (s.seo = { ...s.seo, icon: image }));
    else if (mediaEntry === targets.appIcon)
      change((s) => {
        s.seo = { ...s.seo, icon: image };
        if (s.app) delete s.app.letter;
      });
    else if (mediaEntry === targets.cover) update(part, { ...current, image });
    else if (mediaEntry === targets.darkLogo) update(part, { ...current, settings: { ...current.settings, darkImage: image } });
    else
      update(part, {
        ...current,
        settings: {
          ...current.settings,
          entries: current.settings?.entries?.map((v, i) => (i === mediaEntry ? { ...v, image } : v))
        }
      });
  }
  function media(i = targets.cover) {
    mediaEntry = i;
    void task(async () => {
      images = (
        await api.listItems(library, {
          limit: 24,
          fields: ['id', 'thumbnail', 'filename'],
          sort: ['-created_at']
        })
      ).data;
      dialog = 'image';
    });
  }
  function showHistory() {
    void task(async () => {
      if (loaded) versions = await snapshots(loaded.id);
      version = preview = 0;
      dialog = 'history';
    });
  }

  const labelClass =
    '[.options_&]:mx-0 [.options_&]:mt-0 [.options_&]:mb-4 [.options_&]:block [.options_&]:font-medium [aside_&]:my-3 [aside_&]:block';
  const fieldClass =
    '[.options_&]:w-full [.work_.inspector_&]:rounded-[9px] [.work_.inspector_&]:border-line-soft [.work_.inspector_&]:bg-page [.work_.inspector_.shared_&]:max-w-full [aside_&]:w-full';
  const boxClass =
    '[&.moves]:min-h-0 [&.moves]:flex-1 [&.moves]:overflow-auto [&.moves]:overscroll-contain [&.moves]:px-5 [&.moves]:py-4 [&.options]:min-h-0 [&.options]:flex-1 [&.options]:overflow-auto [&.options]:overscroll-contain [&.options]:px-5 [&.options]:py-4 [&.options]:[&_:is(details,fieldset)]:m-0 [&.options]:[&_:is(details,fieldset)]:border-x-0 [&.options]:[&_:is(details,fieldset)]:border-t [&.options]:[&_:is(details,fieldset)]:border-b-0 [&.options]:[&_:is(details,fieldset)]:border-t-line-soft [&.options]:[&_:is(details,fieldset)]:p-0 [&.options]:[&_details[open]]:pb-3.5 [&.options]:[&_small]:mx-0 [&.options]:[&_small]:my-2 [&.options]:[&_small]:block [&.options]:[&_small]:text-sm [&.options]:[&_small]:leading-[1.45] [&.options]:[&_small]:text-muted [&.options]:[&_summary]:cursor-pointer [&.options]:[&_summary]:px-0 [&.options]:[&_summary]:py-3.25 [&.options]:[&_summary]:font-label';
  const buttonClass =
    'relative inline-flex min-h-10 min-w-10 items-center justify-center gap-1.5 rounded-pill border-0 bg-transparent p-0 font-sans text-control leading-[1] font-medium whitespace-nowrap text-fg hover:not-disabled:bg-page disabled:text-meta disabled:opacity-50 [&:is(:hover,:focus-visible)]:after:pointer-events-none [&:is(:hover,:focus-visible)]:after:absolute [&:is(:hover,:focus-visible)]:after:bottom-[calc(100%_+_10px)] [&:is(:hover,:focus-visible)]:after:left-1/2 [&:is(:hover,:focus-visible)]:after:z-1 [&:is(:hover,:focus-visible)]:after:[translate:-50%] [&:is(:hover,:focus-visible)]:after:rounded-sm [&:is(:hover,:focus-visible)]:after:bg-ink-chip [&:is(:hover,:focus-visible)]:after:px-2.5 [&:is(:hover,:focus-visible)]:after:py-1.5 [&:is(:hover,:focus-visible)]:after:font-sans [&:is(:hover,:focus-visible)]:after:text-xs [&:is(:hover,:focus-visible)]:after:leading-[1.3] [&:is(:hover,:focus-visible)]:after:font-medium [&:is(:hover,:focus-visible)]:after:text-ink-text [&:is(:hover,:focus-visible)]:after:content-[attr(data-tip)]';
  const buttonClass2 = 'rounded-pill px-2.75 py-2.25 text-sm max-[600px]:shrink-0';
  const buttonClass3 =
    'pointer-events-auto whitespace-nowrap max-[920px]:px-1.5 max-[920px]:py-1.75 max-[920px]:text-xs';
  const buttonClass4 = 'mx-0 my-1.25 w-full text-sm wrap-anywhere whitespace-normal';
  const hrClass = 'mx-0 my-4.5 border-x-0 border-t border-b-0 border-t-line-soft';
  const buttonClass5 =
    'min-[920px]:size-9 min-[920px]:border-0 min-[920px]:p-1 min-[920px]:text-card min-[920px]:aria-pressed:bg-accent min-[920px]:aria-pressed:text-white';
  const mobileClass =
    'mx-0 my-1.25 hidden w-full text-sm wrap-anywhere whitespace-normal max-[920px]:inline-block [.wideview_&]:inline-block';
  const hrClass2 = 'mx-0 my-4.5 border-x-0 border-t border-b-0 border-t-line';
  const buttonClass6 =
    'border-0 bg-transparent p-1 text-sm first:mr-auto first:min-w-0! first:cursor-grab first:truncate first:text-left first:wrap-anywhere [.actions_&]:px-2.75! [.actions_&]:py-2.25! [.actions_&]:text-sm! max-[600px]:[.actions>&]:shrink-0 [.bar_&]:whitespace-nowrap max-[920px]:[.bar_&]:px-1.5! max-[920px]:[.bar_&]:py-1.75! max-[920px]:[.bar_&]:text-xs! [.bar>&]:pointer-events-auto [.designer_&]:text-sm! [.designer>&]:absolute! [.designer>&]:top-2.5 [.designer>&]:right-2.5 [.designer>&]:px-2.25! [.designer>&]:py-0.75! [.foot_&]:min-h-10 [.foot_&]:rounded-pill! [.guide_&]:text-left [.guide_&]:text-sm [.quick_&]:relative [.quick_&]:inline-flex [.quick_&]:min-h-10 [.quick_&]:min-w-10 [.quick_&]:items-center [.quick_&]:justify-center [.quick_&]:gap-1.5 [.quick_&]:rounded-pill [.quick_&]:font-sans [.quick_&]:leading-[1] [.quick_&]:font-medium [.quick_&]:whitespace-nowrap [.quick_&]:text-fg [.quick_&]:not-italic [.quick_&]:hover:not-disabled:bg-page [.quick_&]:disabled:text-meta [.quick_&]:disabled:opacity-50 min-[920px]:[.rail_&]:size-9! min-[920px]:[.rail_&]:border-0 min-[920px]:[.rail_&]:p-1! min-[920px]:[.rail_&]:text-card! [.shared_&]:p-1.5! [.shared_&]:text-xs! [.shared_&]:whitespace-normal [.studio_.actions_&]:rounded-pill [.tools_&]:p-1.5 [.tools_&]:text-xs max-[920px]:[.tools_&]:px-1.5! max-[920px]:[.tools_&]:py-1.75! max-[920px]:[.tools_&]:text-xs! [.top_&]:grid [.top_&]:min-h-10 [.top_&]:w-10 [.top_&]:place-items-center [.top_&]:rounded-[50%] [.top_&]:text-fg-2 [.top_&]:hover:bg-page [.views_&]:rounded-pill [.work_.guide_&]:hover:bg-page [.work_.tabs_&]:border-0 [.work_.tabs_&]:bg-transparent [.work_.tabs_&]:p-2! [.work_.tabs_&]:text-sm! [.work_.tabs_&]:text-fg [.work_.tools_&]:rounded-[10px]! [.zoomtools_&]:border-0 [.zoomtools_&]:p-1.75! [.zoomtools_&]:text-sm! max-[920px]:[.zoomtools_&]:p-1.25! [aside>&]:mx-0 [aside>&]:my-1.25 [aside>&]:w-full [aside>&]:wrap-anywhere [aside>&]:whitespace-normal';
  const buttonClass7 =
    'rounded-[10px] p-1.5 text-xs max-[920px]:px-1.5 max-[920px]:py-1.75 max-[920px]:text-xs';
  const buttonClass8 =
    'min-w-9 justify-center rounded-[10px] p-1.5 text-xs aria-pressed:bg-accent aria-pressed:text-on-accent max-[920px]:px-1.5 max-[920px]:py-1.75 max-[920px]:text-xs';
  const buttonClass9 =
    'border-0 p-1.75 text-sm aria-pressed:bg-page aria-pressed:text-link max-[920px]:p-1.25';
  const fieldClass2 = 'w-full rounded-[9px] border-line-soft bg-page';
  const buttonClass10 =
    'border-0 bg-transparent p-1 text-sm first:mr-auto first:min-w-0 first:cursor-grab first:truncate first:text-left first:wrap-anywhere';
  const viewClass =
    'rounded-pill border-transparent bg-transparent whitespace-nowrap aria-pressed:bg-selected aria-pressed:text-link';
  const buttonClass11 = 'p-1.5 text-xs max-[920px]:px-1.5 max-[920px]:py-1.75 max-[920px]:text-xs';
</script>

<svelte:document
  onfullscreenchange={() => {
    if (!document.fullscreenElement) wide = false;
  }}
/>
<svelte:window
  onbeforeunload={(event) => {
    if (saving || dirty) {
      event.preventDefault();
      event.returnValue = true;
    }
  }}
  ondragend={() => (drag = null)}
  onkeydown={(e) => {
    if (dialog || busy || document.querySelector('dialog[open]')) return;
    if (
      (e.metaKey || e.ctrlKey) &&
      e.key.toLowerCase() === 'z' &&
      view !== 'test' &&
      e.target instanceof Element &&
      !e.target.closest('input,textarea,select,[contenteditable]')
    ) {
      e.preventDefault();
      undo(e.shiftKey);
      return;
    }
    if (e.key === 'Escape' && !dialog) {
      if (wide) {
        toggleScreen();
        return;
      }
      if (panel) panel = '';
      else if (settings) settings = false;
      else if (popup) popup = '';
      else selected = false;
    }
  }}
/>
{#snippet properties()}
  {#if current.kind === 'Button' && !redesigned}
    <label class={labelClass}>
      Page action<select class={fieldClass}
        value={current.action ?? ''}
        onchange={(e) =>
          update(part, {
            ...current,
            action: e.currentTarget.value === '' ? undefined : Number(e.currentTarget.value)
          })}
      >
        <option value="">Choose an action</option>{#each page.links as l, i (i)}<option value={i}>
            {l.label}
          </option>{/each}
      </select>
    </label>
    <button class="[.shared_&]:p-1.5 [.shared_&]:text-xs [.shared_&]:whitespace-normal" onclick={() => connect(index, current.action ?? -1, undefined, true)}>
      {current.action === undefined ? 'Add link' : 'Edit link'}
    </button>
  {:else if fills}
    <PartSource
      name={current.kind === 'Image' ? 'Image title' : 'Heading'}
      bound={current.fields?.heading}
      fields={bindable}
      save={(bound) => bindPart('heading', bound)}
    >
      <input class={fieldClass} aria-label="Heading text" value={current.heading} maxlength="240" onchange={(e) => update(part, { ...current, heading: e.currentTarget.value })} />
    </PartSource>
    {#if !['Image', 'Heading'].includes(current.kind)}<PartSource
        name="Description"
        bound={current.fields?.text}
        fields={bindable}
        save={(bound) => bindPart('text', bound)}
      >
        <textarea class={fieldClass} aria-label="Description text" rows="3" value={current.text} onchange={(e) => update(part, { ...current, text: e.currentTarget.value })}></textarea>
      </PartSource>{/if}
    <small class="block text-xs text-muted">Search engines get the title, summary and cover of each entry.</small>
  {:else if current.kind !== 'Button'}
    {#if asks('heading')}<label class={labelClass}>
      {current.kind === 'Code' ? 'Name' : current.kind === 'Image' ? 'Image title' : current.kind === 'Animated drawing' ? 'Description for screen readers' : 'Heading'}<input class={fieldClass}
        value={current.heading}
        maxlength="240"
        onchange={(e) => update(part, { ...current, heading: e.currentTarget.value })}
      />
    </label>{/if}
    {#if asks('text') && !['Image', 'Heading', 'Code'].includes(current.kind)}<label class={labelClass}>
        {current.kind === 'HTML and CSS' ? 'HTML and CSS source' : current.kind === 'Animated drawing' ? 'SVG source' : 'Description'}<textarea class="[.options_&]:w-full [.shared_&]:w-full [.work_.inspector_&]:rounded-[9px] [.work_.inspector_&]:border-line-soft [.work_.inspector_&]:bg-page [.work_.inspector_.shared_&]:max-w-full"
          rows={['HTML and CSS', 'Animated drawing'].includes(current.kind) ? 10 : 3}
          value={current.text}
          onchange={(e) => update(part, { ...current, text: e.currentTarget.value })}></textarea>
      </label>{/if}
  {/if}
  {#if current.kind === ownKind && !drawn && !opened.busy}<p class="text-sm text-muted">
      {hidden(site, current, opened.pack?.manifest) ? 'This section belongs to another theme. It stays in your draft and visitors do not see it.' : 'The theme cannot be shown now, so this section cannot be edited.'}
    </p>{/if}
  {#if drawn}<ThemeFields block={current} manifest={opened.pack!.manifest} section={drawn} save={(b) => update(part, b)} />{/if}
  {#if (redesigned || always.includes(current.kind)) && (current.kind === ownKind ? asks('buttons') : pushers.includes(current.kind))}{#key current.nodeId ?? part}<ButtonControls
        block={current}
        {page}
        pages={site.pages}
        save={(buttons) => update(part, { ...current, buttons, action: undefined })}
      />{/key}{/if}
  <WidgetSettings block={current} {page} pages={site.pages} save={(b) => update(part, b)} {media} fresh={redesigned} code={() => showDesign('Code')} {drawn} />
  {#if ['Header', 'Footer', ...always].includes(current.kind)}
    <button class="[.shared_&]:p-1.5 [.shared_&]:text-xs [.shared_&]:whitespace-normal" onclick={() => (dialog = 'share')}>
      {current.settings?.shared ? 'Update shared v' + current.settings.revision : 'Share across pages'}
    </button>
    {#if current.settings?.shared}<button class="[.shared_&]:p-1.5 [.shared_&]:text-xs [.shared_&]:whitespace-normal"
        onclick={() =>
          update(part, {
            ...current,
            settings: { ...current.settings, shared: undefined, revision: undefined }
          })}
      >
        Detach
      </button>{/if}
  {/if}
  {#if current.kind === ownKind ? asks('image') : ['Hero', 'Image', 'Logo', 'Author', 'Card', 'Video', 'YouTube', 'Vimeo', 'Map', 'Popup'].includes(current.kind)}
    {#snippet pictures()}<button class="[.shared_&]:p-1.5 [.shared_&]:text-xs [.shared_&]:whitespace-normal" onclick={() => media()}>
        Choose cover
      </button>
      {#if current.image}<button class="[.shared_&]:p-1.5 [.shared_&]:text-xs [.shared_&]:whitespace-normal" onclick={() => update(part, { ...current, image: '' })}>
          Default cover
        </button>{/if}
      {#if current.kind === 'Logo' && current.image && site.theme?.mode}<button class="[.shared_&]:p-1.5 [.shared_&]:text-xs [.shared_&]:whitespace-normal" onclick={() => media(targets.darkLogo)}>
          {current.settings?.darkImage ? 'Change dark logo' : 'Add a dark logo'}
        </button>
        {#if current.settings?.darkImage}<button class="[.shared_&]:p-1.5 [.shared_&]:text-xs [.shared_&]:whitespace-normal" onclick={() => update(part, { ...current, settings: { ...current.settings, darkImage: undefined } })}>
            Remove dark logo
          </button>{/if}{/if}{/snippet}
    {#if fills && ['Hero', 'Image'].includes(current.kind)}<PartSource
        name="Picture"
        picture
        bound={current.fields?.image}
        fields={[...new Set([page.entries!.cover, ...bindable].filter((v) => v !== undefined))]}
        save={(bound) => bindPart('image', bound)}
        children={pictures}
      />{:else}{@render pictures()}{/if}
  {/if}
  {#if !drawn}<details>
    <summary class="[.shared_&]:cursor-pointer [.shared_&]:font-semibold">Background</summary>
    <label class={labelClass}>
      Background<input class="h-9.5 w-full [.inspector_&]:h-10 [.work_.inspector_.shared_&]:max-w-full"
        type="color"
        value={current.color}
        onchange={(e) =>
          update(part, {
            ...current,
            color: e.currentTarget.value,
            settings: { ...current.settings, override: true }
          })}
      />
    </label>
    {#if site.theme}<button class="[.shared_&]:p-1.5 [.shared_&]:text-xs [.shared_&]:whitespace-normal"
        onclick={() =>
          update(part, {
            ...current,
            color: '#ffffff',
            settings: { ...current.settings, override: false }
          })}
      >
        Use theme background
      </button>{/if}
  </details>{/if}
  <details bind:open={filing}>
    <summary class="[.shared_&]:cursor-pointer [.shared_&]:font-semibold">Position and library</summary>
    <label class={labelClass}>
      Move to<select class={fieldClass}
        value={locate(page, part).r + '-' + locate(page, part).c}
        onchange={(e) => {
          const [a, b] = e.currentTarget.value.split('-').map(Number);
          insert(part, cells(page.grids)[a][b]);
        }}
      >
        {#each cells(page.grids).flat() as x (x.r + '-' + x.c)}<option value={x.r + '-' + x.c}>
            Grid {x.r + 1} · Cell {x.c + 1}
          </option>{/each}
      </select>
    </label>
    <label class={labelClass}>Template name<input class={fieldClass} maxlength="48" bind:value={widgetName} /></label>
    <button class="[.shared_&]:p-1.5 [.shared_&]:text-xs [.shared_&]:whitespace-normal" disabled={!widgetName.trim()} onclick={saveWidget}>Save to library</button>
  </details>
{/snippet}
{#snippet refresh()}
  {#if !redesigned}<div class="my-3 rounded-md bg-selected p-3.5">
      <strong>New website design</strong>
      <p class="mx-0 mt-1 mb-2.5 text-sm [.pageinfo_&]:text-sm [.pageinfo_&]:text-muted">Full-width sections, matching colors and better phone layouts. Compare it before you switch.</p>
      <button onclick={() => (dialog = 'upgrade')}>Compare designs</button>
    </div>{/if}
{/snippet}
{#snippet card(title: string, name: string, body: Snippet, close: () => void)}
  <div class="sheet fixed box-border flex w-[min(340px,calc(100vw_-_32px))] flex-col overflow-hidden rounded-lg border border-line-soft bg-panel shadow-raised" role="group" aria-label={title}>
    <div class="top flex flex-none items-center justify-between border-b border-line-soft py-2 pr-2 pl-5">
      <strong class="text-body font-semibold tracking-[-0.02em]">{title}</strong>
      <button class="grid min-h-10 w-10 place-items-center rounded-[50%] border-0 bg-transparent p-0 text-fg-2 hover:bg-page" aria-label={'Close ' + title.toLowerCase()} onclick={close}><Icon name="close" size={18} /></button>
    </div>
    <div class={[boxClass, name]}>{@render body()}</div>
    <div class="foot flex flex-none items-center justify-end border-x-0 border-t border-b-0 border-t-line-soft px-4 py-2.5"><button class="primary min-h-10 rounded-pill px-5.5 py-0" onclick={close}>Done</button></div>
  </div>
{/snippet}
{#snippet lettering()}{#key part}<DesignControls
      inline
      own={site.theme?.fonts}
      block={current}
      value={appearance}
      save={styleWidget}
      change={(b) => update(part, b)}
    />{/key}{/snippet}
{#snippet moving()}<MotionPicker
    block={current}
    save={(b) => update(part, b)}
    play={perform}
    visits={!!site.visits}
    more={() => {
      popup = '';
      showDesign('Animation');
    }}
  />{/snippet}
{#snippet toolbar()}
  {#if freeRect}<FreeHandles shape={shape(current.kind)} button={current.kind === 'Button'} />
  {:else}<Handles value={appearance} save={styleWidget} />{/if}
  <div class="floating fixed inset-auto max-w-[calc(100vw_-_32px)] [zoom:var(--inverse,1)] overflow-visible border-0 bg-transparent text-left font-sans text-control leading-[1.4] font-normal text-fg [--accent:var(--color-accent)] [--brand:var(--color-accent)] [&_:is(.options,.moves)_:is(input:not([type=checkbox],[type=color],[type=radio]),select,textarea)]:mt-1.5 [&_:is(.options,.moves)_:is(input:not([type=checkbox],[type=color],[type=radio]),select,textarea)]:box-border [&_:is(.options,.moves)_:is(input:not([type=checkbox],[type=color],[type=radio]),select,textarea)]:block [&_:is(.options,.moves)_:is(input:not([type=checkbox],[type=color],[type=radio]),select,textarea)]:min-h-11 [&_:is(.options,.moves)_:is(input:not([type=checkbox],[type=color],[type=radio]),select,textarea)]:w-full [&_:is(.options,.moves)_:is(input:not([type=checkbox],[type=color],[type=radio]),select,textarea)]:rounded-md [&_:is(.options,.moves)_:is(input:not([type=checkbox],[type=color],[type=radio]),select,textarea)]:border [&_:is(.options,.moves)_:is(input:not([type=checkbox],[type=color],[type=radio]),select,textarea)]:border-line [&_:is(.options,.moves)_:is(input:not([type=checkbox],[type=color],[type=radio]),select,textarea)]:bg-panel [&_:is(.options,.moves)_:is(input:not([type=checkbox],[type=color],[type=radio]),select,textarea)]:px-3 [&_:is(.options,.moves)_:is(input:not([type=checkbox],[type=color],[type=radio]),select,textarea)]:py-2.5 [&_:is(.options,.moves)_:is(input:not([type=checkbox],[type=color],[type=radio]),select,textarea)]:font-sans [&_:is(.options,.moves)_:is(input:not([type=checkbox],[type=color],[type=radio]),select,textarea)]:text-field [&_:is(.options,.moves)_:is(input:not([type=checkbox],[type=color],[type=radio]),select,textarea)]:leading-[1.35] [&_:is(.options,.moves)_:is(input:not([type=checkbox],[type=color],[type=radio]),select,textarea)]:font-normal [&_:is(.options,.moves)_:is(input:not([type=checkbox],[type=color],[type=radio]),select,textarea)]:text-fg [&_:is(.options,.moves)_:is(input:not([type=checkbox],[type=color],[type=radio]),select,textarea):focus-visible]:border-accent [&_:is(.options,.moves)_:is(input:not([type=checkbox],[type=color],[type=radio]),select,textarea):focus-visible]:outline-3! [&_:is(.options,.moves)_:is(input:not([type=checkbox],[type=color],[type=radio]),select,textarea):focus-visible]:outline-offset-0! [&_:is(.options,.moves)_:is(input:not([type=checkbox],[type=color],[type=radio]),select,textarea):focus-visible]:outline-accent/25! [.free:where([data-live])_&]:invisible! [&.dragging]:pointer-events-none [&.dragging]:invisible!" class:dragging={drag !== null} popover="manual" use:float>
    <div class="quick box-border flex w-max max-w-full flex-wrap items-center gap-0.5 rounded-[24px] border border-line-soft bg-panel p-1 shadow-raised" role="toolbar" aria-label={nameOf(current) + ' tools'}>
      <button
        class="relative inline-flex min-h-10 min-w-10 items-center justify-center gap-1.5 rounded-pill border-0 bg-transparent px-3.25 py-0 font-sans text-control leading-[1] font-medium whitespace-nowrap text-fg hover:not-disabled:bg-page disabled:text-meta! disabled:opacity-50 aria-expanded:bg-selected aria-expanded:text-link"
        aria-expanded={settings}
        onclick={() => {
          settings = !settings;
          popup = '';
        }}
      >
        <Icon name="settings" size={18} />Settings
      </button>
      {#if lettered.includes(current.kind) && !drawn}<button
          class="relative inline-flex min-h-10 min-w-10 items-center justify-center gap-1.5 rounded-pill border-0 bg-transparent px-3.25 py-0 font-sans text-control leading-[1] font-medium whitespace-nowrap text-fg hover:not-disabled:bg-page disabled:text-meta! disabled:opacity-50 aria-expanded:bg-selected aria-expanded:text-link [&:is(:hover,:focus-visible)]:after:pointer-events-none [&:is(:hover,:focus-visible)]:after:absolute [&:is(:hover,:focus-visible)]:after:bottom-[calc(100%_+_10px)] [&:is(:hover,:focus-visible)]:after:left-1/2 [&:is(:hover,:focus-visible)]:after:z-1 [&:is(:hover,:focus-visible)]:after:[translate:-50%] [&:is(:hover,:focus-visible)]:after:rounded-sm [&:is(:hover,:focus-visible)]:after:bg-ink-chip [&:is(:hover,:focus-visible)]:after:px-2.5 [&:is(:hover,:focus-visible)]:after:py-1.5 [&:is(:hover,:focus-visible)]:after:font-sans [&:is(:hover,:focus-visible)]:after:text-xs [&:is(:hover,:focus-visible)]:after:leading-[1.3] [&:is(:hover,:focus-visible)]:after:font-medium [&:is(:hover,:focus-visible)]:after:text-ink-text [&:is(:hover,:focus-visible)]:after:content-[attr(data-tip)]"
          aria-label="Format text"
          data-tip="Text style"
          aria-expanded={popup === 'text' && !settings}
          onclick={() => toggle('text')}
        >
          Aa
        </button>{/if}
      <button
        class="relative inline-flex min-h-10 min-w-10 items-center justify-center gap-1.5 rounded-pill border-0 bg-transparent px-3.25 py-0 font-sans text-control leading-[1] font-medium whitespace-nowrap text-fg hover:not-disabled:bg-page disabled:text-meta! disabled:opacity-50 aria-expanded:bg-selected aria-expanded:text-link [&.used]:before:size-1.5 [&.used]:before:rounded-[50%] [&.used]:before:bg-accent"
        class:used={!!current.motions}
        aria-expanded={popup === 'motion' && !settings}
        onclick={() => toggle('motion')}
      >
        Animate
      </button>
      {#if current.kind !== 'Code'}<button
          class="relative inline-flex min-h-10 min-w-10 items-center justify-center gap-1.5 rounded-pill border-0 bg-transparent px-3.25 py-0 font-sans text-control leading-[1] font-medium whitespace-nowrap text-fg hover:not-disabled:bg-page disabled:text-meta! disabled:opacity-50 aria-pressed:bg-selected aria-pressed:text-link [&.used]:before:size-1.5 [&.used]:before:rounded-[50%] [&.used]:before:bg-accent"
          class:used={!!current.events}
          aria-pressed={inspector && tab === 'Actions'}
          onclick={() => showDesign('Actions')}
        >
          Actions
        </button>{/if}
      <button
        class="relative inline-flex min-h-10 min-w-10 items-center justify-center gap-1.5 rounded-pill border-0 bg-transparent px-3.25 py-0 font-sans text-control leading-[1] font-medium whitespace-nowrap text-fg hover:not-disabled:bg-page disabled:text-meta! disabled:opacity-50 aria-pressed:bg-selected aria-pressed:text-link [&.used]:before:size-1.5 [&.used]:before:rounded-[50%] [&.used]:before:bg-accent"
        class:used={!!current.code}
        aria-pressed={inspector && tab === 'Code'}
        onclick={() => showDesign('Code')}
      >
        Code
      </button>
      <button class="relative inline-flex min-h-10 min-w-10 items-center justify-center gap-1.5 rounded-pill border-0 bg-transparent px-3.25 py-0 font-sans text-control leading-[1] font-medium whitespace-nowrap text-fg hover:not-disabled:bg-page disabled:text-meta disabled:opacity-50 [&:is(:hover,:focus-visible)]:after:pointer-events-none [&:is(:hover,:focus-visible)]:after:absolute [&:is(:hover,:focus-visible)]:after:bottom-[calc(100%_+_10px)] [&:is(:hover,:focus-visible)]:after:left-1/2 [&:is(:hover,:focus-visible)]:after:z-1 [&:is(:hover,:focus-visible)]:after:[translate:-50%] [&:is(:hover,:focus-visible)]:after:rounded-sm [&:is(:hover,:focus-visible)]:after:bg-ink-chip [&:is(:hover,:focus-visible)]:after:px-2.5 [&:is(:hover,:focus-visible)]:after:py-1.5 [&:is(:hover,:focus-visible)]:after:font-sans [&:is(:hover,:focus-visible)]:after:text-xs [&:is(:hover,:focus-visible)]:after:leading-[1.3] [&:is(:hover,:focus-visible)]:after:font-medium [&:is(:hover,:focus-visible)]:after:text-ink-text [&:is(:hover,:focus-visible)]:after:content-[attr(data-tip)]" aria-label="Design selected widget" data-tip="Colors, sizes and spacing" onclick={() => showDesign()}>
        Design
      </button>
      <button class="relative inline-flex min-h-10 min-w-10 items-center justify-center gap-1.5 rounded-pill border-0 bg-transparent px-3.25 py-0 font-sans text-control leading-[1] font-medium whitespace-nowrap text-fg hover:not-disabled:bg-page disabled:text-meta disabled:opacity-50" onclick={ask}><Icon name="spark" size={18} />AI</button>
      {#if freeRect}<button
          class={[buttonClass, 'px-3.25! aria-pressed:bg-selected aria-pressed:text-link']}
          aria-pressed={!!freeRect.over}
          data-tip={freeRect.over ? 'Stays attached to what is under it' : 'Let it sit on top of others'}
          onclick={overlap}
        >
          Overlap
        </button>{/if}
      <span class="mx-1 h-5.5 w-px bg-line"></span>
      {#if mode !== 'C'}
        <button class={buttonClass} aria-label="Move up" data-tip="Move up" disabled={!part} onclick={() => move(part, part - 1)}>
          <Icon name="chevron-up" size={18} />
        </button>
        <button class={buttonClass}
          aria-label="Move down"
          data-tip="Move down"
          disabled={part === page.blocks.length - 1}
          onclick={() => move(part, part + 1)}
        >
          <Icon name="chevron-down" size={18} />
        </button>
        <button class={buttonClass}
          aria-label="Copy"
          data-tip="Make a copy below"
          onclick={copy}
        >
          <Icon name="duplicate" size={18} />
        </button>
      {/if}
      <button class={buttonClass}
        aria-label="Remove element"
        data-tip="Remove"
        disabled={page.blocks.length === 1}
        onclick={() => {
          change((s) => remove(s.pages[index], part));
          selected = settings = false;
          popup = '';
        }}
      >
        <Icon name="delete" size={18} />
      </button>
      <button class={buttonClass} aria-label="Close toolbar" data-tip="Close" onclick={() => (selected = settings = false)}>
        <Icon name="close" size={18} />
      </button>
    </div>
    {#if settings}{@render card(nameOf(current) + ' settings', 'options', properties, () => (settings = false))}
    {:else if popup === 'text' && lettered.includes(current.kind) && !drawn}{@render card(
        'Text style',
        'types',
        lettering,
        () => (popup = '')
      )}
    {:else if popup === 'motion'}{@render card('Animate', 'moves', moving, () => (popup = ''))}{/if}
  </div>
{/snippet}
{#snippet freeform(r: number)}
  {@const node = layoutRows[r]}
  {#if node?.grid.free}<FreeTools
      row={r}
      free={node.grid.free}
      blocks={page.blocks.slice(node.start, node.start + node.size)}
      first={node.start}
      gap={node.grid.gap}
      chosen={cell.r === r}
      {snap}
      {columns}
      dragged={drag}
      items={page.blocks}
      save={(a) => {
        arrangeRow(r, a);
        drag = null;
      }}
      pick={() => {
        pick(node.group[0]);
        inspector = true;
        tab = 'Layout';
      }}
      widgets={() => {
        pick(node.group[0]);
        tab = 'Widgets';
        inspector = true;
        panel = 'style';
      }}
    />{/if}
{/snippet}
{#snippet append()}
  <AddContent
    add={appendRow}
    templates={() => {
      const last = layoutRows.filter((n) => n.siblings === page.grids)[ending() - 1];
      if (last) pick(last.group[0]);
      dialog = 'templates';
    }}
  />
{/snippet}

<div class="studio flex h-dvh flex-col bg-page text-control [--button-radius:10px] [--control-min:40px]" class:wideview={wide}>
  <header class="flex flex-wrap items-center gap-3 border-b border-line-soft bg-panel px-4.5 py-3">
    <button class="border-0 bg-transparent px-3 py-1.5 text-[26px] leading-[1] text-fg" disabled={saving} onclick={exit} aria-label="Back to websites"><Icon name="chevron-left" size={22} /></button>
    {#if view === 'editor'}<button class="max-[920px]:px-1.5 max-[920px]:py-1.75 max-[920px]:text-xs"
        onclick={() => {
          view = 'board';
          part = 0;
          r = c = 0;
          selected = settings = false;
          panel = '';
        }}
      >
        <Icon name="chevron-left" size={16} />Map
      </button>{/if}
    {#if view === 'editor'}<b class="truncate max-[920px]:hidden">{name}</b><select
        class="w-auto max-w-36.25"
        aria-label="Current page"
        value={index}
        onchange={(e) => edit(+e.currentTarget.value)}
      >
        {#each site.pages as item, i (item.id)}<option value={i}>{item.name}</option>{/each}
      </select>{:else}<b class="truncate max-[920px]:hidden">{view === 'test' ? page.name : name}</b>{/if}
    {#if view === 'publish' && badge.text}<span class={[boxClass, 'tag ' + badge.tone]}>{badge.text}</span>{/if}
    <small class="block text-xs text-muted max-[920px]:hidden" role="status">
      {saving
        ? 'Saving…'
        : dirty
          ? 'Unsaved'
          : pending
            ? savedAt
              ? 'Saved ' + savedAt
              : 'Draft saved'
            : 'Saved'}
    </small>
    <div class="actions ml-auto flex flex-wrap items-center gap-2 max-[920px]:gap-0.75 max-[600px]:max-w-full max-[600px]:flex-nowrap max-[600px]:overflow-x-auto max-[600px]:pb-1.25">
      {#if view === 'test'}
        <button class={buttonClass2}
          onclick={() => {
            index = start;
            view = origin;
          }}
        >
          Exit preview
        </button>
      {:else if view === 'publish' || view === 'answers'}
        <ThemeToggle />
        {#if dirty}<button class={buttonClass2} disabled={busy || saving || publishing} onclick={save}>Save draft</button>{/if}
        <button class={buttonClass2} disabled={busy || publishing} onclick={test}>Test flow</button>
      {:else}
        <button class={buttonClass2} disabled={!past.length || busy} onclick={() => undo()} aria-label="Undo"><Icon name="undo" size={18} /></button>
        <button class={buttonClass2} disabled={!future.length || busy} onclick={() => undo(true)} aria-label="Redo"><span class="block transform-[scaleX(-1)]"><Icon name="undo" size={18} /></span></button>
        <ThemeToggle />
        {#if loaded}<label class="flex items-center gap-1.25 max-[920px]:text-[11px] max-[600px]:shrink-0">
            <input
              type="checkbox"
              disabled={saving || busy}
              checked={auto}
              onchange={(e) => {
                auto = e.currentTarget.checked;
                autosaveError = '';
              }}
            />Autosave
          </label>{/if}
        <button class={buttonClass2} disabled={busy} onclick={() => (dialog = 'checks')}>Checks</button>
        {#if loaded}<button class={buttonClass2} disabled={busy || saving} onclick={showHistory}>History</button>{/if}
        {#if loaded}<button class={buttonClass2}
            disabled={busy || saving}
            onclick={() => {
              auto = false;
              environment = true;
            }}
          >
            Preview
          </button>{/if}
        <button class={buttonClass2} disabled={busy} onclick={test}>Test flow</button>
        {#if dirty}<button class={buttonClass2} disabled={busy || saving} onclick={save}>Save draft</button>{/if}
        <button class={['primary', buttonClass2]} disabled={busy || saving} onclick={openPublish}>Publish</button>
      {/if}
    </div>
  </header>
  {#if autosaveError}<div class="bg-page px-4 py-1.5 text-danger-fg" role="alert">
      Autosave paused. {autosaveError} Your changes are still on the canvas.
    </div>{/if}
  {#if error && !dialog}<div class="bg-page px-4 py-1.5 text-danger-fg" role="alert">
      {error}<button onclick={() => (error = '')}>Dismiss</button>
    </div>{/if}
  {#if busy || notice}<div class="bg-page px-4 py-1.5" role="status">{busy ? 'Working…' : notice}</div>{/if}
  {#if view === 'publish' || view === 'connections' || view === 'answers'}<nav class="views flex gap-0.5 overflow-x-auto border-b border-line-soft bg-panel px-5.25 py-2 max-[600px]:px-2 max-[600px]:[&_button]:px-2.5" aria-label="Website Studio">
      <button class={viewClass} disabled={publishing} onclick={() => (view = 'board')}>Storyboard</button>
      <button class={viewClass} disabled={publishing} onclick={() => edit(index)}>Editor</button>
      <button class={viewClass} aria-pressed={view === 'connections'} disabled={publishing} onclick={() => {
          trying = false;
          view = 'connections';
        }}>Connections</button>
      {#if hasForms(site)}<button class={viewClass} aria-pressed={view === 'answers'} disabled={publishing} onclick={() => (view = 'answers')}>Answers</button>{/if}
      <button class={viewClass} aria-pressed={view === 'publish'} disabled={busy || saving} onclick={openPublish}>Publish</button>
    </nav>{/if}
  <div inert={busy} class="relative min-h-0 flex-1 overflow-hidden [background-image:radial-gradient(_color-mix(in_srgb,var(--color-muted)_23%,transparent)_1px,transparent_1px_)] [background-size:17px_17px]">
    {#if view === 'answers'}<Answers {site} {name} first={answers} />
    {:else if view === 'publish'}
      <Publish
        {site}
        {name}
        {loaded}
        {store}
        {approve}
        {change}
        undo={() => {
          undo();
          notice = '';
        }}
        openSearch={() => (dialog = 'seo')}
        chooseIcon={() => media(targets.appIcon)}
        openChecks={() => (dialog = 'checks')}
        openPart={(id, node) => {
          edit(Math.max(0, site.pages.findIndex((p) => p.id === id)));
          const i = page.blocks.findIndex((b) => node && b.nodeId === node);
          if (i < 0) return;
          choose(i);
          showDesign();
          void tick().then(() => document.querySelector('.canvas section.active')?.scrollIntoView({ block: 'center' }));
        }}
        bind:working={publishing}
        bind:badge
      />
    {:else if view === 'connections'}<Connections
        {site}
        {change}
        id={loaded?.id ?? ''}
        open={openElement}
        trying={trying ? page.path : ''}
        back={() => {
          trying = false;
          view = 'editor';
        }}
      />
    {:else if view === 'board'}
      <Board
        {site}
        current={index}
        show={filled}
        {notes}
        pick={(i) => (index = i)}
        open={edit}
        settings={openPage}
        {connect}
        {arrange}
        move={(i, x, y) =>
          change((s) => {
            s.pages[i].x = x;
            s.pages[i].y = y;
          })}
      />
      <div class="bar pointer-events-auto absolute inset-x-0 top-0 bottom-auto flex h-14 items-center gap-2 overflow-x-auto overflow-y-hidden border-b border-line-soft bg-panel px-4 py-2 max-[920px]:gap-1 max-[600px]:gap-1">
        <button class="pointer-events-auto border-transparent bg-accent whitespace-nowrap text-white max-[920px]:px-1.5 max-[920px]:py-1.75 max-[920px]:text-xs" aria-pressed="true" onclick={() => (index = 0)}>Storyboard</button>
        <button class={buttonClass3} onclick={() => edit(index)}>Editor</button>
        <button class={buttonClass3}
          onclick={() => {
            trying = false;
            view = 'connections';
          }}
        >
          Connections
        </button>
        {#if hasForms(site)}<button class={buttonClass3} disabled={busy || saving} onclick={() => (view = 'answers')}>Answers</button>{/if}
        <button class={buttonClass3} disabled={busy || saving} onclick={openPublish}>Publish</button>
        <Engine engine={site.engine} needed={contents} theme={site.package?.name} button={buttonClass3 + ' ml-auto'} disabled={busy || saving} save={(engine) => change((s) => (s.engine = engine))} />
        <select class="pointer-events-auto w-auto max-w-42.5 min-w-0 max-[950px]:min-w-20" aria-label="Current page" bind:value={index}>
          {#each site.pages as p, i (p.id)}<option value={i}>{p.name}</option>{/each}
        </select>
        <button class={buttonClass3} onclick={() => (boardAI = !boardAI)} aria-expanded={boardAI}><Icon name="spark" size={16} />Ask AI</button>
        <button class={buttonClass3} onclick={() => openPage()}><Icon name="add" size={16} />Page</button>
      </div>
      <aside class="pageinfo absolute top-14 right-0 bottom-0 left-auto w-70.5 overflow-auto border-y-0 border-r-0 border-l border-l-line-soft bg-panel p-5.25 text-control wrap-anywhere max-[950px]:hidden max-[920px]:hidden">
        <small class="block text-sm text-muted">{page.entries ? 'Content page' : 'Page ' + (index + 1) + ' of ' + site.pages.length}</small>
        <h2 class="mx-0 mt-0.5 mb-5 text-lg">{page.name}</h2>
        <label class="my-3 block">
          Page name<input class="mt-1.75 w-full"
            value={page.name}
            maxlength="64"
            onchange={(e) => {
              const v = e.currentTarget.value.trim();
              if (!v) {
                e.currentTarget.value = page.name;
                return;
              }
              if (v !== page.name)
                change((s) => {
                  const target = s.pages[index];
                  for (const p of s.pages)
                    for (const l of p.links) if (l.to === target.id && l.label === target.name) l.label = v;
                  target.name = v;
                });
            }}
          />
        </label>
        {#if page.entries}<ContentInfo
            {page}
            pages={site.pages}
            count={shelf.stock[page.id] && survey(site, shelf.stock).counts.find((c) => c.page.id === page.id)?.entries}
            error={shelf.failed[page.id]}
            edit={() => edit(index)}
            change={() => (dialog = 'content')}
            refresh={() => shelf.load(site, true)}
          />
        {:else}<button class={['primary', buttonClass4]} onclick={() => edit(index)}>Edit page</button>{/if}
        {@render refresh()}
        <hr class={hrClass} />
        <strong>Navigation links</strong>
        <p class="text-sm text-muted">Choose which pages this page links to.</p>
        {#each site.pages as q, i (q.id)}
          <label class="my-3 flex items-center gap-2.5">
            <input class="size-4 flex-none accent-accent"
              type="checkbox"
              disabled={i === index}
              checked={page.links.some((l) => l.to === q.id)}
              onchange={(e) => {
                toggleLink(i);
                e.currentTarget.checked = page.links.some((l) => l.to === q.id);
              }}
            />{q.name}{i === index ? ' (current)' : ''}
          </label>
        {/each}
        <hr class={hrClass} />
        <strong>Edit connections</strong>
        {#each page.links as l, j (j)}<button class="mx-0 my-1.25 w-full justify-start border-0 text-left text-sm wrap-anywhere whitespace-normal" onclick={() => connect(index, j)}>
            <Icon name="link" size={16} />{l.label}
          </button>{/each}
        <button class={buttonClass4} onclick={() => connect(index)}>Connect</button>
        <hr class={hrClass} />
        <button class={buttonClass4} onclick={() => openPage()}><Icon name="add" size={16} />Add page</button>
        <button class={buttonClass4} onclick={() => (dialog = 'seo')}>Search and sharing</button>
        <p class="text-sm text-muted">Drag a page to move it. Drag its + handle to another page to connect them.</p>
      </aside>
      {#if boardAI}<div class="pointer-events-none absolute top-14 right-70.5 bottom-0 left-0 max-[950px]:right-0 [&_.agent]:pointer-events-auto [&_.agent]:bottom-19">
          <Assistant {site} scope={null} {apply} add={() => openPage()} />
        </div>{/if}
    {:else if view === 'editor'}
      <div class="work grid h-full grid-cols-[228px_minmax(0,1fr)_278px] max-[920px]:block min-[920px]:relative min-[920px]:box-border min-[920px]:pl-11.5 [&.collapsed]:grid-cols-[minmax(0,1fr)_278px] [&.expanded]:grid-cols-[228px_minmax(0,1fr)] [&.expanded.collapsed]:grid-cols-1 [.wideview_&]:block min-[920px]:[.wideview_&]:p-0" class:collapsed={!layers} class:expanded={!inspector}>
        <nav class="rail hidden min-[920px]:absolute min-[920px]:inset-y-0 min-[920px]:left-0 min-[920px]:flex min-[920px]:w-11.5 min-[920px]:flex-col min-[920px]:items-center min-[920px]:gap-2 min-[920px]:bg-panel min-[920px]:pt-3 min-[920px]:[.wideview_&]:hidden" aria-label="Studio shortcuts">
          <button class={buttonClass5}
            title="Layers"
            aria-label="Toggle layers"
            aria-pressed={layers}
            onclick={() => (layers = !layers)}
          >
            <Icon name="collections" size={18} />
          </button>
          {#each rail as [tool, icon] (tool)}<button class={buttonClass5}
              title={tool}
              aria-label={'Open ' + tool}
              aria-pressed={inspector && tab === tool}
              onclick={() => {
                showDesign();
                tab = tool;
              }}
            >
              <Icon name={icon} size={18} />
            </button>{/each}
          <button class="min-[920px]:size-9 min-[920px]:border-0 min-[920px]:p-1 min-[920px]:text-card" title="Assistant" aria-label="Open assistant" onclick={ask}><Icon name="spark" size={18} /></button>
        </nav>
        {#if layers || panel === 'layers'}
          <aside class="pages overflow-auto border border-line-soft bg-panel p-4 max-[920px]:hidden max-[920px]:[&.open]:absolute max-[920px]:[&.open]:inset-x-0 max-[920px]:[&.open]:top-[12%] max-[920px]:[&.open]:bottom-0 max-[920px]:[&.open]:z-16 max-[920px]:[&.open]:block max-[920px]:[&.open]:flex-col max-[920px]:[&.open]:shadow-raised [.wideview_.work_&]:hidden [.wideview_.work_&]:[&.open]:absolute [.wideview_.work_&]:[&.open]:inset-y-0 [.wideview_.work_&]:[&.open]:right-auto [.wideview_.work_&]:[&.open]:left-0 [.wideview_.work_&]:[&.open]:z-18 [.wideview_.work_&]:[&.open]:block [.wideview_.work_&]:[&.open]:w-[min(320px,95vw)]" class:open={panel === 'layers'}>
            <button class={mobileClass} onclick={() => (panel = '')}>Close</button>
            <div class="flex items-center justify-between gap-1.25">
              <strong>Pages</strong><button aria-label="Add page" onclick={() => openPage()}><Icon name="add" size={16} /></button>
            </div>
            {#each site.pages as item, i (item.id)}
              <button class="mx-0 my-1.25 w-full border-transparent text-left text-sm wrap-anywhere whitespace-normal hover:bg-page aria-pressed:bg-selected aria-pressed:text-link" aria-pressed={i === index} onclick={() => edit(i)}>{item.name}</button>
            {/each}
            <button
              class="primary mx-0 my-4 w-full p-2.5 text-sm wrap-anywhere whitespace-normal"
              onclick={() => {
                showDesign();
                tab = 'Widgets';
                if (matchMedia('(max-width:920px)').matches) panel = 'style';
              }}
            >
              <Icon name="add" size={16} />Browse widgets
            </button>
            <hr class={hrClass2} />
            <strong>Layers</strong>
            {#snippet branches(pos: number)}
              {@const node = layoutRows[pos]}
              <details open class="mt-2.5 mr-0 mb-0 ml-1 border-l border-line pl-1.5 max-[600px]:[.actions>&]:shrink-0 [.bar>&]:pointer-events-auto">
                <summary class="cursor-pointer p-1.5 text-left text-sm text-muted max-[600px]:[.actions>&]:shrink-0 [.bar>&]:pointer-events-auto [.shared_&]:cursor-pointer [.shared_&]:font-semibold">
                  {mode === 'C'
                    ? 'Grid ' + (pos + 1) + ' · ' + node.grid.spans.join(' / ')
                    : node.group.length > 1
                      ? node.group.length + ' columns'
                      : node.grid.free
                        ? 'Freeform row'
                        : (page.blocks[node.start]?.kind ?? 'Empty section')}
                </summary>
                {#each node.group as slot (slot.c)}
                  {#if node.group.length > 1 || !slot.count}<button
                      class="border-0 px-1.5 py-1 text-left text-sm text-muted [.actions_&]:px-2.75! [.actions_&]:py-2.25! [.actions_&]:text-sm! max-[600px]:[.actions>&]:shrink-0 [.bar_&]:whitespace-nowrap max-[920px]:[.bar_&]:px-1.5! max-[920px]:[.bar_&]:py-1.75! max-[920px]:[.bar_&]:text-xs! [.bar>&]:pointer-events-auto [.designer_&]:text-sm! [.designer>&]:absolute! [.designer>&]:top-2.5 [.designer>&]:right-2.5 [.designer>&]:px-2.25! [.designer>&]:py-0.75! [.foot_&]:min-h-10 [.foot_&]:rounded-pill! [.foot_&]:px-5.5! [.foot_&]:py-0! [.guide_&]:text-left [.guide_&]:text-sm! [.layer_&]:border-0 [.layer_&]:bg-transparent [.layer_&]:p-1! [.layer_&]:text-sm! [.layer_&]:first:mr-auto [.layer_&]:first:min-w-0! [.layer_&]:first:cursor-grab [.layer_&]:first:truncate [.layer_&]:first:text-left [.layer_&]:first:wrap-anywhere [.quick_&]:relative [.quick_&]:inline-flex [.quick_&]:min-h-10 [.quick_&]:min-w-10 [.quick_&]:items-center [.quick_&]:justify-center [.quick_&]:gap-1.5 [.quick_&]:rounded-pill [.quick_&]:border-0 [.quick_&]:bg-transparent [.quick_&]:p-0! [.quick_&]:font-sans [.quick_&]:text-control! [.quick_&]:leading-[1] [.quick_&]:font-medium [.quick_&]:whitespace-nowrap [.quick_&]:text-fg [.quick_&]:not-italic! [.quick_&]:hover:not-disabled:bg-page! [.quick_&]:disabled:text-meta! [.quick_&]:disabled:opacity-50 min-[920px]:[.rail_&]:size-9! min-[920px]:[.rail_&]:border-0 min-[920px]:[.rail_&]:p-1! min-[920px]:[.rail_&]:text-card! [.shared_&]:p-1.5! [.shared_&]:text-xs! [.shared_&]:whitespace-normal! [.studio_.actions_&]:rounded-pill! [.tabs_&]:px-0.75 [.tabs_&]:py-2.25 [.tabs_&]:text-xs! [.tiles_&]:px-0.75 [.tiles_&]:py-2.25 [.tiles_&]:text-sm [.tools_&]:p-1.5! [.tools_&]:text-xs! max-[920px]:[.tools_&]:px-1.5! max-[920px]:[.tools_&]:py-1.75! max-[920px]:[.tools_&]:text-xs! [.top_&]:grid! [.top_&]:min-h-10 [.top_&]:w-10 [.top_&]:place-items-center! [.top_&]:rounded-[50%]! [.top_&]:border-0 [.top_&]:bg-transparent [.top_&]:p-0 [.top_&]:text-fg-2! [.top_&]:hover:bg-page! [.views_&]:rounded-pill! [.views_&]:border-transparent! [.views_&]:bg-transparent [.work_.guide_&]:hover:bg-page! [.work_.tabs_&]:border-0 [.work_.tabs_&]:bg-transparent! [.work_.tabs_&]:p-2! [.work_.tabs_&]:text-sm! [.work_.tabs_&]:text-fg! [.work_.tools_&]:rounded-[10px]! [.zoomtools_&]:border-0 [.zoomtools_&]:p-1.75! [.zoomtools_&]:text-sm! max-[920px]:[.zoomtools_&]:p-1.25! [aside>&]:mx-0 [aside>&]:my-1.25 [aside>&]:w-full [aside>&]:wrap-anywhere [aside>&]:whitespace-normal"
                      onclick={() => {
                        pick(slot);
                        panel = 'style';
                        inspector = true;
                        tab = 'Widgets';
                      }}
                    >
                      Column {slot.c + 1}
                      {slot.count ? '' : '· Add widget'}
                    </button>{/if}
                  {#each page.blocks.slice(slot.start, slot.start + slot.count) as b, k (k)}
                    {@const i = slot.start + k}
                    <div data-agent-layer={b.nodeId??'legacy-'+i} class="layer my-1.5 flex items-center gap-2 rounded-sm border border-line p-0.75 [&.chosen]:border-accent [&.chosen]:bg-page max-[600px]:[.actions>&]:shrink-0 [.bar>&]:pointer-events-auto [.compare>&]:min-w-0 [.compare>&]:flex-1" class:chosen={selected && part === i}>
                      <button class="border-0 bg-transparent p-1 text-sm first:mr-auto first:min-w-0! first:cursor-grab first:truncate first:text-left first:wrap-anywhere [.actions_&]:px-2.75! [.actions_&]:py-2.25! [.actions_&]:text-sm! max-[600px]:[.actions>&]:shrink-0 [.bar_&]:whitespace-nowrap max-[920px]:[.bar_&]:px-1.5! max-[920px]:[.bar_&]:py-1.75! max-[920px]:[.bar_&]:text-xs! [.bar>&]:pointer-events-auto [.designer_&]:text-sm! [.designer>&]:absolute! [.designer>&]:top-2.5 [.designer>&]:right-2.5 [.designer>&]:px-2.25! [.designer>&]:py-0.75! [.foot_&]:min-h-10 [.foot_&]:rounded-pill! [.guide_&]:text-left [.guide_&]:text-sm [.quick_&]:relative [.quick_&]:inline-flex [.quick_&]:min-h-10 [.quick_&]:min-w-10 [.quick_&]:items-center [.quick_&]:justify-center [.quick_&]:gap-1.5 [.quick_&]:rounded-pill [.quick_&]:font-sans [.quick_&]:leading-[1] [.quick_&]:font-medium [.quick_&]:whitespace-nowrap [.quick_&]:text-fg [.quick_&]:not-italic [.quick_&]:hover:not-disabled:bg-page [.quick_&]:disabled:text-meta [.quick_&]:disabled:opacity-50 min-[920px]:[.rail_&]:size-9! min-[920px]:[.rail_&]:border-0 min-[920px]:[.rail_&]:p-1! min-[920px]:[.rail_&]:text-card! [.shared_&]:p-1.5! [.shared_&]:text-xs! [.shared_&]:whitespace-normal [.studio_.actions_&]:rounded-pill [.tiles_&]:cursor-grab [.tools_&]:p-1.5 [.tools_&]:text-xs max-[920px]:[.tools_&]:px-1.5! max-[920px]:[.tools_&]:py-1.75! max-[920px]:[.tools_&]:text-xs! [.top_&]:grid [.top_&]:min-h-10 [.top_&]:w-10 [.top_&]:place-items-center [.top_&]:rounded-[50%] [.top_&]:text-fg-2 [.top_&]:hover:bg-page [.views_&]:rounded-pill [.work_.guide_&]:hover:bg-page [.work_.tabs_&]:border-0 [.work_.tabs_&]:bg-transparent [.work_.tabs_&]:p-2! [.work_.tabs_&]:text-sm! [.work_.tabs_&]:text-fg [.work_.tools_&]:rounded-[10px]! [.zoomtools_&]:border-0 [.zoomtools_&]:p-1.75! [.zoomtools_&]:text-sm! max-[920px]:[.zoomtools_&]:p-1.25! [aside>&]:mx-0 [aside>&]:my-1.25 [aside>&]:w-full [aside>&]:wrap-anywhere [aside>&]:whitespace-normal"
                        draggable="true"
                        ondragstart={(e) => beginDrag(e, i)}
                        ondragover={(e) => e.preventDefault()}
                        ondrop={(e) => {
                          e.preventDefault();
                          if (typeof drag === 'number') move(drag, i);
                          drag = null;
                        }}
                        onclick={() => {
                          focusPart(i);
                          panel = '';
                        }}
                      >
                        <span class="max-[600px]:[.actions>&]:shrink-0 [.bar>&]:pointer-events-auto" title={b.heading}>{nameOf(b)} · {b.heading.slice(0, 18)}</span>
                      </button>
                      <button class={buttonClass6}
                        aria-label={'Move section ' + (i + 1) + ' up'}
                        disabled={!i}
                        onclick={() => move(i, i - 1)}
                      >
                        <Icon name="chevron-up" size={16} />
                      </button>
                      <button class={buttonClass6}
                        aria-label={'Move section ' + (i + 1) + ' down'}
                        disabled={i === page.blocks.length - 1}
                        onclick={() => move(i, i + 1)}
                      >
                        <Icon name="chevron-down" size={16} />
                      </button>
                    </div>
                  {/each}
                  {#each slot.children as child (child)}{@render branches(child)}{/each}
                {/each}
              </details>
            {/snippet}
            {#each layoutRows as node, pos (pos)}
              {#if node.siblings === page.grids}{@render branches(pos)}{/if}
            {/each}
          </aside>
        {/if}
        <div class="canvas h-full overflow-auto [background-image:radial-gradient(_color-mix(in_srgb,var(--color-muted)_23%,transparent)_1px,transparent_1px_)] [background-size:17px_17px] px-6 pb-20 max-[920px]:px-2 max-[920px]:pt-0 max-[920px]:pb-20">
          <div class="tools sticky top-0 z-10 flex flex-wrap items-center justify-center gap-1 bg-page py-3.5">
            <button class={buttonClass7} onclick={() => (dialog = 'templates')}>Templates</button>
            <button class={buttonClass8}
              aria-label="Pages and layers"
              aria-pressed={layers}
              onclick={() => {
                if (wide || matchMedia('(max-width:920px)').matches) panel = 'layers';
                else layers = !layers;
              }}
            >
              <Icon name="collections" size={16} />
            </button>
            <label class="flex items-center gap-1.5 p-0 text-[length:0]">
              Editing tools<select class="max-w-32.5 p-1.5 text-xs"
                bind:value={mode}
                onchange={(e) => {
                  settings = false;
                  layers = e.currentTarget.value !== 'B';
                  inspector = true;
                  panel = '';
                }}
              >
                <option value="A">A · Visual Studio</option><option value="B">
                  B · Guided Builder
                </option><option value="C"> C · Advanced Designer </option>
              </select>
            </label>

            <button class={buttonClass7} onclick={() => (dialog = 'section')}><Icon name="add" size={16} />Section</button>
            {#each previews as option (option.name)}<button class={buttonClass8}
                aria-pressed={option.width ? extra === option : !extra && device === option.device}
                title={option.hint}
                onclick={() => show(option)}
              >
                {option.name}
              </button>{/each}
            <button class={buttonClass8}
              aria-label="Toggle inspector"
              aria-pressed={inspector}
              onclick={() => {
                if (wide || matchMedia('(max-width:920px)').matches) panel = 'style';
                else inspector = !inspector;
              }}
            >
              ☷
            </button>
          </div>
          {#if page.entries}
            {@const list = shelf.stock[page.id]}
            {@const entry = shelf.entry(page)}
            <div class="mx-auto mb-3.5 flex w-fit max-w-full items-center gap-2 rounded-[14px] border border-line-soft bg-panel py-1.5 pr-1.5 pl-4 text-sm shadow-card" role="group" aria-label="Entry on the canvas">
              {#if entry && list}
                <span class="flex-none text-muted max-[600px]:hidden">Shown with</span>
                <b class="min-w-0 truncate font-label">{entry.title}</b>
                <span class="flex-none text-muted">{(list.indexOf(entry) + 1).toLocaleString('en')} of {list.length.toLocaleString('en')}</span>
                <button class="grid size-9 min-h-9 flex-none place-items-center rounded-full border-0 bg-transparent p-0 hover:bg-page" aria-label="Previous entry" onclick={() => shelf.step(page, -1)}><Icon name="chevron-left" size={18} /></button>
                <button class="grid size-9 min-h-9 flex-none place-items-center rounded-full border-0 bg-transparent p-0 hover:bg-page" aria-label="Next entry" onclick={() => shelf.step(page, 1)}><Icon name="chevron-right" size={18} /></button>
              {:else}<span class="py-1.5 pr-2.5 text-muted">{shelf.failed[page.id] || (list ? 'No published entries yet. The page shows its design.' : 'Loading entries…')}</span>{/if}
            </div>
          {/if}
          <div class="min-w-0" bind:clientWidth={available} inert={previewsOnCanvas.length>0}>
            <div
              class="m-auto"
              style:zoom={scale}
              style:width={(fit || nativeWidth
                ? deviceWidth
                : Math.min(available || deviceWidth, deviceWidth)) + 'px'}
              style:--inverse={1 / scale}
            >
              <Page
                theme={site.theme}
                page={liveCanvas}
                {index}
                advanced={mode === 'C'}
                dragging={drag !== null}
                active={selected && !previewsOnCanvas.length ? part : -1}
                select={choose}
                {toolbar}
                {append}
                {freeform}
                {adjust}
                pick={(x) => {
                  pick(x);
                  if (!x.count && !x.children.length) {
                    tab = 'Widgets';
                    inspector = true;
                    panel = 'style';
                  }
                }}
                start={beginDrag}
                {drop}
                target={cell.r + '-' + cell.c}
                update={typed}
                {device}
                sideways={extra?.sideways}
                editLink={(i) => connect(index, i)}
              />
            </div>
          </div>
          <div class="pointer-events-none sticky bottom-3 left-0 z-8 mt-5 flex items-center justify-between gap-1.25 [&.obscured]:invisible" class:obscured={settings || drag !== null}>
            <div class="zoomtools pointer-events-auto flex gap-0.5 rounded-[14px] border border-line bg-panel p-1 shadow-card">
              <button class={buttonClass9}
                aria-pressed={!layers && !inspector}
                onclick={() => {
                  layers = inspector = !layers && !inspector;
                  panel = '';
                  settings = false;
                }}
              >
                Focus
              </button>
              <button class="border-0 p-1.75 text-sm max-[920px]:p-1.25" aria-label="Zoom out" disabled={scale <= 0.25} onclick={() => resizeView(-10)}>
                −
              </button>
              <button class="border-0 p-1.75 text-sm max-[920px]:p-1.25"
                aria-label="Reset zoom"
                onclick={() => {
                  nativeWidth = false;
                  zoom = 100;
                  fit = false;
                }}
              >
                {Math.round(scale * 100)}%
              </button>
              <button class="border-0 p-1.75 text-sm max-[920px]:p-1.25" aria-label="Zoom in" disabled={scale >= 2} onclick={() => resizeView(10)}><Icon name="add" size={16} /></button>
              <button class={buttonClass9} aria-pressed={fit} onclick={() => (fit = true)}>Fit</button>
              <button class="border-0 p-1.75 text-sm max-[920px]:p-1.25"
                aria-label={wide ? 'Exit fullscreen' : 'Fullscreen'}
                title={wide ? 'Exit fullscreen' : 'Fullscreen'}
                onclick={toggleScreen}
              >
                {wide ? '↙' : '⛶'}
              </button>
            </div>
          </div>
        </div>
        {#key page.id}<Workspace bind:this={workspace} canvas
          preview={(changes)=>previewsOnCanvas=changes}
          archiveKey={loaded && auth.user ? JSON.stringify([auth.user.id,loaded.id,page.id]) : ''}
           advanced={()=>{panel='ai'}} targets={widgetTargets} current={()=>widgetTargets().findIndex(t=>t.key===(current?.nodeId??'legacy-'+part))}/>{/key}
        {#if panel === 'ai'}
          <div class="designer absolute right-73.5 bottom-6 z-15 max-h-[80%] w-[min(365px,94vw)] overflow-auto rounded-lg bg-panel p-4 shadow-raised max-[920px]:right-[3vw] [&_.agent]:h-auto [.expanded_&]:right-3.5">
            <button class="absolute top-2.5 right-2.5 px-2.25 py-0.75 text-sm" aria-label="Close assistant" onclick={() => (panel = '')}><Icon name="close" size={16} /></button>
            {#key page.id + ':' + part + device}<Assistant
                {device}
                {site}
                scope={{ page: page.id, index: part }}
                {apply}
                add={() => openPage()}
              />{/key}
          </div>
        {/if}
        {#if inspector || panel === 'style'}
          <aside class="inspector overflow-auto border border-line-soft bg-panel p-4 max-[920px]:hidden max-[920px]:[&.open]:absolute max-[920px]:[&.open]:inset-x-0 max-[920px]:[&.open]:top-[12%] max-[920px]:[&.open]:bottom-0 max-[920px]:[&.open]:z-16 max-[920px]:[&.open]:block max-[920px]:[&.open]:flex-col max-[920px]:[&.open]:shadow-raised [.wideview_.work_&]:hidden [.wideview_.work_&]:[&.open]:absolute [.wideview_.work_&]:[&.open]:inset-y-0 [.wideview_.work_&]:[&.open]:right-0 [.wideview_.work_&]:[&.open]:left-auto [.wideview_.work_&]:[&.open]:z-18 [.wideview_.work_&]:[&.open]:block [.wideview_.work_&]:[&.open]:w-[min(320px,95vw)]" class:open={panel === 'style'}>
            <button class={mobileClass} onclick={() => (panel = '')}>Close</button>

            {#if mode === 'B'}
              <div class="guide mb-3 flex flex-col items-stretch justify-between gap-1.25">
                <strong>Build your page</strong>
                <button class="text-left text-sm hover:bg-page"
                  onclick={() => {
                    layers = true;
                    panel = 'layers';
                  }}
                >
                  1 · Choose a page
                </button>
                <button class="text-left text-sm hover:bg-page" onclick={() => (tab = 'Layout')}>2 · Add a layout</button>
                <button class="text-left text-sm hover:bg-page" onclick={() => (tab = 'Widgets')}>3 · Insert a widget</button>
                <button class="text-left text-sm hover:bg-page" onclick={() => showDesign()}>4 · Style the selection</button>
                <button class="text-left text-sm hover:bg-page" onclick={ask}>5 · Refine with AI</button>
                <button class="text-left text-sm hover:bg-page" onclick={test}>6 · Preview website</button>
              </div>
            {/if}
            <div class="tabs my-3 flex flex-wrap gap-1 rounded-[14px] bg-page p-1.25">
              {#each ['Design', 'Layout', 'Widgets', 'Animation', 'Actions', 'Code', 'Theme'] as t (t)}<button class="flex-auto border-0 bg-transparent px-2 py-2 text-sm text-fg aria-pressed:bg-panel aria-pressed:text-link aria-pressed:shadow-card"
                  aria-pressed={tab === t}
                  onclick={() => (tab = t)}
                >
                  {t}
                </button>{/each}
            </div>
            {#if mode === 'C'}<strong>
                Grid {cell.r + 1} · Cell {cell.c + 1} · {grid.spans.join(' / ')}
              </strong>{/if}
            {#if tab === 'Design'}
              {#if selected}
                {#if drawn}
                  <h2 class="m-0 text-lg">{nameOf(current)}</h2>
                  <small class="mb-3 block text-sm text-muted">Design from {opened.pack!.manifest.name}</small>
                  {#if !settings}<div class="shared text-sm wrap-anywhere">{@render properties()}</div>{/if}
                {:else}
                <strong>{nameOf(current)} · {device}</strong>
                {#if opened.pack}<small class="block text-xs text-muted">Standard design</small>{/if}
                <small class="block text-xs text-muted">Only this device changes. Text and images are shared.</small>
                {#key page.id + part + device + current.kind}<DesignControls
                    own={site.theme?.fonts}
                    block={current}
                    value={appearance}
                    save={styleWidget}
                    change={(b) => update(part, b)}
                  />{/key}
                {#if ['Heading', 'Text', 'Hero', 'Articles', 'Newsletter', 'Button'].includes(current.kind)}
                  <label class="my-3 block">
                    {current.kind === 'Button' ? 'Button' : 'Heading'} size (px)<input class={fieldClass2}
                      type="number"
                      min="10"
                      max="112"
                      placeholder="Auto"
                      value={appearance.size ?? ''}
                      onchange={(e) =>
                        styleWidget({
                          size: e.currentTarget.value ? Number(e.currentTarget.value) : undefined
                        })}
                    />
                  </label>
                {/if}
                <label class="my-3 block">
                  Space above (px)<input class={fieldClass2}
                    type="number"
                    min="0"
                    max="160"
                    value={appearance.space ?? 0}
                    onchange={(e) => styleWidget({ space: Number(e.currentTarget.value) })}
                  />
                </label>
                {#if current.kind !== 'Image'}
                  <label class="my-3 block">
                    Alignment<select class={fieldClass2}
                      value={appearance.align ?? 'left'}
                      onchange={(e) => styleWidget({ align: e.currentTarget.value as Appearance['align'] })}
                    >
                      {#each ['left', 'center', 'right'] as a (a)}<option value={a}>{a}</option>{/each}
                    </select>
                  </label>
                  {#if current.kind !== 'Button'}<label class="my-3 block">
                      Text color<input class="h-10 w-full"
                        type="color"
                        value={appearance.ink ?? site.theme?.ink ?? '#19372e'}
                        onchange={(e) => styleWidget({ ink: e.currentTarget.value })}
                      />
                    </label>{/if}
                {/if}
                <button class={buttonClass4} onclick={() => styleWidget(null)}>Reset {device} styles</button>
                {#if !settings}
                  <details class="shared mx-0 my-3 text-sm wrap-anywhere" open>
                    <summary class="cursor-pointer font-semibold">Content · all devices</summary>
                    {@render properties()}
                  </details>
                {/if}
                {/if}
              {:else}<small class="block text-xs text-muted">Select a widget on the canvas or in Layers to adjust its style.</small>{/if}
            {:else if tab === 'Animation'}
              {#if selected}
                <strong>{nameOf(current)}</strong>
                {#key page.id + part + current.kind}<MotionPanel
                    block={current}
                    save={(b) => update(part, b)}
                    play={perform}
                    visits={!!site.visits}
                    allow={(on) => change((s) => (s.visits = on || undefined))}
                  />{/key}
              {:else}<small class="block text-xs text-muted">Select an element on the canvas or in Layers to animate it.</small>{/if}
            {:else if tab === 'Actions'}
              {#if !selected}<small class="block text-xs text-muted">Select an element on the canvas or in Layers to send events from it.</small>
              {:else if current.kind === 'Code'}<p class="m-0 text-sm text-muted">A Code widget runs in a closed box, so events cannot start from it.</p>
              {:else}{#key page.id + part + current.kind}<ActionsPanel
                    {site}
                    page={page.id}
                    index={part}
                    save={(b) => update(part, b)}
                    connect={() => (view = 'connections')}
                  />{/key}{/if}
            {:else if tab === 'Code'}
              {#if selected}
                {#key page.id + part + current.kind}<CodePanel
                    {site}
                    page={page.id}
                    index={part}
                    save={(b, merge) => update(part, b, merge && together('code' + page.id + part))}
                    test={tryCode}
                  />{/key}
              {:else}<small class="block text-xs text-muted">Select an element on the canvas or in Layers to add code to it.</small>{/if}
            {:else if tab === 'Theme'}<ThemeChoice
                {site}
                id={loaded?.id ?? ''}
                {name}
                {opened}
                {apply}
                visit={(at, i, logo) => {
                  edit(at);
                  focusPart(i);
                  if (logo) media(targets.darkLogo);
                }}
              />{@render refresh()}<FontPanel {site} {change} />
              <hr class={hrClass2} />
              <ThemePanel
                typefaces={false}
                palettes={false}
                value={site.theme}
                save={(v) => change((s) => (s.theme = v))}
                tints={!redesigned}
              />
              <hr class={hrClass2} />
              <button class={buttonClass4} onclick={() => (dialog = 'seo')}>Search and sharing</button>{:else if tab === 'Layout'}
              {#if grid.free}<FreeControls
                  free={grid.free}
                  gap={grid.gap}
                  {device}
                  bind:snap
                  bind:columns
                  element={freeRect && {
                    index: part - entry.start,
                    name: current.kind,
                    words: ['Heading', 'Text', 'Hero', 'Newsletter'].includes(current.kind),
                    hugs: ['Badge', 'Icon'].includes(current.kind),
                    size: appearance.size
                  }}
                  width={(n) =>
                    rework((s, k) => {
                      const b = s.list[k];
                      const w = Math.max(s.least(k), (s.width * n) / 100);
                      const x = Math.min(b.x, s.width - w);
                      const h = shape(current.kind) === 'fill' ? (b.h * w) / b.w : b.h;
                      return s.attach(s.list, s.grow(s.list, k, { ...b, x, w, h }), k);
                    }, { tag: 'width' + part })}
                  size={(n) => styleWidget({ size: n })}
                  place={(at) =>
                    rework((s, k) => {
                      const b = s.list[k];
                      return s.attach(s.list, s.land(s.list, k, { ...b, x: (s.width - b.w) * at }), k);
                    })}
                  {overlap}
                  space={(n) => {
                    const was = grid.gap;
                    changeFree((g) => (g.gap = n));
                    if (grid.free?.[device])
                      void tick().then(() => {
                        lastTag = 'gap';
                        lastTime = Date.now();
                        rework((s) => s.pack(s.list, was), { tag: 'gap' });
                      });
                  }}
                  tidy={() => rework((s) => s.pack(s.list), { min: 0 })}
                  automatic={() =>
                    changeFree((g) => {
                      if (device === 'Desktop') return;
                      delete g.free![device];
                      delete g.free!.min?.[device];
                    })}
                />
                <hr class={hrClass2} />{/if}
              {#if redesigned}<SectionControls
                  grid={strip.grid}
                  blocks={page.blocks.slice(strip.start, strip.start + strip.size)}
                  theme={site.theme!}
                  save={styleSection}
                  image={() => media(targets.section)}
                />
                <hr class={hrClass2} />{/if}
              {#if redesigned || grid.free}<strong>{grid.free ? 'Add a row below' : 'Columns'}</strong>{/if}
              {#if !grid.free}<small class="block text-xs text-muted">
                  Click to add below or drag into a cell. Drag a divider to resize both columns.
                </small>{/if}
              <div class="tiles my-3 grid grid-cols-2 gap-1.5">
                {#each [[12], [6, 6], [4, 8], [8, 4], [4, 4, 4], [3, 3, 3, 3]] as widths (widths.join())}
                  <button class="cursor-grab px-0.75 py-2.25 text-sm"
                    draggable="true"
                    ondragstart={(e) => beginDrag(e, widths)}
                    onclick={() => layout(widths)}
                  >
                    <span class="m-1 flex gap-0.75">
                      {#each widths as width, i (i)}<i class="h-5.5 rounded-[3px] bg-accent opacity-50" style:flex={width}></i>{/each}
                    </span>{widths.join(' / ')}
                  </button>{/each}
                <button class="px-0.75 py-2.25 text-sm" onclick={() => layout()}>
                  <span class="m-1 flex gap-0.75">
                    <i class="h-3 flex-2 rounded-[3px] bg-accent opacity-50"></i>
                    <i class="h-5.5 flex-3 rounded-[3px] bg-accent opacity-50"></i>
                  </span>Freeform
                </button>
              </div>
              {#if !grid.free}
              {#if device !== 'Desktop'}
                <strong>{device} layout</strong>
                <small class="block text-xs text-muted">
                  Choose custom columns to enable resize handles. Adding and moving widgets affects all
                  devices.
                </small>
                <button class={buttonClass4} onclick={() => adjust(cell.r, grid.spans.slice())}>Use desktop proportions</button>
                <button class={buttonClass4}
                  onclick={() =>
                    adjust(
                      cell.r,
                      grid.spans.map(() => 12)
                    )}
                >
                  Stack vertically
                </button>
                <button class={buttonClass4}
                  onclick={() => {
                    const d = device;
                    if (d !== 'Desktop') {
                      change((s) => {
                        delete rows(s.pages[index].grids)[cell.r].grid[d];
                      });
                      custom = deviceWidths(grid);
                    }
                  }}
                >
                  Reset {device} columns
                </button>
              {/if}
              <small class="block text-xs text-muted">
                {device === 'Desktop'
                  ? 'Changing the number of columns resets tablet and phone proportions.'
                  : 'Resize the current grid to change only this device.'}
              </small>
              <label class="my-3 block">Column widths<input class={fieldClass2} bind:value={custom} /></label><small class="block text-xs text-muted">
                Use up to six whole numbers totaling 12.
              </small>
              <button class={buttonClass4} disabled={!valid(spans)} onclick={() => layout(spans)}>Add grid</button>
              <button class={buttonClass4} disabled={!valid(spans)} onclick={() => inside(spans)}>Nest in cell</button>
              <button class={buttonClass4}
                disabled={!valid(spans) || (!!grid.children && spans.length < grid.spans.length)}
                onclick={() => layout(spans, true)}
              >
                Resize current grid
              </button>
              <label class="my-3 block">
                Spacing (all devices) · {grid.gap}px<input class="w-full"
                  type="range"
                  min="0"
                  max="64"
                  value={grid.gap}
                  onchange={(e) =>
                    change(
                      (s) => (rows(s.pages[index].grids)[cell.r].grid.gap = Number(e.currentTarget.value))
                    )}
                />
              </label>
              {/if}
              <button class={buttonClass4} disabled={!entry.index} onclick={() => reorder(entry.index - 1)}>Move grid up</button>
              <button class={buttonClass4}
                disabled={entry.index === entry.siblings.length - 1}
                onclick={() => reorder(entry.index + 1)}
              >
                Move grid down
              </button>
              <button class={buttonClass4}
                onclick={() => {
                  change((s) => rows(s.pages[index].grids)[cell.r].siblings.splice(entry.index, 1));
                  pick(cells(page.grids)[0][0]);
                }}
                disabled={grid.counts.some(Boolean) || !!grid.children}
              >
                Remove empty grid
              </button>
            {:else}
              <label class="my-3 block">
                Widget library<input class={fieldClass2} type="search" placeholder="Search widgets" bind:value={search} />
              </label>
              <small class="block text-xs text-muted">Drag to a cell or click to insert here.</small>
              <Library {search} {page} theme={redesigned ? opened.pack?.manifest : undefined} {insert} {beginDrag} {starter} />
              <strong>Saved widgets</strong>
              <small class="block text-xs text-muted">
                Reusable copies for this site. Page links are set separately. Published definitions are
                public.
              </small>
              {#each site.widgets ?? [] as w, i (i)}{#if matches(w.name)}
                  <div class="layer my-1.5 flex items-center gap-2 rounded-sm border border-line p-0.75">
                    <button class={buttonClass10}
                      draggable="true"
                      ondragstart={(e) => beginDrag(e, w.block)}
                      onclick={() => insert(w.block)}
                    >
                      {w.name}
                    </button>
                    <button class={buttonClass10}
                      aria-label={'Rename ' + w.name}
                      onclick={() => {
                        const name = window.prompt('Widget name', w.name);
                        if (name) change((s) => (s.widgets![i].name = name));
                      }}
                    >
                      <Icon name="edit" size={16} />
                    </button>
                    <button class={buttonClass10}
                      aria-label={'Remove ' + w.name}
                      onclick={() => {
                        if (window.confirm('Remove this template? Existing copies will stay.'))
                          change((s) => s.widgets!.splice(i, 1));
                      }}
                    >
                      <Icon name="close" size={16} />
                    </button>
                  </div>
                {/if}{:else}<small class="block text-xs text-muted">Open widget settings to save your first template.</small>{/each}
              {#if !kinds.some(matches) && !site.widgets?.some((w) => matches(w.name))}<small class="block text-xs text-muted">
                  No matching widgets
                </small>{/if}
            {/if}
            <hr class={hrClass2} />
            <strong>Page actions</strong>
            {#each page.links as l, i (i)}<button class={buttonClass4} onclick={() => connect(index, i)}>
                {l.label} → {site.pages.find((p) => p.id === l.to)?.name}
              </button>{/each}
            <button class={buttonClass4} onclick={() => connect(index)}><Icon name="add" size={16} />Link</button>
            <small class="block text-xs text-muted">
              The first action appears on the first section. A newsletter section can show the second action.
            </small>
          </aside>
        {/if}
      </div>
    {:else}
      <div class="visit m-auto h-full max-w-300 overflow-auto px-6 pb-20 max-[920px]:px-2 max-[920px]:pt-0 max-[920px]:pb-20" bind:this={visitor}>
        <div class="sticky top-0 z-10 mb-4 max-[920px]:static">
          <div class="tools static top-0 z-10 flex flex-wrap items-center justify-between gap-2 bg-page py-3.5">
            <button class={buttonClass11}
              disabled={!history.length}
              onclick={() => {
                index = history.at(-1)!;
                history = history.slice(0, -1);
                visitor?.scrollTo(0, 0);
              }}
            >
              <Icon name="chevron-left" size={16} />Back
            </button>
            <small class="block text-xs text-muted">{[...history, index].map((i) => site.pages[i].name).join(' → ')}</small>
            <button class={buttonClass11}
              onclick={() => {
                index = 0;
                history = [];
                visitor?.scrollTo(0, 0);
              }}
            >
              Start over
            </button>
          </div>
          <VisitorTester
            value={audience}
            visits={!!site.visits}
            change={(a) => (audience = a)}
            replay={() => {
              visitor?.scrollTo(0, 0);
              replays++;
            }}
          />
        </div>
        {#key page.id + (shelf.chosen[page.id] ?? '') + replays + JSON.stringify(audience)}<div
            class="mx-auto max-w-full [&.phone]:w-97.5 [&.tablet]:w-180"
            class:phone={audience.screen === 'Phone'}
            class:tablet={audience.screen === 'Tablet'}
          >
            <Page
              theme={site.theme}
              page={shown}
              {index}
              device={audience.screen === 'Desktop' ? '' : audience.screen}
              play={{
                screen: 'Desktop',
                campaign: '',
                ...audience,
                visitor: site.visits ? (audience.visitor ?? 'first') : undefined
              }}
              follow={(id, path) => {
                const entry = path && shelf.stock[id]?.find((e) => path.endsWith('/' + e.slug));
                if (entry) shelf.chosen[id] = entry.id;
                history = [...history, index];
                index = site.pages.findIndex((p) => p.id === id);
                visitor?.scrollTo(0, 0);
              }}
            />
          </div>{/key}
      </div>
    {/if}
  </div>
</div>
{#if environment && loaded}<Environments
    {loaded}
    {site}
    {index}
    close={() => (environment = false)}
  />{/if}
{#if dialog === 'kind' || dialog === 'content'}
  <ContentPages
    {site}
    from={index}
    page={dialog === 'content' ? page : undefined}
    plain={() => (dialog = 'page')}
    close={() => (dialog = '')}
    save={(next, first) => {
      apply(next);
      if (error || first === undefined) return;
      if (view === 'editor') edit(site.pages.length - 1);
      else index = site.pages.length - 1;
    }}
  />
{:else if dialog}
  <Dialog
    open
    title={{
      page: source < 0 ? 'Add a connected page' : 'Page settings',
      link: (link < 0 ? 'Connect from ' : 'Edit connection from ') + site.pages[source]?.name,
      share: 'Review shared component',
      section: 'Add a section',
      image: 'Choose an image',
      checks: 'Website checks',
      templates: 'Template library',
      history: 'Revision history',
      upgrade: 'Upgrade design',
      seo: 'Search and sharing'
    }[dialog] ?? 'Website'}
    size={['review', 'templates', 'history', 'upgrade', 'seo'].includes(dialog) ? 'lg' : 'md'}
    onclose={() => {
      if (!busy) {
        dialog = '';
        error = '';
      }
    }}
  >
    {#if error}<p role="alert">{error}</p>{/if}
    {#if dialog === 'templates'}
      <Templates {site} {index} brand={name} insert={addTemplate} create={createTemplate} />
    {:else if dialog === 'upgrade'}
      <UpgradeDesign
        {site}
        {name}
        {index}
        apply={(next) => {
          apply(next);
          if (!error) {
            selected = settings = false;
            pick(cells(page.grids)[0][0]);
            notice = 'New design applied. Use Undo to go back.';
          }
        }}
      />
    {:else if dialog === 'checks'}
      <Checks
        {site}
        {index}
        open={(finding) => {
          dialog = '';
          edit(finding.page);
          show(previews.find((p) => p.name === (finding.device ?? 'Desktop'))!);
          focusPart(finding.part);
          if (finding.target === 'seo') dialog = 'seo';
          else if (finding.target === 'title') openPage(finding.page);
          else if (finding.target === 'map') {
            panel = '';
            view = 'board';
          } else if (finding.target === 'insert') {
            inspector = true;
            tab = 'Widgets';
            panel = 'style';
          } else if (finding.target === 'layout') {
            inspector = true;
            tab = 'Layout';
            panel = 'style';
          } else showDesign();
        }}
      />
    {:else if dialog === 'seo'}
      <SearchControls
        {site}
        {page}
        savePage={(v) => describe((s) => (s.pages[index].seo = v))}
        saveSite={(v) => describe((s) => (s.seo = v))}
        image={(target) => media(targets[target])}
      />
      <button class="primary" onclick={() => (dialog = '')}>Done</button>
    {:else if dialog === 'share'}
      <p>
        Update the {nameOf(current)} on {(current.settings?.shared
          ? sharedPages(current.settings.shared)
          : site.pages
        )
          .map((p) => p.name)
          .join(', ')}. {current.settings?.shared
          ? 'Detached copies stay unchanged.'
          : 'The first existing ' + current.kind + ' on each page will be replaced.'} Each page keeps its own links.
      </p>
      <Page page={{ ...page, blocks: [current], grids: [row([12], 1)] }} {index} theme={site.theme} />
      <button class="primary" onclick={share}>Apply shared component</button>
    {:else if dialog === 'page'}
      <label class={dialogField}>Page name<input maxlength="60" bind:value={title} /></label>
      <label class={dialogField}>{site.pages[source]?.entries ? 'Address starts with' : 'Page path'}<input placeholder="/about" disabled={source === 0} bind:value={path} /></label>
      {#if source < 0}<p>Add a link from {page.name}.</p>{/if}
      <button class="primary" onclick={submitPage}>{source < 0 ? 'Create page' : 'Save settings'}</button>
      {#if source > 0}<button
          onclick={() => {
            const id = site.pages[source].id;
            change((s) => {
              s.pages.splice(source, 1);
              for (const p of s.pages)
                for (let j = p.links.length - 1; j >= 0; j--) if (p.links[j].to === id) unlink(p, j);
            });
          }}
        >
          Remove page and its links
        </button>{/if}
    {:else if dialog === 'link'}
      {#if link < 0}{#each site.pages[source].links as l, i (i)}<button onclick={() => connect(source, i)}>
            {l.label} → {site.pages.find((p) => p.id === l.to)?.name}
          </button>{/each}{/if}
      <label>Navigation label<input required maxlength="60" bind:value={label} /></label>
      <label>
        Destination<select bind:value={dest}>
          {#each site.pages as p, i (i)}{#if source !== i}<option value={p.id}>{p.name}</option>{/if}{/each}
        </select>
      </label>
      {#if !dest}<p>Create another page first.</p>{/if}
      <button class="primary" disabled={!dest || !label.trim()} onclick={submitLink}>
        {link < 0 ? 'Add connection' : 'Update link'}
      </button>
      {#if link >= 0}<button
          onclick={() => {
            if (window.confirm('Remove “' + label + '” and detach any buttons using this connection?'))
              change((s) => unlink(s.pages[source], link));
          }}
        >
          Remove link
        </button>{/if}
    {:else if dialog === 'section'}
      {#each kinds.filter((k) => k !== ownKind) as kind (kind)}<button onclick={() => add(kind)}>{kind}</button>{/each}
    {:else if dialog === 'image'}
      <p>Recent library images. Visitors need public read access to the selected image.</p>
      {#each images as image, k (k)}{#if imageSource(image.thumbnail)}<button
            onclick={() => chooseImage(image.id)}
          >
            <img src={image.thumbnail} width="92" alt={String(image.filename)} />
          </button>{/if}{:else}<p>No images available.</p>{/each}
    {:else if dialog === 'history'}
      {#if versions.length}
        {@const snapshot = versions[version].site}
        {@const before = site.pages.findIndex((p) => p.id === snapshot.pages[preview].id)}
        <div class="flex flex-wrap gap-4">
        <label class="grid gap-1.5">
          Revision<select bind:value={version} onchange={() => (preview = 0)}>
            {#each versions as rev, k (k)}<option value={k}>
                {revisionName(rev.action)} · {new Date(rev.at).toLocaleString()}
              </option>{/each}
          </select>
        </label>
        <label class="grid gap-1.5">
          Compare page<select bind:value={preview}>
            {#each snapshot.pages as p, i (p.id)}<option value={i}>{p.name}</option>{/each}
          </select>
        </label>
        </div>
        <ul>
          {#each summary(site, snapshot) as item, k (k)}<li>{item}</li>{:else}<li>
              Identical to your current site
            </li>{/each}
        </ul>
        <div class="compare my-3 flex gap-2.5 max-[920px]:block">
          <div class="min-w-0 flex-1">
            <b>Current canvas</b>{#if before >= 0}<Page
                theme={site.theme}
                page={site.pages[before]}
                index={before}
              />{:else}<p>Page not present</p>{/if}
          </div>
          <div class="min-w-0 flex-1">
            <b>Selected revision</b><WithTheme site={snapshot}><Page
              theme={snapshot.theme}
              page={snapshot.pages[preview]}
              index={preview}
            /></WithTheme>
          </div>
        </div>
        <p>Restoring replaces the entire canvas and pauses autosave. Review it before saving a draft.</p>
        <button
          class="primary"
          onclick={() => {
            auto = false;
            apply(snapshot);
            index = preview;
            r = c = part = 0;
            settings = selected = false;
            panel = '';
            custom = deviceWidths(grid);
          }}
        >
          Restore to canvas
        </button>
      {:else}<p>No restorable snapshots available.</p>{/if}
    {/if}
  </Dialog>
{/if}
