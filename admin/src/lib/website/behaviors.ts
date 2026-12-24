/**
 * What a published page does after it loads: slides, players and timed messages.
 * Studio uses these as Svelte actions. Published pages load them as one small script,
 * so a page with a carousel does not need the whole Studio runtime.
 * Everything here improves markup that already works without scripts.
 */
import { fault, wordsFor, type Fault, type QuestionKind } from './questions';
const day = 86_400_000;
export const calm = () => matchMedia('(prefers-reduced-motion: reduce)').matches;
export type Stop = { destroy: () => void };
export const nothing: Stop = { destroy() {} };
/** A page can run both the small script and the Studio runtime. The first one wins. */
export function claim(node: HTMLElement, mark = 'ready') {
  if (node.dataset[mark] !== undefined) return false;
  node.dataset[mark] = '';
  return true;
}
export function listen(signal: AbortSignal) {
  return (target: EventTarget, type: string, run: (e: Event) => void) =>
    target.addEventListener(type, run, { signal });
}

export function carousel(node: HTMLElement): Stop {
  const track = node.querySelector<HTMLElement>('[data-track]');
  const controls = node.querySelector<HTMLElement>('[data-controls]');
  if (!track || !controls || !claim(node)) return nothing;
  const end = new AbortController();
  const on = listen(end.signal);
  const slides = [...track.children] as HTMLElement[];
  const dots = [...controls.querySelectorAll<HTMLElement>('[data-dot]')];
  const pause = controls.querySelector<HTMLElement>('[data-pause]');
  const every = calm() ? 0 : Number(node.dataset.every ?? 0) * 1000;
  let last = slides.length - 1,
    current = 0,
    held = false,
    stopped = !every;
  const left = (i: number) => slides[i].offsetLeft - slides[0].offsetLeft;
  function measure() {
    const limit = track!.scrollWidth - track!.clientWidth;
    const reached = slides.findIndex((_, i) => left(i) >= limit - 2);
    last = reached < 0 ? slides.length - 1 : reached;
    controls!.hidden = last < 1;
    dots.forEach((d, i) => (d.hidden = i > last));
    mark();
  }
  function mark() {
    const at = track!.scrollLeft;
    current = 0;
    for (let i = 1; i <= last; i++) if (Math.abs(left(i) - at) < Math.abs(left(current) - at)) current = i;
    dots.forEach((d, i) => {
      if (i === current) d.setAttribute('aria-current', 'true');
      else d.removeAttribute('aria-current');
    });
  }
  function go(i: number) {
    track!.scrollTo({ left: left((i + last + 1) % (last + 1)), behavior: calm() ? 'auto' : 'smooth' });
  }
  function halt(value: boolean) {
    stopped = value;
    pause?.setAttribute('aria-label', value ? 'Play slides' : 'Pause slides');
    pause?.toggleAttribute('data-stopped', value);
  }
  for (const button of controls.querySelectorAll<HTMLElement>('[data-step]'))
    on(button, 'click', () => {
      halt(true);
      go(current + Number(button.dataset.step));
    });
  dots.forEach((d, i) =>
    on(d, 'click', () => {
      halt(true);
      go(i);
    })
  );
  on(track, 'scroll', mark);
  on(track, 'pointerdown', () => halt(true));
  if (pause) {
    pause.hidden = !every;
    on(pause, 'click', () => halt(!stopped));
  }
  for (const type of ['pointerenter', 'focusin']) on(node, type, () => (held = true));
  for (const type of ['pointerleave', 'focusout']) on(node, type, () => (held = false));
  const timer = every
    ? setInterval(() => {
        if (!stopped && !held && !document.hidden) go(current + 1);
      }, every)
    : undefined;
  const size = new ResizeObserver(measure);
  size.observe(track);
  measure();
  return {
    destroy() {
      end.abort();
      size.disconnect();
      clearInterval(timer);
    }
  };
}

