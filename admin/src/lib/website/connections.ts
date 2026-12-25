import { elementName, isBox, nodeName, runsCode, whenRuns, type ElementCode } from './element';
import type { Block, Site } from './site';
import type { Snippet } from './snippets';

/** What a visitor can allow. Everything else on a website works without asking. */
export const purposes = ['statistics', 'marketing'] as const;
export type Purpose = (typeof purposes)[number];
export type Service = 'gtm' | 'ga' | 'meta' | 'tiktok' | 'search';
export type Connections = Partial<Record<Service, string>>;
export type Banner = {
  title?: string;
  text?: string;
  accept?: string;
  refuse?: string;
  /** In the corner instead of over the full width. */
  corner?: true;
  /** The page with the privacy policy. */
  privacy?: string;
  /** The owner shows another banner, so services load right away. */
  own?: true;
};
type Details = {
  name: string;
  what: string;
  label: string;
  example: string;
  pattern: RegExp;
  where: string;
  wrong: string;
  /** Any one of these is enough. Empty: it runs no code and needs no permission. */
  needs: readonly Purpose[];
};
export const services: Record<Service, Details> = {
  gtm: {
    name: 'Google Tag Manager',
    what: 'Manages many tools in one place',
    label: 'Container ID',
    example: 'GTM-XXXXXXX',
    pattern: /^GTM-[A-Z0-9]{4,10}$/,
    where: 'In Tag Manager, at the top of your workspace.',
    wrong: 'A container ID starts with GTM-.',
    needs: purposes
  },
  ga: {
    name: 'Google Analytics',
    what: 'Counts visits and pages',
    label: 'Measurement ID',
    example: 'G-XXXXXXXXXX',
    pattern: /^G-[A-Z0-9]{6,12}$/,
    where: 'In Analytics, under Admin, Data streams.',
    wrong: 'A measurement ID starts with G-.',
    needs: ['statistics']
  },
  meta: {
    name: 'Meta Pixel',
    what: 'Measures Facebook and Instagram ads',
    label: 'Pixel ID',
    example: 'Only digits',
    pattern: /^[0-9]{10,20}$/,
    where: 'In Meta Events Manager, under Data sources.',
    wrong: 'A Pixel ID has only digits.',
    needs: ['marketing']
  },
  tiktok: {
    name: 'TikTok Pixel',
    what: 'Measures TikTok ads',
    label: 'Pixel ID',
    example: 'Letters and digits',
    pattern: /^[A-Z0-9]{15,30}$/,
    where: 'In TikTok Ads Manager, under Tools, Events.',
    wrong: 'A TikTok Pixel ID has only letters and digits.',
    needs: ['marketing']
  },
  search: {
    name: 'Google Search Console',
    what: 'Proves that this website is yours',
    label: 'Verification code',
    example: 'Paste the code or the whole tag',
    pattern: /^[A-Za-z0-9_-]{20,90}$/,
    where: 'In Search Console, choose HTML tag as the method.',
    wrong: 'Paste the code from the HTML tag method.',
    needs: []
  }
};
export const serviceIds = Object.keys(services) as Service[];
export const nameOf = (id: Service) => services[id].name;
/** The purposes in a sentence, such as "statistics or marketing". */
export const reasons = (id: Service) => services[id].needs.join(' or ');

/** The ID in what someone pasted, or an error that says what is wrong with it. */
export function readCode(service: Service, input: string) {
  const text = input.trim();
  const code =
    service === 'search' ? (/content=["']([^"']+)["']/.exec(text)?.[1] ?? text).trim() : text.toUpperCase();
  const { pattern, wrong } = services[service];
  if (pattern.test(code)) return code;
  throw Error((service === 'gtm' && code.startsWith('G-') ? 'This is a Google Analytics ID. ' : '') + wrong);
}
function details(raw: unknown) {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) throw Error('Invalid connections.');
  return raw as Record<string, unknown>;
}
/** Only known services with a valid ID. The document never holds code. */
export function parseConnections(raw: unknown): Connections | undefined {
  if (raw === undefined) return;
  const d = details(raw);
  if (Object.keys(d).some((k) => !Object.hasOwn(services, k))) throw Error('Unknown service.');
  const result: Connections = {};
  for (const id of serviceIds) {
    const code = d[id];
    if (code === undefined || code === '') continue;
    if (typeof code !== 'string') throw Error(services[id].wrong);
    result[id] = readCode(id, code);
  }
  return Object.keys(result).length ? result : undefined;
}
export const limits = { title: 80, text: 400, accept: 40, refuse: 40 };
export function parseBanner(raw: unknown, pages: Set<string>): Banner | undefined {
  if (raw === undefined) return;
  const d = details(raw);
  const result: Banner = {};
  for (const [key, max] of Object.entries(limits) as [keyof typeof limits, number][]) {
    const text = d[key];
    if (text === undefined) continue;
    if (typeof text !== 'string' || text.length > max)
      throw Error('Use up to ' + max + ' characters for the ' + key + ' of the cookie banner.');
    if (text.trim()) result[key] = text.trim();
  }
  if (d.corner === true) result.corner = true;
  // A page can be removed later. The banner then has no link.
  if (typeof d.privacy === 'string' && pages.has(d.privacy)) result.privacy = d.privacy;
  if (d.own === true) result.own = true;
  return Object.keys(result).length ? result : undefined;
}

