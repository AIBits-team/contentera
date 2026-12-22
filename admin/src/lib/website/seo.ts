import type { Site, WebPage } from './site';

/** Search and sharing details of one page. */
export type PageSeo = { title?: string; description?: string; image?: string; hidden?: true };
/** Search and sharing details of the whole website. */
export type SiteSeo = { name?: string; url?: string; lang?: string; image?: string; icon?: string };

export const languages: Record<string, string> = {
  en: 'English',
  vi: 'Vietnamese',
  ja: 'Japanese',
  ko: 'Korean',
  zh: 'Chinese',
  th: 'Thai',
  id: 'Indonesian',
  fr: 'French',
  de: 'German',
  es: 'Spanish',
  pt: 'Portuguese',
  it: 'Italian'
};
/** The origin of a public HTTPS address, or an error a person can act on. */
export function origin(value: string) {
  const text = value.trim();
  const url = URL.canParse(text) ? new URL(text) : null;
  if (
    !url ||
    url.protocol !== 'https:' ||
    url.username ||
    url.password ||
    url.port ||
    url.pathname !== '/' ||
    url.search ||
    url.hash ||
    !url.hostname.includes('.')
  )
    throw Error('Enter the web address without a path, such as https://example.com.');
  return url.origin;
}
function details(raw: unknown) {
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) throw Error('Invalid search settings.');
  return raw as Record<string, unknown>;
}
function text(value: unknown, max: number, message: string) {
  if (value === undefined || value === '') return;
  if (typeof value !== 'string' || value.length > max) throw Error(message);
  return value.trim() || undefined;
}
function image(value: unknown) {
  if (value === undefined || value === '') return;
  if (typeof value !== 'string' || !/^[a-z0-9_-]{1,80}$/i.test(value)) throw Error('Choose a library image.');
  return value;
}
function compact<T extends object>(value: T): T | undefined {
  const entries = Object.entries(value).filter(([, v]) => v !== undefined);
  return entries.length ? (Object.fromEntries(entries) as T) : undefined;
}
export function parsePageSeo(raw: unknown): PageSeo | undefined {
  if (raw === undefined) return;
  const d = details(raw);
  return compact<PageSeo>({
    title: text(d.title, 120, 'Use up to 120 characters for the search title.'),
    description: text(d.description, 320, 'Use up to 320 characters for the description.'),
    image: image(d.image),
    hidden: d.hidden === true ? true : undefined
  });
}
export function parseSiteSeo(raw: unknown): SiteSeo | undefined {
  if (raw === undefined) return;
  const d = details(raw);
  if (d.lang !== undefined && (typeof d.lang !== 'string' || !Object.hasOwn(languages, d.lang)))
    throw Error('Choose a website language.');
  const url = text(d.url, 260, 'Enter a shorter web address.');
  return compact<SiteSeo>({
    name: text(d.name, 64, 'Use up to 64 characters for the website name.'),
    url: url && origin(url),
    // English is the default and does not need saving.
    lang: d.lang === 'en' ? undefined : (d.lang as string | undefined),
    image: image(d.image),
    icon: image(d.icon)
  });
}
/** What search engines and social apps receive for a page. */
export function preview(site: Pick<Site, 'seo'>, page: WebPage) {
  const intro = page.blocks.find((b) => ['Hero', 'Text', 'Heading'].includes(b.kind));
  const name = site.seo?.name;
  return {
    title: page.seo?.title ?? (name && page.path !== '/' ? page.name + ' · ' + name : page.name),
    description: page.seo?.description ?? (intro?.text || intro?.heading || page.name).trim().slice(0, 160),
    image: page.seo?.image ?? site.seo?.image ?? page.blocks.find((b) => b.kind === 'Hero' && b.image)?.image,
    url: site.seo?.url ? site.seo.url + page.path : undefined
  };
}