/** The player or map that belongs to a cover. Only these three services are possible. */
export function outside({ video, start, vimeo, secret, lat, lon }: DOMStringMap) {
  if (video && /^[\w-]{11}$/.test(video))
    return 'https://www.youtube-nocookie.com/embed/' + video + '?autoplay=1&rel=0' + (start ? '&start=' + start : '');
  if (vimeo && /^\d+$/.test(vimeo))
    return 'https://player.vimeo.com/video/' + vimeo + '?autoplay=1&dnt=1' + (secret ? '&h=' + secret : '');
  const [y, x] = [Number(lat), Number(lon)];
  if (!lat || !lon || !Number.isFinite(y + x)) return;
  const box = [x - 0.008, y - 0.004, x + 0.008, y + 0.004].map((n) => n.toFixed(5));
  return 'https://www.openstreetmap.org/export/embed.html?bbox=' + box + '&layer=mapnik&marker=' + y + ',' + x;
}
/** Another service is contacted only after the visitor asks for it. */
export function embed(node: HTMLElement): Stop {
  const link = node.querySelector<HTMLElement>('[data-open]');
  const source = outside(node.dataset);
  if (!link || !source || !claim(node)) return nothing;
  const end = new AbortController();
  listen(end.signal)(link, 'click', (e) => {
    const { ctrlKey, metaKey, shiftKey } = e as MouseEvent;
    if (ctrlKey || metaKey || shiftKey) return;
    e.preventDefault();
    const frame = document.createElement('iframe');
    frame.title = node.dataset.title || 'Video';
    frame.allow = 'autoplay; encrypted-media; picture-in-picture; fullscreen';
    frame.allowFullscreen = true;
    // YouTube refuses players that hide which website they are on.
    frame.referrerPolicy = 'strict-origin-when-cross-origin';
    frame.src = source;
    link.replaceWith(frame);
    frame.focus();
  });
  return { destroy: () => end.abort() };
}

/** Silent background playback while the video is on screen, unless the visitor asked for less motion or data. */
export function playback(node: HTMLVideoElement): Stop {
  const saving = (navigator as { connection?: { saveData?: boolean } }).connection?.saveData;
  if (node.dataset.autoplay === undefined || calm() || saving || !claim(node)) return nothing;
  let ours = false;
  let declined = false;
  const pause = () => {
    // A visitor who pauses the video does not want it to start again.
    if (!ours) declined = true;
    ours = false;
  };
  node.muted = true;
  node.addEventListener('pause', pause);
  const watch = new IntersectionObserver(
    ([entry]) => {
      if (entry.isIntersecting && !declined) void node.play().catch(() => {});
      else if (!entry.isIntersecting && !node.paused) {
        ours = true;
        node.pause();
      }
    },
    { threshold: 0.35 }
  );
  watch.observe(node);
  return {
    destroy() {
      watch.disconnect();
      node.removeEventListener('pause', pause);
    }
  };
}

export function phase(from: string | undefined, until: string | undefined, now: number) {
  if (from && now < Date.parse(from)) return 'waiting';
  return until && now >= Date.parse(until) ? 'over' : 'on';
}
export function remaining(until: string, now: number) {
  const s = Math.max(0, Math.ceil((Date.parse(until) - now) / 1000));
  const two = (n: number) => String(n).padStart(2, '0');
  const clock = two(Math.floor(s / 3600) % 24) + ':' + two(Math.floor(s / 60) % 60) + ':' + two(s % 60);
  return s >= 86400 ? Math.floor(s / 86400) + 'd ' + clock : clock;
}
/** True while a message that the visitor closed should stay away. `again` counts days, 0 means this visit. */
export function dismissed(closedAt: string | null, again: number, now: number) {
  const at = Number(closedAt);
  return !!closedAt && (again === 0 || now - at < again * day);
}
/** Whether a message stays away. With a time, notes that the visitor closed it then. */
function closed(key: string, again: number, at?: number) {
  try {
    const store = again === 0 ? sessionStorage : localStorage;
    if (at !== undefined) store.setItem('banner:' + key, String(at));
    return dismissed(store.getItem('banner:' + key), again, Date.now());
  } catch {
    // Storage can be blocked. The message then simply returns on the next page.
    return false;
  }
}
export function banner(node: HTMLElement): Stop {
  if (!claim(node)) return nothing;
  const { key = '', from, until } = node.dataset;
  const again = Number(node.dataset.again ?? 7);
  const clock = node.querySelector('[data-clock]');
  const close = node.querySelector<HTMLElement>('[data-close]');
  function update() {
    const now = Date.now();
    node.hidden = phase(from, until, now) !== 'on';
    if (clock && until) clock.textContent = remaining(until, now);
  }
  const shut = () => {
    node.dataset.closed = '';
  };
  if (close && closed(key, again)) shut();
  const end = new AbortController();
  if (close) {
    close.hidden = false;
    listen(end.signal)(close, 'click', () => {
      closed(key, again, Date.now());
      shut();
    });
  }
  update();
  const timer = from || until ? setInterval(update, 1000) : undefined;
  return {
    destroy() {
      end.abort();
      clearInterval(timer);
    }
  };
}

