import { createHash } from 'node:crypto';
/** What pages of the local live website may load. Other hosts send no such rules. */
const own = {
  'default-src': ["'none'"],
  'connect-src': ["'self'"],
  'img-src': ["'self'", 'data:'],
  'media-src': ['https:'],
  'style-src': ["'unsafe-inline'"],
  'font-src': ["'self'"],
  'script-src': ["'self'"],
  'frame-src': [
    "'self'",
    'https://www.youtube-nocookie.com',
    'https://player.vimeo.com',
    'https://www.openstreetmap.org'
  ],
  'base-uri': ["'none'"],
  'form-action': ["'none'"],
  'frame-ancestors': ["'none'"]
};
const google = [
  'https://www.googletagmanager.com',
  'https://*.google-analytics.com',
  'https://*.google.com',
  'https://*.g.doubleclick.net',
  'https://www.googleadservices.com',
  'https://pagead2.googlesyndication.com'
];
const facebook = 'https://www.facebook.com';
const tiktok = 'https://*.tiktok.com';
const more = {
  ga: { 'script-src': google.slice(0, 1), 'connect-src': google, 'img-src': google },
  meta: {
    'script-src': ['https://connect.facebook.net'],
    'connect-src': [facebook, 'https://connect.facebook.net'],
    'img-src': [facebook],
    'frame-src': [facebook],
    'form-action': [facebook]
  },
  tiktok: { 'script-src': ['https://analytics.tiktok.com'], 'connect-src': [tiktok], 'img-src': [tiktok] },
  // A container can hold any tool, and its own pieces of code run inside the page.
  gtm: {
    'script-src': ["'unsafe-inline'", "'unsafe-eval'", 'https:'],
    'connect-src': ['https:'],
    'img-src': ['https:'],
    'style-src': ['https:'],
    'font-src': ['https:', 'data:'],
    'frame-src': ['https:'],
    'form-action': ['https:']
  }
};
/** Astro starts its widgets with short scripts inside the page. Each is allowed by its own digest. */
export function inlineScripts(pages) {
  const found = new Set();
  for (const html of pages)
    // Words that people typed stand in the attribute, so they are left out.
    for (const [, code] of html.replace(/ props="[^"]*"/g, '').matchAll(/<script>(.*?)<\/script>/gs)) found.add(code);
  return [...found].map((code) => "'sha256-" + createHash('sha256').update(code).digest('base64') + "'").sort();
}
export function policyFor(services, scripts = []) {
  return Object.entries(own)
    .map(([name, base]) => {
      const added = [...new Set(services.flatMap((id) => more[id]?.[name] ?? []))];
      // A digest would switch 'unsafe-inline' off, which Tag Manager needs.
      if (name === 'script-src' && !added.includes("'unsafe-inline'")) added.push(...scripts);
      return name + ' ' + [...base.filter((v) => !added.length || v !== "'none'"), ...added].join(' ');
    })
    .join('; ');
}
