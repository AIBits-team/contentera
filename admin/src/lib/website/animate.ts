/**
 * Plays animations and applies conditions on a page. Part of the small site script.
 * Content is visible in the page itself. It is hidden only by a running script that will show it again.
 */
import { calm, claim, listen, nothing, phase, type Stop } from './behaviors';
import type { Effect, Motion, Rules } from './motion';
export type Audience = {
  screen?: 'Phone' | 'Tablet' | 'Desktop';
  now?: number;
  campaign?: string;
  visitor?: 'first' | 'returning';
  calm?: boolean;
};
const attempt = <T>(run: () => T) => {
  try {
    return run();
  } catch {
    // Storage can be blocked. The page then treats every visit as unknown.
    return undefined;
  }
};
/** Whether this browser was here before. Called only when the owner allows the marker. */
export function remember(): Audience['visitor'] {
  return attempt(() => {
    let visit = sessionStorage.getItem('visit');
    if (!visit) {
      visit = localStorage.getItem('visited') ? 'returning' : 'first';
      sessionStorage.setItem('visit', visit);
      localStorage.setItem('visited', '1');
    }
    return visit === 'first' ? 'first' : 'returning';
  });
}
/** The same widths at which the page layout changes. */
const small = () => matchMedia('(max-width:560px)');
const medium = () => matchMedia('(max-width:900px)');
function audience(told: Audience): Audience {
  return {
    screen: small().matches ? 'Phone' : medium().matches ? 'Tablet' : 'Desktop',
    now: Date.now(),
    campaign: new URLSearchParams(location.search).get('utm_campaign') ?? '',
    visitor: document.documentElement.dataset.visits === undefined ? undefined : remember(),
    ...told
  };
}
export function allowed(rules: Rules | undefined, a: Audience) {
  if (!rules) return true;
  const { on, from, until, campaign, visitor } = rules;
  return (
    (!on || !a.screen || on.includes(a.screen)) &&
    phase(from, until, a.now ?? Date.now()) === 'on' &&
    (!campaign || campaign.toLowerCase() === a.campaign?.trim().toLowerCase()) &&
    // Without the marker nobody knows, so the condition does not count.
    (!visitor || !a.visitor || visitor === a.visitor)
  );
}
export function condition(node: HTMLElement, told: Audience = {}): Stop {
  if (!claim(node, 'shown')) return nothing;
  const rules = JSON.parse(node.dataset.show ?? '{}') as Rules;
  const update = () => node.toggleAttribute('data-away', !allowed(rules, audience(told)));
  update();
  const end = new AbortController();
  if (rules.on) for (const query of [small(), medium()]) listen(end.signal)(query, 'change', update);
  const timer = rules.from || rules.until ? setInterval(update, 5000) : undefined;
  return {
    destroy() {
      end.abort();
      clearInterval(timer);
    }
  };
}

/** Effects that start from nothing. The element waits unseen until they play. */
export const entering: Effect[] = ['fade', 'slide', 'zoom', 'focus', 'flip', 'reveal', 'count'];
const usual = { time: 600, distance: 40 };
const special: Partial<Record<Effect, Partial<typeof usual>>> = {
  count: { time: 1500 },
  reveal: { time: 800 },
  float: { time: 2400, distance: 10 }
};
export const standard = (effect: Effect) => ({ ...usual, ...special[effect] });