/** Opens once after some time, and never over something the visitor already opened. */
export function popup(node: HTMLDialogElement): Stop {
  if (!claim(node)) return nothing;
  const { key = '', from, until, wait } = node.dataset;
  const again = Number(node.dataset.again ?? 7);
  const end = new AbortController();
  const on = listen(end.signal);
  const timer = setTimeout(
    () => {
      if (
        phase(from, until, Date.now()) === 'on' &&
        !closed(key, again) &&
        !node.closest('[data-away]') &&
        !document.querySelector('dialog[open]')
      )
        node.showModal();
    },
    Number(wait ?? 8) * 1000
  );
  on(node, 'close', () => closed(key, again, Date.now()));
  on(node, 'click', (e) => {
    const target = e.target as HTMLElement;
    // A press on the dark area around the message lands on the dialog itself.
    if (target === node || target.closest('[data-close],a,.actions button')) node.close();
  });
  return {
    destroy() {
      end.abort();
      clearTimeout(timer);
    }
  };
}
/** Lifts a button out of the page, so it stays in the corner of the screen. */
export function float(node: HTMLElement): Stop {
  if (!node.showPopover || !claim(node)) return nothing;
  node.popover = 'manual';
  node.showPopover();
  return {
    destroy() {
      node.popover = null;
    }
  };
}
export function compare(node: HTMLElement): Stop {
  const range = node.querySelector('input');
  if (!range || !claim(node)) return nothing;
  const end = new AbortController();
  const move = () => node.style.setProperty('--at', range.value + '%');
  listen(end.signal)(range, 'input', move);
  move();
  return { destroy: () => end.abort() };
}
/** A strip that moves by itself, with a second copy so it has no end. */
export function marquee(node: HTMLElement): Stop {
  const strip = node.querySelector<HTMLElement>('[data-strip]');
  const pause = node.querySelector<HTMLElement>('[data-pause]');
  if (!strip || !pause || calm() || !claim(node)) return nothing;
  const end = new AbortController();
  // Short strips repeat until they fill the screen.
  const items = [...strip.children] as HTMLElement[];
  const wide = items.reduce((sum, item) => sum + item.offsetWidth, 0);
  const times = Math.min(12, Math.max(1, Math.ceil(node.clientWidth / Math.max(1, wide))));
  const copies: Element[] = [];
  for (let i = 1; i < times * 2; i++)
    for (const item of items) {
      const copy = item.cloneNode(true) as HTMLElement;
      copy.ariaHidden = 'true';
      copy.inert = true;
      copies.push(copy);
    }
  strip.append(...copies);
  node.style.setProperty('--time', Math.max(12, Math.round((wide * times) / 45)) + 's');
  node.dataset.moving = '';
  pause.hidden = false;
  listen(end.signal)(pause, 'click', () => {
    const stopped = node.toggleAttribute('data-stopped');
    pause.setAttribute('aria-label', stopped ? 'Move the strip' : 'Stop the strip');
  });
  return {
    destroy() {
      end.abort();
      copies.forEach((c) => c.remove());
    }
  };
}
/** Opens gallery pictures over the page. Without scripts each picture is a plain link. */
export function zoom(node: HTMLElement): Stop {
  const dialog = node.querySelector<HTMLDialogElement>('[data-viewer]');
  const links = [...node.querySelectorAll<HTMLAnchorElement>('a[data-full]')];
  const picture = dialog?.querySelector('img');
  if (!dialog || !picture || !links.length || !claim(node)) return nothing;
  const end = new AbortController();
  const on = listen(end.signal);
  const words = dialog.querySelector('[data-words]');
  let at = 0;
  const show = (i: number) => {
    at = (i + links.length) % links.length;
    const small = links[at].querySelector('img');
    picture.src = links[at].href;
    picture.alt = small?.alt ?? '';
    if (words) words.textContent = (links[at].dataset.full || picture.alt) + ' · ' + (at + 1) + '/' + links.length;
  };
  links.forEach((link, i) =>
    on(link, 'click', (e) => {
      const { ctrlKey, metaKey, shiftKey } = e as MouseEvent;
      if (ctrlKey || metaKey || shiftKey) return;
      e.preventDefault();
      show(i);
      dialog.showModal();
    })
  );
  on(dialog, 'click', (e) => {
    const target = e.target as HTMLElement;
    const step = target.closest<HTMLElement>('[data-step]');
    if (step) show(at + Number(step.dataset.step));
    else if (target === dialog || target.closest('[data-close]')) dialog.close();
  });
  on(dialog, 'keydown', (e) => {
    const { key } = e as KeyboardEvent;
    if (key === 'ArrowRight') show(at + 1);
    if (key === 'ArrowLeft') show(at - 1);
  });
  return { destroy: () => end.abort() };
}
/** Marks the part of the page that the visitor is reading. */
export function sections(node: HTMLElement): Stop {
  const links = [...node.querySelectorAll<HTMLElement>('[data-to]')];
  const page = node.closest('.site');
  if (!page || !links.length || !claim(node)) return nothing;
  const seen = new Set<string>();
  const watch = new IntersectionObserver(
    (entries) => {
      for (const { target, isIntersecting } of entries) {
        const id = (target as HTMLElement).dataset.node!;
        if (isIntersecting) seen.add(id);
        else seen.delete(id);
      }
      const now = links.find((link) => seen.has(link.dataset.to!));
      for (const link of links)
        if (link === now) link.setAttribute('aria-current', 'true');
        else link.removeAttribute('aria-current');
    },
    { rootMargin: '-30% 0px -60% 0px' }
  );
  for (const link of links) {
    const part = page.querySelector('[data-node="' + link.dataset.to + '"]');
    if (part) watch.observe(part);
  }
  return { destroy: () => watch.disconnect() };
}

