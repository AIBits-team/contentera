/**
 * The cookie banner of a published website, and the services that wait for it. Published pages load
 * this as their own small script. Studio uses `ask` to try the banner, without loading anything.
 */
import type { Connections, Purpose, Service } from './connections';
import { listen, nothing, type Stop } from './behaviors';

export type Choice = Partial<Record<Purpose, boolean>>;

/** The code address of each service. Publishing shows it for review. */
export const address: Record<Exclude<Service, 'search'>, (id: string) => string> = {
  gtm: (id) => 'https://www.googletagmanager.com/gtm.js?id=' + id,
  ga: (id) => 'https://www.googletagmanager.com/gtag/js?id=' + id,
  meta: () => 'https://connect.facebook.net/en_US/fbevents.js',
  tiktok: (id) => 'https://analytics.tiktok.com/i18n/pixel/events.js?sdkid=' + id + '&lib=ttq'
};

type Queue = unknown[] & Record<string, unknown>;
type Pixel = ((...input: unknown[]) => void) & Record<string, unknown> & { queue: unknown[] };
type Outside = Window & {
  dataLayer?: unknown[];
  fbq?: Pixel;
  _fbq?: Pixel;
  ttq?: Queue;
  TiktokAnalyticsObject?: string;
};
const add = (src: string) => {
  const script = document.createElement('script');
  script.async = true;
  script.src = src;
  document.head.append(script);
};
const loaded = new Set<Service>();
let told = false;

/** Google reads the `arguments` object itself, not a list. */
const google = function () {
  // eslint-disable-next-line prefer-rest-params
  ((window as Outside).dataLayer ??= []).push(arguments);
} as (...input: unknown[]) => void;
/** Tells Google's tags what the visitor chose. Everything counts as refused before that. */
function tell(choice: Choice) {
  const state = (on?: boolean) => (on ? 'granted' : 'denied');
  const signals = ({ statistics, marketing }: Choice) => ({
    analytics_storage: state(statistics),
    ad_storage: state(marketing),
    ad_user_data: state(marketing),
    ad_personalization: state(marketing)
  });
  if (!told) google('consent', 'default', signals({}));
  told = true;
  google('consent', 'update', signals(choice));
}
const start: Record<Exclude<Service, 'search'>, (id: string) => void> = {
  gtm(id) {
    ((window as Outside).dataLayer ??= []).push({ 'gtm.start': Date.now(), event: 'gtm.js' });
    add(address.gtm(id));
  },
  ga(id) {
    google('js', new Date());
    google('config', id);
    add(address.ga(id));
  },
  // Meta's and TikTok's own starting code: calls wait in a list until the service has loaded.
  meta(id) {
    const w = window as Outside;
    if (!w.fbq) {
      const fbq = ((...input: unknown[]) => {
        const call = fbq.callMethod as Pixel | undefined;
        if (call) call.apply(fbq, input);
        else fbq.queue.push(input);
      }) as Pixel;
      Object.assign(fbq, { push: fbq, loaded: true, version: '2.0', queue: [] });
      w.fbq = fbq;
      w._fbq ??= fbq;
      add(address.meta(id));
    }
    w.fbq('init', id);
    w.fbq('track', 'PageView');
  },
  tiktok(id) {
    const w = window as Outside;
    w.TiktokAnalyticsObject = 'ttq';
    const ttq = (w.ttq ??= [] as unknown as Queue);
    const methods =
      'page track identify instances debug on off once ready alias group enableCookie disableCookie holdConsent revokeConsent grantConsent'.split(
        ' '
      );
    for (const name of methods) ttq[name] ??= (...input: unknown[]) => void ttq.push([name, ...input]);
    ttq.methods = methods;
    const src = address.tiktok(id);
    const list = Object.assign([], { _u: src.split('?')[0] });
    for (const [key, value] of Object.entries({ _i: list, _t: Date.now(), _o: {} }))
      ttq[key] = { ...(ttq[key] as object), [id]: value };
    add(src);
    (ttq.page as () => void)();
  }
};
const needs: Record<Exclude<Service, 'search'>, Purpose[]> = {
  gtm: ['statistics', 'marketing'],
  ga: ['statistics'],
  meta: ['marketing'],
  tiktok: ['marketing']
};
/** Loads what the visitor allowed and has not loaded yet. */
export function load(connections: Connections, choice: Choice) {
  const { gtm, ga } = connections;
  if (gtm || ga) tell(choice);
  for (const id of Object.keys(start) as (keyof typeof start)[]) {
    const code = connections[id];
    if (!code || loaded.has(id) || !needs[id].some((p) => choice[p])) continue;
    loaded.add(id);
    start[id](code);
  }
}
/** Names that Meta knows. It keeps all others apart as custom events. */
const standard =
  'AddPaymentInfo AddToCart AddToWishlist CompleteRegistration Contact CustomizeProduct Donate FindLocation InitiateCheckout Lead Purchase Schedule Search StartTrial SubmitApplication Subscribe ViewContent'.split(
    ' '
  );
