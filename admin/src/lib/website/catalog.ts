import { parseQuestions, starterQuestions } from './form';
import type { Question } from './questions';
import { checkFonts, parseFonts, parseTextStyles, type SiteFont, type TextStyles } from './fontset';
import { parsePlace } from './places';
export { fonts, fontStack, webfonts } from './fontset';
export const groups = {
  Navigation: ['Header', 'Logo', 'Menu', 'Breadcrumbs', 'Section menu', 'Footer', 'Social links'],
  Basics: [
    'Heading',
    'Text',
    'Rich text',
    'Icon',
    'Badge',
    'Divider',
    'Spacer',
    'Card',
    'Button',
    'Button group'
  ],
  Media: ['Image', 'Animated drawing', 'Gallery', 'Carousel', 'Video', 'YouTube', 'Vimeo', 'Audio', 'Before and after', 'Map', 'Caption'],
  Marketing: [
    'Hero',
    'Flash banner',
    'Features',
    'Logo strip',
    'Testimonials',
    'Stats',
    'Pricing',
    'Comparison table',
    'Team',
    'Timeline',
    'FAQ',
    'Call to action',
    'Newsletter',
    'Popup',
    'Floating button'
  ],
  Content: [
    'Articles',
    'Entry list',
    'Collection list',
    'Article detail',
    'Author',
    'Related posts',
    'Search',
    'Filters',
    'Pagination'
  ],
  Forms: ['Contact', 'Signup', 'Registration', 'Consent'],
  Interactive: ['Tabs', 'Accordion', 'Modal', 'Countdown'],
  Custom: ['HTML and CSS', 'Code', 'Theme section']
} as const;
export type WidgetKind = (typeof groups)[keyof typeof groups][number];
export const legacy = ['Hero', 'Text', 'Articles', 'Newsletter', 'Heading', 'Button', 'Image'];
export const repeatable = [
  'Social links',
  'Gallery',
  'Carousel',
  'Features',
  'Logo strip',
  'Testimonials',
  'Stats',
  'Pricing',
  'Comparison table',
  'Team',
  'Timeline',
  'Before and after',
  'FAQ',
  'Tabs',
  'Accordion'
];
export const feeds = [
  'Collection list',
  'Article detail',
  'Related posts',
  'Search',
  'Filters',
  'Pagination'
];
/** People set these up by hand, so AI does not propose them. */
export const manual = ['HTML and CSS', 'Code', 'Animated drawing', 'Entry list', 'Theme section'];
export const forms = ['Contact', 'Signup', 'Registration', 'Consent'];
export const nav = ['Header', 'Menu', 'Footer', 'Button group', 'Call to action'];
export const defaults = {
  accent: '#194b40',
  paper: '#ffffff',
  ink: '#183c33',
  font: 'Georgia',
  scale: 100,
  space: 24,
  radius: 14,
  width: 1280,
  shadow: 0
};
export type Theme = typeof defaults & {
  look?: 2;
  body?: string;
  /** Content grows with wide windows. Not saved: it grows unless the owner chose a width. */
  grow?: boolean;
  /** Fonts that the owner added to the built-in ones */
  fonts?: SiteFont[];
  text?: TextStyles;
  /** Which colors visitors see. Without it, always the light ones. */
  mode?: (typeof modes)[number];
  /** The colors of the dark version. Without them, they are made from the light ones. */
  dark?: Pick<typeof defaults, 'accent' | 'paper' | 'ink'>;
  /** Buttons of the whole website. What is missing stays as in the theme. */
  buttons?: { style?: (typeof buttonStyles)[number]; shape?: keyof typeof buttonShapes };
};
/** Always dark, as the visitor's device, or as the device until the visitor presses a button in the header. */
export const modes = ['dark', 'device', 'switch'] as const;
export const buttonStyles = ['filled', 'outlined'] as const;
export const buttonShapes = { square: '0px', rounded: '10px', pill: '99px' };
export function grows(theme: Theme) {
  return theme.grow ?? theme.width === defaults.width;
}
export const ranges = {
  scale: [80, 140],
  space: [0, 64],
  radius: [0, 40],
  width: [480, 1600],
  shadow: [0, 24]
};
export type Entry = { label: string; detail: string; url: string; image: string };
export type Options = {
  entries?: Entry[];
  source?: string;
  titleField?: string;
  bodyField?: string;
  filterField?: string;
  match?: string;
  limit?: number;
  /** The content page whose entries a list shows. */
  of?: string;
  focus?: number;
  alt?: string;
  size?: number;
  layout?: string;
  deadline?: string;
  url?: string;
  success?: string;
  consent?: string;
  /** The words on the button of a form. */
  submit?: string;
  questions?: Question[];
  /** The collection was made for this form, so it knows which answers are new or spam. */
  tracked?: boolean;
  shared?: string;
  revision?: number;
  override?: boolean;
  variant?: (typeof heroes)[number];
  shade?: number;
  columns?: number;
  autoplay?: boolean;
  every?: number;
  loop?: boolean;
  ratio?: (typeof ratios)[number];
  from?: string;
  until?: string;
  countdown?: boolean;
  dismiss?: boolean;
  again?: number;
  stick?: boolean;
  hide?: (typeof screens)[number][];
  /** Column titles of a comparison table. */
  heads?: string[];
  /** The highlighted plan, and the words on it. */
  pick?: number;
  tag?: string;
  slides?: boolean;
  marquee?: boolean;
  zoom?: boolean;
  /** Seconds before a popup opens. */
  wait?: number;
  place?: string;
  /** Widgets that a section menu leaves out. */
  omit?: string[];
  /** The picture of a logo in the dark version of the website. */
  darkImage?: string;
};
export const heroes = ['split', 'reverse', 'center', 'cover'] as const;
export const ratios = ['16:9', '4:3', '1:1', '9:16'] as const;
export const screens = ['Phone', 'Tablet', 'Desktop'] as const;
/** Days until a closed message returns. 0 means the next visit. */
export const returns = [0, 1, 7, 30, 365] as const;
/** Settings that editors before document version 10 would drop on save. */
const recent = [
  'variant',
  'shade',
  'columns',
  'autoplay',
  'every',
  'loop',
  'ratio',
  'from',
  'until',
  'countdown',
  'dismiss',
  'again',
  'stick',
  'hide'
] as const satisfies (keyof Options)[];
export function isRecent(block: { kind: string; settings?: Options }) {
  return (
    ['YouTube', 'Flash banner'].includes(block.kind) || recent.some((k) => block.settings?.[k] !== undefined)
  );
}
/** Added in document version 12. */
const latest = ['heads', 'pick', 'tag', 'slides', 'marquee', 'zoom', 'wait', 'place', 'omit'] as const satisfies (keyof Options)[];
export const added = [
  'Vimeo',
  'Audio',
  'Before and after',
  'Map',
  'Comparison table',
  'Team',
  'Timeline',
  'Popup',
  'Floating button',
  'Section menu'
];
export function isLatest(block: { kind: string; settings?: Options }) {
  return added.includes(block.kind) || latest.some((k) => block.settings?.[k] !== undefined);
}
export function entry(label = 'New item', detail = ''): Entry {
  return { label, detail, url: '', image: '' };
}
const examples: Record<string, string[][]> = {
  Features: [
    ['Plan', 'Find your next destination.'],
    ['Explore', 'Go beyond the guidebook.'],
    ['Remember', 'Keep your favorite places.']
  ],
  Pricing: [
    ['Starter', '$9 / month'],
    ['Studio', '$29 / month'],
    ['Team', '$59 / month']
  ],
  Stats: [
    ['24', 'Destinations'],
    ['120', 'Local guides'],
    ['4.9/5', 'Guest rating']
  ],
  FAQ: [
    ['How do I get started?', 'Choose a guide and plan your trip.'],
    ['Can I change my booking?', 'Contact us before departure.']
  ],
  Testimonials: [
    ['Maya', 'The little details made our trip.'],
    ['Eli', 'My favorite way to explore.']
  ],
  'Social links': [['Website', '']],
  'Logo strip': [['North'], ['Studio'], ['West']],
  Gallery: [['Morning'], ['Afternoon'], ['Evening']],
  Carousel: [['Kyoto'], ['Osaka'], ['Nara']],
  'Comparison table': [
    ['Guided walks', 'yes\nyes'],
    ['Private guide', 'no\nyes'],
    ['Group size', '12 people\n4 people']
  ],
  Team: [
    ['Mika', 'Founder\nPlans every route on foot.'],
    ['Daniel', 'Guide\nKnows the best tea rooms.'],
    ['Aiko', 'Guest care\nAnswers within a day.']
  ],
  Timeline: [
    ['2019', 'First walk\nSix guests and one umbrella.'],
    ['2022', 'A studio of our own\nWe opened near the river.'],
    ['Today', 'Twelve routes\nAll led by people who live here.']
  ],
  'Before and after': [['Before'], ['After']]
};
export function initial(kind: string): Options | undefined {
  if (repeatable.includes(kind))
    return {
      ...(kind === 'Comparison table' ? { heads: ['Classic', 'Private'] } : {}),
      entries: (
        examples[kind] ?? [
          ['Overview', 'Start here.'],
          ['Details', 'Learn more.']
        ]
      ).map(([a, b]) => entry(a, b))
    };
  if (feeds.includes(kind))
    return {
      source: 'articles',
      titleField: 'title',
      bodyField: 'summary',
      limit: kind === 'Article detail' ? 1 : 6
    };
  if (forms.includes(kind))
    return {
      source: '',
      questions: starterQuestions(kind),
      ...(kind === 'Consent' ? { consent: 'I agree to the use of my information for this request.' } : {}),
      success: 'Thank you.'
    };
  if (kind === 'Spacer') return { size: 32 };
  if (kind === 'Entry list') return { limit: 6 };
  if (kind === 'Flash banner') return { dismiss: true };
  if (kind === 'Popup') return { wait: 8, again: 7 };
  return undefined;
}
function object(v: unknown) {
  if (!v || typeof v !== 'object' || Array.isArray(v)) throw Error('Invalid widget settings.');
  return v as Record<string, unknown>;
}
function string(v: unknown, max: number) {
  if (typeof v !== 'string' || v.length > max) throw Error('Use up to ' + max + ' characters.');
  return v;
}
function integer(v: unknown, min: number, max: number) {
  if (typeof v !== 'number' || !Number.isInteger(v) || v < min || v > max)
    throw Error('Choose a value between ' + min + ' and ' + max + '.');
  return v;
}
function colors(data: Record<string, unknown>) {
  const color = (k: string) => {
    const value = string(data[k], 7);
    if (!/^#[0-9a-f]{6}$/i.test(value)) throw Error('Choose a valid theme color.');
    return value;
  };
  return { accent: color('accent'), paper: color('paper'), ink: color('ink') };
}
export function theme(raw: unknown): Theme {
  const data = object(raw),
    result: Theme = { ...defaults, ...colors(data) };
  result.font = string(data.font, 40);
  if (data.body !== undefined) result.body = string(data.body, 40);
  const own = parseFonts(data.fonts);
  if (own) result.fonts = own;
  const text = parseTextStyles(data.text);
  if (text) result.text = text;
  checkFonts(result, []);
  if (data.look !== undefined) {
    if (data.look !== 2) throw Error('Unsupported website design.');
    result.look = 2;
  }
  if (data.grow !== undefined) {
    if (typeof data.grow !== 'boolean') throw Error('Choose how the page width behaves.');
    result.grow = data.grow;
  }
  if (data.mode !== undefined) result.mode = oneOf(data.mode, modes, 'Choose what visitors see.');
  if (data.dark !== undefined) result.dark = colors(object(data.dark));
  if (data.buttons !== undefined) {
    const { style, shape } = object(data.buttons);
    const buttons: Theme['buttons'] = {};
    if (style !== undefined) buttons.style = oneOf(style, buttonStyles, 'Choose a button style.');
    if (shape !== undefined) buttons.shape = oneOf(shape, Object.keys(buttonShapes) as (keyof typeof buttonShapes)[], 'Choose a button shape.');
    if (style || shape) result.buttons = buttons;
  }
  for (const k of Object.keys(ranges) as (keyof typeof ranges)[])
    result[k] = integer(data[k], ranges[k][0], ranges[k][1]);
  return result;
}
export function contrast(a: string, b: string) {
  function lum(hex: string) {
    const values = [1, 3, 5]
      .map((i) => parseInt(hex.slice(i, i + 2), 16) / 255)
      .map((v) => (v <= 0.04045 ? v / 12.92 : ((v + 0.055) / 1.055) ** 2.4));
    return values[0] * 0.2126 + values[1] * 0.7152 + values[2] * 0.0722;
  }
  const x = lum(a),
    y = lum(b);
  return (Math.max(x, y) + 0.05) / (Math.min(x, y) + 0.05);
}
function oneOf<T extends string | number>(v: unknown, choices: readonly T[], message: string): T {
  if (!choices.includes(v as T)) throw Error(message);
  return v as T;
}
function moment(v: unknown, message: string) {
  const date = string(v, 40);
  if (date && !Number.isFinite(Date.parse(date))) throw Error(message);
  return date;
}
function https(v: unknown) {
  const url = string(v ?? '', 2048).trim();
  if (url && (!/^https:\/\//i.test(url) || !URL.canParse(url))) throw Error('Enter a full HTTPS address.');
  return url;
}
export function options(raw: unknown): Options {
  const d = object(raw),
    out: Options = {};
  if (d.entries !== undefined) {
    if (!Array.isArray(d.entries) || d.entries.length > 24) throw Error('Use up to 24 entries.');
    out.entries = d.entries.map((value) => {
      const e = object(value),
        image = string(e.image ?? '', 80);
      if (!/^[a-z0-9_-]*$/i.test(image)) throw Error('Choose a library image.');
      return { label: string(e.label, 120), detail: string(e.detail ?? '', 2000), url: https(e.url), image };
    });
  }
  for (const key of ['source', 'titleField', 'bodyField', 'filterField'] as const)
    if (d[key] !== undefined) {
      const v = string(d[key], 64);
      if (v && !/^[a-z][a-z0-9_]*$/i.test(v)) throw Error('Choose a collection or field name.');
      out[key] = v;
    }
  for (const key of ['alt', 'success', 'consent', 'shared', 'match'] as const)
    if (d[key] !== undefined) out[key] = string(d[key], 320);
  if (d.submit) out.submit = string(d.submit, 40);
  if (d.tracked === true) out.tracked = true;
  if (d.questions !== undefined) out.questions = parseQuestions(d.questions);
  if (d.url !== undefined) out.url = https(d.url);
  if (d.focus !== undefined) out.focus = integer(d.focus, 0, 100);
  if (d.limit !== undefined) out.limit = integer(d.limit, 1, 24);
  if (d.of) {
    out.of = string(d.of, 80);
    if (!/^[a-z0-9_-]+$/i.test(out.of)) throw Error('Choose a content page.');
  }
  if (d.size !== undefined) out.size = integer(d.size, 0, 240);
  if (d.revision !== undefined) out.revision = integer(d.revision, 1, 100000);
  if (d.override === true) out.override = true;
  if (d.deadline !== undefined) {
    out.deadline = moment(d.deadline, 'Choose an end date.');
  }
  if (d.layout !== undefined) {
    if (!['Grid', 'Stack', 'Wide', 'Contain'].includes(String(d.layout)))
      throw Error('Invalid widget style.');
    out.layout = string(d.layout, 12);
  }
  if (d.variant !== undefined) out.variant = oneOf(d.variant, heroes, 'Choose a banner style.');
  if (d.ratio !== undefined) out.ratio = oneOf(d.ratio, ratios, 'Choose a video shape.');
  if (d.again !== undefined) out.again = oneOf(d.again, returns, 'Choose when the message returns.');
  // White text stays readable on any photo from 55% upwards.
  if (d.shade !== undefined) out.shade = integer(d.shade, 55, 95);
  if (d.columns !== undefined) out.columns = integer(d.columns, 1, 3);
  if (d.every !== undefined) out.every = integer(d.every, 3, 15);
  for (const key of ['autoplay', 'loop', 'countdown', 'dismiss', 'stick', 'slides', 'marquee', 'zoom'] as const)
    if (d[key] === true) out[key] = true;
  for (const key of ['from', 'until'] as const)
    if (d[key]) out[key] = moment(d[key], 'Choose a valid date.');
  if (out.from && out.until && Date.parse(out.until) <= Date.parse(out.from))
    throw Error('Choose an end date after the start date.');
  if (d.heads !== undefined) {
    if (!Array.isArray(d.heads) || !d.heads.length || d.heads.length > 5) throw Error('Use 1 to 5 columns.');
    out.heads = d.heads.map((h) => string(h, 60));
  }
  if (d.pick !== undefined) out.pick = integer(d.pick, 0, 23);
  if (d.tag !== undefined) out.tag = string(d.tag, 40);
  if (d.wait !== undefined) out.wait = integer(d.wait, 3, 120);
  if (d.place) {
    out.place = string(d.place, 2048);
    if (!parsePlace(out.place)) throw Error('Paste a map link, or type a latitude and longitude.');
  }
  if (d.darkImage !== undefined && d.darkImage !== '') {
    const image = string(d.darkImage, 80);
    if (!/^[a-z0-9_-]+$/i.test(image)) throw Error('Choose a library image.');
    out.darkImage = image;
  }
  if (d.omit !== undefined) {
    if (!Array.isArray(d.omit) || d.omit.length > 120) throw Error('Choose sections for the menu.');
    const omit = d.omit.filter((v): v is string => typeof v === 'string' && /^[a-z0-9_-]{1,90}$/i.test(v));
    if (omit.length) out.omit = omit;
  }
  if (d.hide !== undefined) {
    if (!Array.isArray(d.hide)) throw Error('Choose screens to hide this on.');
    const hide = screens.filter((s) => (d.hide as unknown[]).includes(s));
    if (hide.length === screens.length) throw Error('Keep this visible on at least one screen size.');
    if (hide.length) out.hide = hide;
  }
  return out;
}

// Static code widgets accept a small formatting vocabulary. They never need
// parent DOM access, script execution, navigation or network capabilities.
export function staticDocument(source: string) {
  const unmatched = source.replace(
    /<\/?(?:div|section|article|span|p|h[1-6]|ul|li|ol|strong|em|small|style|br|hr)(?: class="[a-zA-Z0-9 _-]+")?\s*\/?>/g,
    ''
  );
  if (unmatched.includes('<') || /@import|url\s*\(/i.test(source))
    throw Error('Use simple text tags, class names and local CSS only.');
  return (
    "<!doctype html><html><head><meta charset=\"utf-8\"><meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'; base-uri 'none'; form-action 'none'\"><style>body{margin:0;font:16px system-ui;overflow-wrap:anywhere}@media(prefers-reduced-motion:reduce){*{animation:none!important;transition:none!important}}</style></head><body>" +
    source +
    '</body></html>'
  );
}