export function frames({ effect, side = 'up', distance = standard(effect).distance }: Motion): PropertyIndexedKeyframes {
  const across = side === 'left' || side === 'right';
  const sign = side === 'up' || side === 'left' ? 1 : -1;
  const px = sign * distance + 'px';
  const opacity = [0, 1];
  switch (effect) {
    case 'slide':
      return { opacity, translate: [across ? px + ' 0' : '0 ' + px, '0 0'] };
    case 'zoom':
      return { opacity, scale: [String(1 - distance / 400), '1'] };
    case 'focus':
      return { opacity, filter: ['blur(' + distance / 4 + 'px)', 'blur(0)'] };
    case 'flip': {
      const turn = (deg: number) => 'perspective(900px) rotate' + (across ? 'Y(' : 'X(') + deg + 'deg)';
      return { opacity, transform: [turn(sign * 70), turn(0)] };
    }
    case 'reveal':
      return { opacity: [0, 1, 1], clipPath: ['inset(-9% 100% -9% 0)', 'inset(-9% -9% -9% 0)'] };
    case 'float':
      return { translate: ['0 0', '0 ' + -distance + 'px', '0 0'] };
    case 'parallax':
      return { translate: ['0 ' + distance + 'px', '0 ' + -distance + 'px'] };
    default:
      return { opacity };
  }
}
/** The first number in a text at a point between 0 and 1, written the way the text writes it. */
export function counted(text: string, progress: number) {
  return text.replace(/\d+(?:[.,\u00a0 ]\d+)*/, (found) => {
    const marks = [...found.matchAll(/[^\d]/g)];
    const last = marks.at(-1);
    const tail = last ? found.length - last.index - 1 : 0;
    // 1,200 and 1.200.000 use marks between thousands. 4.9 and 1,234.50 end with a decimal part.
    const decimal = last && (tail !== 3 || new Set(marks.map(String)).size > 1);
    const places = decimal ? tail : 0;
    const group = marks.length > (decimal ? 1 : 0) ? marks[0][0] : '';
    const target = Number(found.replace(/\D/g, '')) / 10 ** places;
    const [whole, rest] = (target * progress).toFixed(places).split('.');
    return whole.replace(/\B(?=(\d{3})+$)/g, group) + (rest ? last![0] + rest : '');
  });
}
function numbers(node: HTMLElement) {
  const found = node.querySelectorAll('[data-cards] strong');
  const from = found.length ? [...found] : [...node.querySelectorAll('.heading,h1,h2,strong')];
  return from.flatMap((el) =>
    [...el.childNodes].filter((n) => n.nodeType === Node.TEXT_NODE && /\d/.test(n.nodeValue!)).slice(0, 1)
  );
}
/** The parts that appear one after another: texts, buttons and single cards. */
function parts(node: HTMLElement) {
  const inside = node.querySelector('.widget') ?? node.querySelector('.inside');
  const found = [...(inside?.children ?? [])].flatMap((el) =>
    el.matches('[data-cards]') ? [...el.children] : el.matches('.selector') ? [] : [el]
  );
  return found.length ? found : [node];
}
/** Runs one animation now, whatever its trigger. Returns a function that ends it early. */
export function play(node: HTMLElement, m: Motion, done = () => {}) {
  const { effect } = m;
  const time = m.time ?? standard(effect).time;
  const running: Animation[] = [];
  let frame = 0;
  let ended = false;
  let restore = () => {};
  const stop = () => {
    if (ended) return;
    ended = true;
    cancelAnimationFrame(frame);
    restore();
    for (const a of running) a.cancel();
    done();
  };
  const list = effect === 'count' ? numbers(node) : [];
  if (list.length) {
    const texts = list.map((n) => n.nodeValue!);
    restore = () => list.forEach((n, i) => (n.nodeValue = texts[i]));
    const begin = performance.now();
    const step = (now: number) => {
      const p = Math.min(1, Math.max(0, (now - begin) / time));
      if (p === 1) return stop();
      list.forEach((n, i) => (n.nodeValue = counted(texts[i], 1 - (1 - p) ** 3)));
      frame = requestAnimationFrame(step);
    };
    step(begin);
    return stop;
  }
  const gap = m.stagger ?? (effect === 'reveal' ? 120 : 0);
  const targets = gap ? parts(node) : [node];
  // Movement that starts by itself ends within five seconds, so it needs no pause button.
  const iterations = effect === 'float' ? Math.max(1, Math.floor(5000 / time)) : 1;
  const easing = effect === 'float' ? 'ease-in-out' : 'cubic-bezier(.2,.7,.2,1)';
  targets.forEach((el, i) =>
    running.push(el.animate(frames(m), { duration: time, delay: i * gap, easing, iterations, fill: 'backwards' }))
  );
  void Promise.all(running.map((a) => a.finished)).then(stop, () => {});
  return stop;
}

