import type { Site, WebPage } from './site';

/** A website that visitors can install, and that works without a connection. */
export type App = {
  /** Shown under the icon on a phone. Without it, the start of the website's name. */
  name?: string;
  /** Without it, the accent color of the theme. */
  color?: string;
  /** Uses the first letter as the icon, although the website has an icon of its own. */
  letter?: true;
  /** The website does not offer to install itself. */
  quiet?: true;
  /** Pages that work without a connection even if a visitor never opened them. */
  pages: string[];
};
/** Phones cut longer names. */
export const longest = 12;
/** Phones show a smaller icon blurred. */
export const iconSize = 512;

export const appColors = ['#0b4f8a', '#1d1d1f'];

export function parseApp(raw: unknown, pages: WebPage[]): App | undefined {
  if (raw === undefined) return;
  if (!raw || typeof raw !== 'object' || Array.isArray(raw)) throw Error('Invalid app settings.');
  const { name, color, letter, quiet, pages: chosen } = raw as Record<string, unknown>;
  if (name !== undefined && (typeof name !== 'string' || [...name].length > longest))
    throw Error('Use up to ' + longest + ' letters for the name under the icon.');
  if (color !== undefined && (typeof color !== 'string' || !/^#[0-9a-f]{6}$/i.test(color)))
    throw Error('Choose a valid color for the app.');
  if (!Array.isArray(chosen)) throw Error('Choose the pages that work offline.');
  return {
    ...(name?.trim() ? { name: name.trim() } : {}),
    ...(color ? { color } : {}),
    ...(letter === true ? { letter } : {}),
    ...(quiet === true ? { quiet } : {}),
    // A page that was deleted needs no decision.
    pages: savable(pages).flatMap((p) => (chosen.includes(p.id) ? [p.id] : []))
  };
}
/** A content page stands for all its entries, and those are saved when a visitor opens them. */
export const savable = (pages: WebPage[]) => pages.filter((p) => !p.entries);

const bar = (page: WebPage) => page.blocks.find((b) => b.kind === 'Header' || b.kind === 'Logo');
export const siteName = ({ seo, pages }: Pick<Site, 'seo' | 'pages'>) => (seo?.name ?? bar(pages[0])?.heading ?? pages[0].name).trim();
export function appName(site: Pick<Site, 'seo' | 'pages' | 'app'>) {
  if (site.app?.name) return site.app.name;
  const name = siteName(site);
  if ([...name].length <= longest) return name;
  // Whole words look better than a cut one.
  const words = [...name].slice(0, longest + 1).join('').split(/[\s,.:;–—-]+/);
  return words.length > 1 ? words.slice(0, -1).join(' ') : [...name].slice(0, longest).join('');
}

const words = {
  en: {
    take: (name: string) => 'Take ' + name + ' with you',
    why: 'Opens from your own screen, also without a connection.',
    install: 'Install app',
    title: (name: string) => 'Install ' + name,
    steps: 'Two steps in your browser',
    share: ['Tap ', 'Share', '. It can be in the menu.'],
    add: ['Choose ', 'Add to Home Screen', ', then Add.'],
    done: 'Done',
    offline: 'You are offline',
    missing: 'This page is not saved on your device yet. It opens when you have a connection again.',
    again: 'Try again',
    saved: 'Pages you can read now'
  },
  vi: {
    take: (name: string) => 'Mang ' + name + ' theo bạn',
    why: 'Mở ngay từ màn hình của bạn, kể cả khi không có mạng.',
    install: 'Cài ứng dụng',
    title: (name: string) => 'Cài ' + name,
    steps: 'Hai bước trong trình duyệt',
    share: ['Chạm ', 'Chia sẻ', '. Nút này có thể nằm trong menu.'],
    add: ['Chọn ', 'Thêm vào MH chính', ', rồi chạm Thêm.'],
    done: 'Xong',
    offline: 'Bạn đang ngoại tuyến',
    missing: 'Trang này chưa được lưu trên thiết bị của bạn. Trang sẽ mở khi có mạng trở lại.',
    again: 'Thử lại',
    saved: 'Các trang bạn có thể đọc ngay'
  }
};
/** What an installable website says to visitors, in its language. */
export const appWords = (lang = 'en') => (/^vi\b/i.test(lang) ? words.vi : words.en);