type Coded = Partial<Pick<Site, 'connections' | 'code' | 'pages' | 'package'>>;
/** Connected services that run their own code on the website. */
export function outside(site: Pick<Site, 'connections'>) {
  return serviceIds.flatMap((id) => {
    const code = site.connections?.[id];
    return code && services[id].needs.length ? [{ id, code }] : [];
  });
}
/** Custom code that is on and has a page to run on. */
export function snippets(site: Coded): Snippet[] {
  return (site.code ?? []).flatMap((s) => {
    const pages = s.pages && site.pages ? site.pages.map((p) => p.id).filter((id) => s.pages!.includes(id)) : s.pages;
    return s.off || pages?.length === 0 ? [] : [pages ? { ...s, pages } : s];
  });
}
/** Code that the owner put on one element, or a Code widget. */
export type Placed = { page: string; index: number; node: string; name: string; box: boolean; block: Block };
function placed(site: Coded): Placed[] {
  return (site.pages ?? []).flatMap((page) =>
    page.blocks.flatMap((block, index) =>
      isBox(block) || runsCode(block)
        ? [{ page: page.id, index, node: nodeName(page, index), name: elementName(block, page), box: isBox(block), block }]
        : []
    )
  );
}
/** Everything in a Code widget, for a review. */
export const boxText = ({ html, js, css }: ElementCode) =>
  [
    ['HTML', html],
    ['JavaScript', js],
    ['Stylesheet', css]
  ]
    .flatMap(([name, text]) => (text ? [name + '\n' + text] : []))
    .join('\n\n');
export type Outside = {
  /** Stays the same when the code changes. */
  key: string;
  name: string;
  needs: readonly Purpose[];
  /** Everything a review has to see again after a change. */
  sign: string;
  code: string;
} & (
  | { service: Service; snippet?: undefined; element?: undefined; theme?: undefined }
  | { snippet: Snippet; service?: undefined; element?: undefined; theme?: undefined }
  | { element: Placed; service?: undefined; snippet?: undefined; theme?: undefined }
  /** A script of the website's theme. The document has only its digest, and the installed theme the code. */
  | { theme: { id: string; name: string; version: string; file: string; on: string }; service?: undefined; snippet?: undefined; element?: undefined }
);
/** All code on a website that Contentera did not write: connected services, custom code, code on elements, then scripts of the theme. */
export function codes(site: Coded): Outside[] {
  return [
    ...outside(site).map(({ id, code }) => ({
      key: id,
      name: nameOf(id),
      needs: services[id].needs,
      sign: id + ':' + code,
      service: id,
      code
    })),
    ...snippets(site).map((snippet) => {
      const { id, name, code, place, needs, pages } = snippet;
      return {
        key: 'code:' + id,
        name,
        needs: needs === 'necessary' ? [] : [needs],
        sign: 'code:' + id + ':' + JSON.stringify([code, place, needs, pages ?? null]),
        snippet,
        code
      };
    }),
    ...placed(site).map((element) => {
      const { page, node, name, box, block } = element;
      const { js = '', html = '', css = '', on, needs = 'marketing' } = block.code!;
      return {
        key: 'element:' + page + ':' + node,
        name,
        needs: needs === 'necessary' ? [] : [needs],
        sign: 'element:' + page + ':' + node + ':' + JSON.stringify(box ? [html, js, css, needs] : [js, on, needs]),
        element,
        code: box ? boxText(block.code!) : js
      };
    }),
    ...Object.entries(site.package?.scripts ?? {}).map(([file, { label, digest, on }]) => {
      const { id, name, version } = site.package!;
      const key = 'theme:' + id + ':' + file;
      return { key, name: label, needs: [], sign: key + ':' + digest, theme: { id, name, version, file, on }, code: '' };
    })
  ];
}
/** What each piece of outside code needs from the security rules of the pages. A closed box has its own, and scripts of a theme get nothing more. */
export const uses = (site: Coded) => codes(site).map((s) => s.service ?? (s.theme ? 'theme' : s.element?.box ? 'box' : 'code'));
/** Names all outside code exactly. Publishing repeats it, so only reviewed code goes live. */
export const signature = (site: Coded) => codes(site).map((s) => s.sign);
/** What the banner has to ask, in the order it shows. */
export const asks = (site: Coded): Purpose[] => purposes.filter((p) => codes(site).some(({ needs }) => needs.includes(p)));
/** The website without outside code and without the banner. The Search Console code is only text and stays. */
export function withoutOutside(site: Site): Site {
  const search = site.connections?.search;
  const rest = { ...site, connections: search ? { search } : undefined };
  delete rest.banner;
  delete rest.code;
  if (rest.package) rest.package = { ...rest.package, scripts: undefined };
  rest.pages = site.pages.map((p) => ({
    ...p,
    blocks: p.blocks.map((b) => {
      if (!isBox(b) && !runsCode(b)) return b;
      const { css, tailwind } = b.code!;
      const plain = { ...b };
      delete plain.code;
      return b.kind !== 'Code' && (css || tailwind) ? { ...plain, code: { tailwind, css } } : plain;
    })
  }));
  return rest;
}
/** Services that Tag Manager often contains too, so visits would count twice. */
export const doubled = ({ gtm, ...others }: Connections = {}) =>
  gtm ? serviceIds.filter((id) => id !== 'search' && others[id as keyof typeof others]) : [];

