import { createHash } from 'node:crypto';
/** Browsers and proxies refuse very long headers. */
const most = 60;
const digest = (text) => "'sha256-" + createHash('sha256').update(text).digest('base64') + "'";
/** What pages of the local live website may load. Other hosts send no such rules. */
const base = {
  'default-src': ["'none'"],
  'connect-src': ["'self'"],
  'img-src': ["'self'", 'data:'],
  'media-src': ['https:'],
  'style-src': ["'self'"],
  'font-src': ["'self'"],
  'script-src': ["'self'"],
  'frame-src': [
    "'self'",
    'https://www.youtube-nocookie.com',
    'https://player.vimeo.com',
    'https://www.openstreetmap.org'
  ],
  'manifest-src': ["'self'"],
  'worker-src': ["'self'"],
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
    'style-src': ["'unsafe-inline'", 'https:'],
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
  return [...found].map(digest).sort();
}
// Custom code can come from anywhere too, and chat tools keep a connection open.
more.code = {
  ...more.gtm,
  'connect-src': ['https:', 'wss:'],
  'img-src': ['https:', 'blob:'],
  'media-src': ['blob:']
};
/**
 * The rules of a Code widget's own file. `sandbox` keeps it closed also for someone who opens the file itself:
 * it has no address of its own, so it cannot reach the website, its cookies or its storage.
 */
export const boxPolicy =
  "sandbox allow-scripts allow-forms allow-popups allow-popups-to-escape-sandbox; default-src 'self' https: data: blob: 'unsafe-inline' 'unsafe-eval'; connect-src https: wss:; base-uri 'none'";
/**
 * For trying the scripts of a theme before anybody allowed them. The page has no address of its own, so it cannot
 * reach Studio, the website, its cookies or its storage. It sends nothing, and it loads only its own files.
 * It could still open another address in its own frame, so it stands inside `sealedFrame`, which refuses that.
 */
export const sealedPolicy = (frames, scripts) =>
  [
    'sandbox allow-scripts',
    "default-src 'none'",
    "script-src 'self' " + scripts.join(' '),
    "style-src 'self'",
    "img-src 'self' data:",
    "font-src 'self'",
    "base-uri 'none'",
    "form-action 'none'",
    "frame-ancestors 'self' " + frames.join(' ')
  ].join('; ');
/** For looking at a theme that nobody installed yet. The page shows, and nothing in it runs. */
export const stillPolicy =
  "sandbox; default-src 'none'; style-src 'self'; img-src 'self' data:; font-src 'self'; base-uri 'none'; form-action 'none'; frame-ancestors 'none'";
const fills = 'html,body,iframe{display:block;width:100%;height:100%;margin:0;border:0}';
/** The page around a sealed one, and its rules. */
export const sealedFrame = (src, frames) => ({
  html: '<!doctype html><html lang="en"><head><title>Preview</title><style>' + fills + '</style></head><body><iframe title="Your page" sandbox="allow-scripts" src="' + src + '"></iframe></body></html>',
  policy: "default-src 'none'; frame-src 'self'; style-src " + digest(fills) + "; base-uri 'none'; form-action 'none'; frame-ancestors " + frames.join(' ')
});
/**
 * `frames` are the addresses that may show the page inside their own. `scripts` come from `inlineScripts`.
 * `boxes` are the styles inside closed boxes, the only ones that are not in a file. Without a list every
 * style is allowed.
 */
export function policyFor(services, frames = [], scripts = [], boxes = []) {
  const own = { ...base, ...(frames.length && { 'frame-ancestors': frames }) };
  const digests = [...new Set((boxes ?? []).map(digest))];
  // A browser ignores the exception for all styles as soon as there is one digest.
  if (!services.some((id) => more[id]?.['style-src']))
    own['style-src'] = ["'self'", ...(!boxes || digests.length > most ? ["'unsafe-inline'"] : digests)];
  return Object.entries(own)
    .map(([name, always]) => {
      const added = [...new Set(services.flatMap((id) => more[id]?.[name] ?? []))];
      // A digest would switch 'unsafe-inline' off, which Tag Manager needs.
      if (name === 'script-src' && !added.includes("'unsafe-inline'")) added.push(...scripts);
      return name + ' ' + [...always.filter((v) => !added.length || v !== "'none'"), ...added].join(' ');
    })
    .join('; ');
}