type Send = (values: Record<string, string>) => Promise<unknown>;
/** Checks the answers beside each question, sends them, and then shows the thank-you message. */
export function form(node: HTMLFormElement, send?: Send | 'preview'): Stop {
  if (!claim(node)) return nothing;
  const words = wordsFor(document.documentElement.lang);
  const end = new AbortController();
  const opened = Date.now();
  const button = node.querySelector<HTMLButtonElement>('[type=submit]')!;
  const note = node.querySelector<HTMLElement>('[data-note]')!;
  const parts = [...node.querySelectorAll<HTMLElement>('[data-question],[data-consent]')];
  const control = (part: HTMLElement) => part.querySelector<HTMLInputElement>('input,select,textarea')!;
  function show(part: HTMLElement, wrong: Fault | 'consent' | null) {
    part.querySelector('[data-wrong]')!.textContent = wrong ? words[wrong] : '';
    if (wrong) control(part).setAttribute('aria-invalid', 'true');
    else control(part).removeAttribute('aria-invalid');
    return !!wrong;
  }
  function check(part: HTMLElement) {
    const input = control(part);
    if (part.dataset.consent !== undefined) return show(part, input.checked ? null : 'consent');
    // A half-typed date has no value, and only the browser knows that something was typed.
    if (input.validity?.badInput) return show(part, 'date');
    const required = part.dataset.required !== undefined || undefined;
    return show(part, fault({ kind: part.dataset.kind as QuestionKind, required }, input.value));
  }
  const post: Send = async (values) => {
    const response = await fetch(node.dataset.post!, {
      method: 'POST',
      headers: { 'Content-Type': 'application/json' },
      credentials: 'omit',
      body: JSON.stringify({
        values,
        trap: node.querySelector<HTMLInputElement>('[data-trap]')?.value ?? '',
        after: Date.now() - opened
      })
    });
    if (response.ok) return;
    const { wrong } = await response.json().catch(() => ({}));
    const marked = parts.filter((p) => wrong?.[p.dataset.question ?? ''] && show(p, wrong[p.dataset.question!]));
    if (marked.length) return Promise.reject(marked[0]);
    throw Error(response.status === 429 ? words.busy : words.failed);
  };
  async function submit(e: Event) {
    e.preventDefault();
    if (button.disabled) return;
    note.textContent = '';
    const [first] = parts.filter(check);
    if (first) return control(first).focus();
    if (send === 'preview') {
      note.textContent = 'Preview only. Nothing was sent.';
      return;
    }
    const label = button.textContent;
    button.disabled = true;
    button.textContent = words.sending;
    try {
      await (send ?? post)(
        Object.fromEntries(parts.filter((p) => p.dataset.question).map((p) => [p.dataset.question!, control(p).value]))
      );
      node.reset();
      node.style.display = 'none';
      const thanks = node.parentElement?.querySelector<HTMLElement>('[data-thanks]');
      if (thanks) {
        thanks.hidden = false;
        thanks.focus();
      }
    } catch (reason) {
      if (reason instanceof HTMLElement) control(reason).focus();
      else if (!navigator.onLine) note.textContent = words.offline;
      else note.textContent = reason instanceof Error && reason.message === words.busy ? words.busy : words.failed;
    } finally {
      button.disabled = false;
      button.textContent = label;
    }
  }
  const on = listen(end.signal);
  on(node, 'submit', (e) => void submit(e));
  // A mark goes away as soon as the answer is right.
  for (const part of parts)
    on(part, 'input', () => {
      if (control(part).hasAttribute('aria-invalid')) check(part);
    });
  return { destroy: () => end.abort() };
}

const all: [string, (node: never) => Stop][] = [
  ['[data-banner]', banner],
  ['[data-carousel]', carousel],
  ['[data-embed]', embed],
  ['[data-popup]', popup],
  ['[data-float]', float],
  ['[data-compare]', compare],
  ['[data-marquee]', marquee],
  ['[data-gallery]', zoom],
  ['[data-sections]', sections],
  ['[data-form]', (node: HTMLFormElement) => form(node)],
  ['video[data-autoplay]', playback]
];
/** Only these are complete while the rest of the page still loads. */
export function banners(root: ParentNode) {
  root.querySelectorAll<HTMLElement>('[data-banner]').forEach(banner);
}
export function start(root: ParentNode) {
  for (const [selector, run] of all)
    root.querySelectorAll(selector).forEach((node) => run(node as never));
}