type Timeline = new (o: { subject: Element; axis: string }) => AnimationTimeline;
function follow(node: HTMLElement, m: Motion) {
  const { ViewTimeline } = window as { ViewTimeline?: Timeline };
  if (!ViewTimeline) return () => {};
  const [rangeStart, rangeEnd] = m.effect === 'parallax' ? ['cover 0%', 'cover 100%'] : ['entry 0%', 'entry 100%'];
  const animation = node.animate(frames(m), {
    timeline: new ViewTimeline({ subject: node, axis: 'block' }),
    rangeStart,
    rangeEnd,
    fill: 'both'
  } as KeyframeAnimationOptions);
  return () => animation.cancel();
}

export function motion(node: HTMLElement, told: Audience = {}): Stop {
  if (!node.animate || (told.calm ?? calm()) || !claim(node, 'moving')) return nothing;
  const list = JSON.parse(node.dataset.motion ?? '[]') as Motion[];
  const end = new AbortController();
  const on = listen(end.signal);
  const stops = new Set<() => void>();
  let held: Animation | undefined;
  const release = () => {
    held?.cancel();
    held = undefined;
  };
  const hold = () => {
    held ??= node.animate({ opacity: [0, 0] }, { duration: 1, fill: 'both' });
    held.pause();
  };
  const finish = () => {
    for (const stop of stops) stop();
    release();
  };
  list.forEach((m, i) => {
    const key = 'motion:' + (node.dataset.node ?? '') + ':' + i + m.effect;
    const fits = () => allowed(m.rules, audience(told));
    if (!fits() || (m.repeat === 'visit' && attempt(() => sessionStorage.getItem(key)))) return;
    if (m.when === 'scroll') {
      stops.add(follow(node, m));
      return;
    }
    const waits = entering.includes(m.effect) && !['hover', 'click'].includes(m.when);
    let played = false;
    let busy = false;
    let timer: ReturnType<typeof setTimeout> | undefined;
    const run = (wait = m.delay ?? 0) => {
      if (busy || (played && m.repeat !== 'always')) return;
      busy = played = true;
      const clear = () => clearTimeout(timer);
      stops.add(clear);
      timer = setTimeout(() => {
        stops.delete(clear);
        if (m.repeat === 'visit') attempt(() => sessionStorage.setItem(key, '1'));
        const stop: () => void = play(node, m, () => {
          stops.delete(stop);
          busy = false;
        });
        if (busy) stops.add(stop);
        release();
      }, wait);
    };
    if (waits) {
      hold();
      // Someone who tabs to a waiting link must see it.
      on(node, 'focusin', () => {
        if (!held) return;
        clearTimeout(timer);
        busy = false;
        played = true;
        release();
      });
    }
    if (m.when === 'hover') for (const type of ['pointerenter', 'focusin']) on(node, type, () => run());
    else if (m.when === 'click') on(node, 'click', () => run());
    else if (m.when === 'view') {
      const watch = new IntersectionObserver(
        ([e]) => {
          const enough =
            e.intersectionRatio >= 0.2 || e.intersectionRect.height >= (e.rootBounds?.height ?? innerHeight) * 0.2;
          if (e.isIntersecting && enough) {
            run();
            if (m.repeat !== 'always') watch.disconnect();
          } else if (!e.isIntersecting && played && !busy && waits) hold();
        },
        { threshold: [0, 0.05, 0.1, 0.2, 0.4] }
      );
      watch.observe(node);
      end.signal.addEventListener('abort', () => watch.disconnect());
    } else run();
  });
  // Paper cannot wait for a scroll.
  on(window, 'beforeprint', finish);
  return {
    destroy() {
      end.abort();
      finish();
    }
  };
}
/** Conditions are decided while the page still loads, so nothing appears and then disappears. */
export function early(root: ParentNode) {
  root.querySelectorAll<HTMLElement>('[data-show]').forEach((node) => condition(node));
}
export function begin(root: ParentNode) {
  early(root);
  root.querySelectorAll<HTMLElement>('[data-motion]').forEach((node) => motion(node));
}
