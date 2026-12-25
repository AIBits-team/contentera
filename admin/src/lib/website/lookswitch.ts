/**
 * Light and dark on a published page. The page follows the visitor's device by itself. This small script runs
 * in the head, so that a visitor who chose the other version never sees the wrong one first.
 */
export const moon = 'M20.5 14.2A8.5 8.5 0 1 1 9.8 3.5a6.8 6.8 0 0 0 10.7 10.7Z';
export const switchName: Record<string, string> = { en: 'Dark version', vi: 'Phiên bản tối' };
/** The place that a theme gives the button in its header, in HTML that was checked. */
const place = /<theme-switch(?:\s[^>]*)?><\/theme-switch>/g;
const button = (dark: boolean) =>
  '<button type="button" class="theme-look" data-look-switch aria-label="' + switchName.en + '" aria-pressed="' + dark +
  '"><svg width="20" height="20" viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" aria-hidden="true"><path d="' + moon + '"></path></svg></button>';
/**
 * Puts the button into a section that a theme drew. A header without a place for it gets the button at its end.
 * `show` is false for a website without the button.
 */
export function withSwitch(html: string, show: boolean, header: boolean, dark = false) {
  const found = html.search(place) >= 0;
  const text = html.replace(place, () => (show ? button(dark) : ''));
  return show && header && !found ? '<div class="theme-row"><div>' + text + '</div>' + button(dark) + '</div>' : text;
}
/** Shows a picture that has a dark partner twice. The styles of the website hide one of them. */
export function withDarkPicture(html: string, light: string, dark: { src: string; srcset?: string }) {
  return html.replace(/<img\b[^>]*>/g, (img) => {
    if (!img.includes(' src="' + light + '"')) return img;
    const other = img
      .replace(/ srcset="[^"]*"/, dark.srcset ? ' srcset="' + dark.srcset + '"' : '')
      .replace(' src="' + light + '"', ' src="' + dark.src + '"');
    const only = (tag: string, name: string) => (/ class="/.test(tag) ? tag.replace(' class="', ' class="' + name + ' ') : tag.replace('<img', '<img class="' + name + '"'));
    return only(img, 'theme-light') + only(other, 'theme-dark');
  });
}

const key = 'contentera-look';
type Look = 'light' | 'dark';
export function follow() {
  const root = document.documentElement;
  const device = matchMedia('(prefers-color-scheme: dark)');
  const read = (value: string | null) => {
    if (value === 'light' || value === 'dark') root.dataset.look = value;
    else delete root.dataset.look;
  };
  const isDark = () => (root.dataset.look ? root.dataset.look === 'dark' : device.matches);
  const buttons = () => document.querySelectorAll('[data-look-switch]');
  /** A Code widget is a closed document of its own, so it has to be told. */
  const boxes = () => document.querySelectorAll<HTMLIFrameElement>('iframe[data-box]');
  const send = (box: HTMLIFrameElement) => root.dataset.look && box.contentWindow?.postMessage({ look: root.dataset.look }, '*');
  const tell = () => {
    boxes().forEach(send);
    buttons().forEach((b) => b.setAttribute('aria-pressed', String(isDark())));
  };
  // A box says its height when it is there.
  addEventListener('message', (e) => boxes().forEach((box) => box.contentWindow === e.source && send(box)));
  // Some browsers refuse storage. Then the choice lasts until the next page.
  try {
    read(localStorage.getItem(key));
  } catch {
    /* the device decides */
  }
  document.addEventListener('click', (e) => {
    if (!(e.target as Element).closest?.('[data-look-switch]')) return;
    const look: Look = isDark() ? 'light' : 'dark';
    read(look);
    try {
      localStorage.setItem(key, look);
    } catch {
      /* see above */
    }
    tell();
  });
  addEventListener('storage', (e) => {
    if (e.key !== key) return;
    read(e.newValue);
    tell();
  });
  device.addEventListener('change', tell);
  document.addEventListener('DOMContentLoaded', () => {
    const name = switchName[root.lang.slice(0, 2)];
    if (name) buttons().forEach((b) => b.setAttribute('aria-label', name));
    tell();
  });
}
