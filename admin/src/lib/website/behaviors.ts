/**
 * What a published page does after it loads: slides, players and timed messages.
 * Studio uses these as Svelte actions. Published pages load them as one small script,
 * so a page with a carousel does not need the whole Studio runtime.
 * Everything here improves markup that already works without scripts.
 */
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

/** YouTube is contacted only after the visitor presses play. */
export function youtube(node: HTMLElement): Stop {
  const link = node.querySelector('a');
  const { video, start } = node.dataset;
  if (!link || !video || !/^[\w-]{11}$/.test(video) || !claim(node)) return nothing;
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
    frame.src =
      'https://www.youtube-nocookie.com/embed/' + video + '?autoplay=1&rel=0' + (start ? '&start=' + start : '');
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
export function banner(node: HTMLElement): Stop {
  if (!claim(node)) return nothing;
  const { key = '', from, until } = node.dataset;
  const again = Number(node.dataset.again ?? 7);
  const clock = node.querySelector('[data-clock]');
  const close = node.querySelector<HTMLElement>('[data-close]');
  // Storage can be blocked. The message then simply returns on the next page.
  const store = () => (again === 0 ? sessionStorage : localStorage);
  const read = () => {
    try {
      return store().getItem('banner:' + key);
    } catch {
      return null;
    }
  };
  function update() {
    const now = Date.now();
    node.hidden = phase(from, until, now) !== 'on';
    if (clock && until) clock.textContent = remaining(until, now);
  }
  const shut = () => {
    node.dataset.closed = '';
  };
  if (close && dismissed(read(), again, Date.now())) shut();
  const end = new AbortController();
  if (close) {
    close.hidden = false;
    listen(end.signal)(close, 'click', () => {
      try {
        store().setItem('banner:' + key, String(Date.now()));
      } catch {
        // Closing still works for this page.
      }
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

const all: [string, (node: never) => Stop][] = [
  ['[data-banner]', banner],
  ['[data-carousel]', carousel],
  ['[data-video]', youtube],
  ['video[data-autoplay]', playback]
];
export function start(root: ParentNode) {
  for (const [selector, run] of all)
    root.querySelectorAll(selector).forEach((node) => run(node as never));
}