const english = {
  title: 'Your choice about cookies',
  both: 'We would like to count visits and see if our ads work. You decide.',
  onlyStatistics: 'We would like to count visits. You decide.',
  onlyMarketing: 'We would like to see if our ads work. You decide.',
  accept: 'Accept all',
  refuse: 'Only necessary',
  choose: 'Choose',
  save: 'Save my choice',
  again: 'Cookie choices',
  necessary: ['Necessary', 'Needed for the website to work.'],
  statistics: ['Statistics', 'Shows which pages people read.'],
  marketing: ['Marketing', 'Shows if ads work, and can show you related ads.'],
  boxNote: {
    statistics: 'This part comes from another provider. It loads after you accept statistics.',
    marketing: 'This part comes from another provider. It loads after you accept marketing.'
  },
  boxAccept: { statistics: 'Accept statistics and show it', marketing: 'Accept marketing and show it' }
};
const vietnamese: typeof english = {
  title: 'Lựa chọn của bạn về cookie',
  both: 'Chúng tôi muốn đếm lượt truy cập và xem quảng cáo có hiệu quả không. Bạn là người quyết định.',
  onlyStatistics: 'Chúng tôi muốn đếm lượt truy cập. Bạn là người quyết định.',
  onlyMarketing: 'Chúng tôi muốn xem quảng cáo có hiệu quả không. Bạn là người quyết định.',
  accept: 'Chấp nhận tất cả',
  refuse: 'Chỉ cookie cần thiết',
  choose: 'Tùy chọn',
  save: 'Lưu lựa chọn',
  again: 'Lựa chọn cookie',
  necessary: ['Cần thiết', 'Cần để trang web hoạt động.'],
  statistics: ['Thống kê', 'Cho biết mọi người đọc trang nào.'],
  marketing: ['Tiếp thị', 'Cho biết quảng cáo có hiệu quả không và có thể hiển thị quảng cáo liên quan.'],
  boxNote: {
    statistics: 'Phần này do nhà cung cấp khác cung cấp. Nội dung sẽ hiện sau khi bạn chấp nhận mục thống kê.',
    marketing: 'Phần này do nhà cung cấp khác cung cấp. Nội dung sẽ hiện sau khi bạn chấp nhận mục tiếp thị.'
  },
  boxAccept: { statistics: 'Chấp nhận thống kê và hiển thị', marketing: 'Chấp nhận tiếp thị và hiển thị' }
};
/** The words of the banner: the owner's own, or the suggested ones in the language of the website. */
export function wording(site: Coded & Pick<Site, 'banner' | 'seo'>) {
  const words = site.seo?.lang === 'vi' ? vietnamese : english;
  const asked = asks(site);
  const text =
    asked.length === 1 ? (asked[0] === 'statistics' ? words.onlyStatistics : words.onlyMarketing) : words.both;
  const { title, accept, refuse } = { ...words, ...site.banner };
  return { ...words, title, accept, refuse, text: site.banner?.text ?? text };
}
const whenAllowed = (needs: Snippet['needs'], site: Pick<Site, 'banner'>) =>
  needs === 'necessary' || site.banner?.own ? 'right away' : 'after ' + needs + ' is accepted';
/** Where and when the code of an element runs, in one line. */
export function whereElement({ page, box, block }: Placed, site: Pick<Site, 'pages' | 'banner'>) {
  const name = site.pages.find((p) => p.id === page)?.name;
  const { on = 'click', needs = 'marketing' } = block.code!;
  return name + ', ' + (box ? 'Code widget' : whenRuns[on]) + ', ' + whenAllowed(needs, site);
}
/** Every event on the pages, with its element. */
export function signals(site: Pick<Site, 'pages'>) {
  return site.pages.flatMap((page) =>
    page.blocks.flatMap((b, index) =>
      (b.events ?? []).map((e, n) => ({
        key: page.id + ':' + index + ':' + n,
        page: page.id,
        index,
        name: e.name,
        on: e.on,
        note: page.name + ', ' + elementName(b, page) + ', ' + whenRuns[e.on]
      }))
    )
  );
}
/** Where and when custom code runs, in one line. */
export function whereRuns({ pages, place, needs }: Snippet, site: Pick<Site, 'pages' | 'banner'>) {
  const names = pages && site.pages.filter((p) => pages.includes(p.id)).map((p) => p.name);
  const where = !names ? 'Whole website' : names.length ? names.join(', ') : 'No pages';
  const when = whenAllowed(needs, site);
  return where + ', ' + { head: 'in the head', start: 'start of the page', end: 'end of the page' }[place] + ', ' + when;
}
