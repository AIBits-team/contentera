import DOMPurify from 'dompurify';

/** Only documents explicitly written by Studio are markup. Legacy text stays literal. */
export const marker = '<!--contentera:studio-v1-->';
export const isRich = (value: unknown): value is string => typeof value === 'string' && value.startsWith(marker);
export const imageSource = (src: unknown): src is string =>
  typeof src === 'string' && /^data:image\/(?:webp|png|jpeg);base64,[a-zA-Z0-9+/]+=*$/.test(src);

export interface Picture {
  src: string;
  alt: string;
  caption: string;
}

export function sanitize(input: string) {
  const root =
    DOMPurify.sanitize(input, {
      RETURN_DOM: true,
      ALLOWED_TAGS: [
        'p',
        'h2',
        'h3',
        'blockquote',
        'strong',
        'em',
        's',
        'u',
        'code',
        'pre',
        'br',
        'hr',
        'a',
        'ul',
        'ol',
        'li',
        'figure',
        'figcaption',
        'img',
        'table',
        'thead',
        'tbody',
        'tr',
        'td',
        'th'
      ],
      ALLOWED_ATTR: ['href', 'src', 'alt', 'colspan', 'rowspan', 'start', 'data-cover'],
      ALLOW_DATA_ATTR: false,
      ALLOW_ARIA_ATTR: false
    }) ?? document.createElement('div');
  root.querySelectorAll('img').forEach((img) => {
    if (!imageSource(img.getAttribute('src'))) img.remove();
  });
  root.querySelectorAll('a').forEach((a) => {
    if (!/^https?:\/\//i.test(a.getAttribute('href') ?? '')) a.removeAttribute('href');
    a.setAttribute('rel', 'noopener noreferrer');
  });
  return root;
}

export function unpack(value: string) {
  if (!value.startsWith(marker)) return { body: value, cover: null };
  const root = sanitize(value.slice(marker.length));
  const figure = root.querySelector('figure[data-cover]');
  const image = figure?.querySelector('img');
  const cover = image
    ? {
        src: image.src,
        alt: image.alt,
        caption: figure?.querySelector('figcaption')?.textContent ?? ''
      }
    : null;
  figure?.remove();
  return { body: root.innerHTML, cover };
}

export function pack(html: string, cover: Picture | null) {
  const root = sanitize(html);
  root.querySelectorAll('[data-cover]').forEach((node) => node.removeAttribute('data-cover'));
  if (cover && imageSource(cover.src)) {
    const figure = document.createElement('figure');
    figure.dataset.cover = 'true';
    const img = document.createElement('img');
    img.src = cover.src;
    img.alt = cover.alt;
    const caption = document.createElement('figcaption');
    caption.textContent = cover.caption;
    figure.append(img, caption);
    root.prepend(figure);
  }
  return marker + root.innerHTML;
}

export function plain(value: unknown): string {
  if (!isRich(value)) return String(value ?? '');
  const root = sanitize(value.slice(marker.length));
  root.querySelectorAll('p,br,h2,h3,li,td,th,figcaption').forEach((el) => el.after(' '));
  return (root.textContent ?? '').trim();
}