const pass: Record<Exclude<Service, 'search'>, (event: string) => void> = {
  gtm: (event) => ((window as Outside).dataLayer ??= []).push({ event }),
  ga: (event) => google('event', event),
  meta: (event) => (window as Outside).fbq?.(standard.includes(event) ? 'track' : 'trackCustom', event),
  tiktok: (event) => (window as Outside).ttq && ((window as Outside).ttq!.track as (e: string) => void)(event)
};
const happened: string[] = [];
const passed: Partial<Record<Service, number>> = {};
/**
 * Sends the events of this page to every service that runs, once each. A service that the visitor allows
 * later gets the earlier events of this page too. `sent` hears which services got an event.
 */
export function sendEvents(event?: string, sent: (event: string, to: Service[]) => void = () => {}) {
  if (event) happened.push(event);
  const got = happened.map(() => [] as Service[]);
  for (const id of Object.keys(pass) as (keyof typeof pass)[]) {
    if (!loaded.has(id)) continue;
    for (let i = passed[id] ?? 0; i < happened.length; i++) {
      pass[id](happened[i]);
      got[i].push(id);
    }
    passed[id] = happened.length;
  }
  got.forEach((to, i) => to.length && sent(happened[i], to));
}
/** The owner's own banner asks, so nothing waits and Google gets no answer from here. */
export function loadAll(connections: Connections) {
  for (const id of Object.keys(start) as (keyof typeof start)[]) {
    const code = connections[id];
    if (!code) continue;
    loaded.add(id);
    start[id](code);
  }
}

const name = 'cookie-choice';
const year = 365 * 86_400_000;
/** The saved choice, if it answers everything the banner asks and is less than a year old. */
export function saved(asked: Purpose[], area = () => localStorage, key = name): Choice | null {
  try {
    const { at, ...choice } = JSON.parse(area().getItem(key) ?? '{}') as Choice & { at?: number };
    const fresh = typeof at === 'number' && Date.now() - at < year;
    return fresh && asked.every((p) => typeof choice[p] === 'boolean') ? choice : null;
  } catch {
    return null;
  }
}
export function save(choice: Choice, area = () => localStorage, key = name) {
  try {
    area().setItem(key, JSON.stringify({ ...choice, at: Date.now() }));
  } catch {
    // Without storage the banner asks again on the next page.
  }
}
/** Removes the cookies these services left on this website. Their names start the same way everywhere. */
export function forget(refused: Choice) {
  const names = [
    ...(refused.statistics === false ? ['_ga', '_gid', '_gat'] : []),
    ...(refused.marketing === false ? ['_gcl', '_fbp', '_fbc', '_ttp', '_tt_'] : [])
  ];
  const parts = location.hostname.split('.');
  const domains = ['', ...parts.map((_, i) => '; domain=' + parts.slice(i).join('.'))];
  for (const cookie of document.cookie.split('; ')) {
    const name = cookie.split('=')[0];
    if (names.some((n) => name.startsWith(n)))
      for (const domain of domains) document.cookie = name + '=; max-age=0; path=/' + domain;
  }
}

export type Asking = { value: Choice | null; decide: (choice: Choice) => void };
/** Makes the banner work. `node` contains the banner and, elsewhere, the button that opens it again. */
export function ask(node: HTMLElement, { value, decide }: Asking): Stop & { accept?: (purpose: Purpose) => void } {
  const find = (name: string) => node.querySelector<HTMLElement>('[data-cookies-' + name + ']');
  const banner = find('banner'),
    again = find('again'),
    more = find('more'),
    choose = find('choose'),
    keep = find('keep');
  if (!banner || !again) return nothing;
  const boxes = [...banner.querySelectorAll<HTMLInputElement>('input[name]')];
  const end = new AbortController();
  const on = listen(end.signal);
  let current = value;
  function expand(open: boolean) {
    if (!more || !choose || !keep) return;
    more.hidden = keep.hidden = !open;
    choose.hidden = open;
  }
  function show(open: boolean) {
    banner!.hidden = !open;
    again!.hidden = open;
  }
  function finish(pick: (box: HTMLInputElement) => boolean) {
    current = Object.fromEntries(boxes.map((b) => [b.name, pick(b)]));
    show(false);
    // The button that was pressed is gone, so the keyboard continues from the one that replaces it.
    again!.querySelector('button')?.focus({ preventScroll: true });
    decide(current);
  }
  on(banner, 'click', (e) => {
    const button = (e.target as HTMLElement).closest('button');
    if (!button) return;
    if (button === choose) {
      expand(true);
      boxes[0]?.focus();
    } else if (button === keep) finish((b) => b.checked);
    else finish(() => button.dataset.answer === 'accept');
  });
  on(again, 'click', () => {
    for (const b of boxes) b.checked = !!current?.[b.name as Purpose];
    expand(true);
    show(true);
    banner.focus();
  });
  expand(false);
  show(!value);
  return {
    destroy: () => end.abort(),
    /** Allows one purpose, from a place on the page that needs it. The other answers stay. */
    accept(purpose) {
      const answers = { ...current };
      finish((b) => b.name === purpose || !!answers[b.name as Purpose]);
    }
  };
}
