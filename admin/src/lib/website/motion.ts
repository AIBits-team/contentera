/**
 * Animations and conditions as checked settings. They read as one sentence:
 * play this effect, when this happens, only if these are true.
 */
import { screens } from './catalog';
export const effects = {
  fade: 'Fade in',
  slide: 'Slide in',
  zoom: 'Zoom in',
  focus: 'Come into focus',
  flip: 'Flip in',
  reveal: 'Reveal text',
  count: 'Count up',
  float: 'Float gently',
  parallax: 'Move slower than the page'
} as const;
export const triggers = {
  view: 'It scrolls into view',
  load: 'The page opens',
  delay: 'Some time has passed',
  hover: 'The visitor points at it',
  click: 'The visitor clicks it',
  scroll: 'The visitor scrolls, in step with it'
} as const;
export const repeats = { once: 'Once per page', visit: 'Once per visit', always: 'Every time' } as const;
export const sides = { up: 'From below', down: 'From above', left: 'From the right', right: 'From the left' } as const;
export type Effect = keyof typeof effects;
export type Trigger = keyof typeof triggers;
export type Rules = {
  on?: (typeof screens)[number][];
  from?: string;
  until?: string;
  campaign?: string;
  visitor?: 'first' | 'returning';
};
export type Motion = {
  effect: Effect;
  when: Trigger;
  repeat: keyof typeof repeats;
  side?: keyof typeof sides;
  time?: number;
  delay?: number;
  distance?: number;
  stagger?: number;
  rules?: Rules;
};
export const most = 3;
export const limits = { time: [100, 5000], delay: [0, 30000], distance: [4, 200], stagger: [0, 500] } as const;
export const directed: Effect[] = ['slide', 'flip'];
export const measured: Effect[] = ['slide', 'zoom', 'focus', 'float', 'parallax'];

/** Triggers that make sense for an effect. */
export function starts(effect: Effect): Trigger[] {
  if (effect === 'parallax') return ['scroll'];
  const all = Object.keys(triggers) as Trigger[];
  return ['count', 'float', 'reveal'].includes(effect) ? all.filter((t) => t !== 'scroll') : all;
}

function object(v: unknown) {
  if (!v || typeof v !== 'object' || Array.isArray(v)) throw Error('Invalid animation settings.');
  return v as Record<string, unknown>;
}
function choice<T extends string>(v: unknown, from: Record<T, string>, message: string): T {
  if (typeof v !== 'string' || !Object.hasOwn(from, v)) throw Error(message);
  return v as T;
}
export function parseRules(raw: unknown): Rules | undefined {
  if (raw === undefined) return;
  const d = object(raw),
    out: Rules = {};
  if (d.on !== undefined) {
    if (!Array.isArray(d.on)) throw Error('Choose at least one screen size.');
    const on = screens.filter((s) => (d.on as unknown[]).includes(s));
    if (!on.length) throw Error('Choose at least one screen size.');
    if (on.length < screens.length) out.on = on;
  }
  for (const key of ['from', 'until'] as const)
    if (d[key]) {
      const date = d[key];
      if (typeof date !== 'string' || date.length > 40 || !Number.isFinite(Date.parse(date)))
        throw Error('Choose a valid date.');
      out[key] = date;
    }
  if (out.from && out.until && Date.parse(out.until) <= Date.parse(out.from))
    throw Error('Choose an end date after the start date.');
  if (d.campaign) {
    if (typeof d.campaign !== 'string' || !/^[\w .+~-]{1,80}$/.test(d.campaign.trim()))
      throw Error('Use letters, numbers, spaces, dots and dashes in a campaign tag.');
    out.campaign = d.campaign.trim();
  }
  if (d.visitor !== undefined)
    out.visitor = choice(d.visitor, { first: '', returning: '' }, 'Choose first or returning visitors.');
  return Object.keys(out).length ? out : undefined;
}
export function parseMotions(raw: unknown): Motion[] | undefined {
  if (raw === undefined) return;
  if (!Array.isArray(raw) || raw.length > most) throw Error('Use up to ' + most + ' animations on one element.');
  const list = raw.map((value) => {
    const d = object(value);
    const effect = choice(d.effect, effects, 'Choose an animation effect.');
    const when = choice(d.when, triggers, 'Choose when the animation starts.');
    if (!starts(effect).includes(when)) throw Error('Choose another start for this effect.');
    const out: Motion = { effect, when, repeat: choice(d.repeat ?? 'once', repeats, 'Choose how often it plays.') };
    if (d.side !== undefined) out.side = choice(d.side, sides, 'Choose a direction.');
    for (const key of ['time', 'delay', 'distance', 'stagger'] as const) {
      const n = d[key];
      if (n === undefined) continue;
      const [min, max] = limits[key];
      if (typeof n !== 'number' || !Number.isInteger(n) || n < min || n > max)
        throw Error('Choose a value between ' + min + ' and ' + max + '.');
      out[key] = n;
    }
    const rules = parseRules(d.rules);
    if (rules) out.rules = rules;
    return out;
  });
  return list.length ? list : undefined;
}
export function newMotion(kind: string): Motion {
  return kind === 'Stats'
    ? { effect: 'count', when: 'view', repeat: 'once' }
    : { effect: 'slide', when: 'view', repeat: 'once', side: 'up' };
}
const names = { Phone: 'phones', Tablet: 'tablets', Desktop: 'computers' };
const day = (v: string) => new Date(v).toLocaleDateString([], { day: 'numeric', month: 'short', year: 'numeric' });
/** The conditions as the end of a sentence, or nothing. `visits` is off until the owner allows the marker. */
export function describeRules(rules: Rules | undefined, visits: boolean) {
  if (!rules) return '';
  const parts = [];
  if (rules.on) parts.push('on ' + rules.on.map((s) => names[s]).join(' and '));
  if (rules.from && rules.until) parts.push('between ' + day(rules.from) + ' and ' + day(rules.until));
  else if (rules.from) parts.push('from ' + day(rules.from));
  else if (rules.until) parts.push('until ' + day(rules.until));
  if (rules.campaign) parts.push('for the campaign ' + rules.campaign);
  if (rules.visitor && visits) parts.push(rules.visitor === 'first' ? 'on a first visit' : 'for returning visitors');
  return parts.length ? 'only ' + parts.join(', ') : '';
}
export function describe(m: Motion, visits: boolean) {
  const when = {
    view: 'when it scrolls into view',
    load: 'when the page opens',
    delay: 'after ' + (m.delay ?? 0) / 1000 + ' seconds',
    hover: 'when the visitor points at it',
    click: 'when the visitor clicks it',
    scroll: 'as the visitor scrolls'
  }[m.when];
  const rules = describeRules(m.rules, visits);
  // The parallax name already mentions scrolling.
  return effects[m.effect] + (m.effect === 'parallax' ? '' : ' ' + when) + (rules ? ', ' + rules : '') + '.';
}
