import type { Block, WebPage } from './site';
export const targets = ['page', 'section', 'web', 'email', 'phone'] as const;
export type Target = (typeof targets)[number];
export type Action = { label: string; kind: Target; to: string; outline?: true };
/** Widgets that can own buttons. */
export const pushers = ['Hero', 'Button', 'Call to action', 'Newsletter', 'Text', 'Card', 'Flash banner', 'Popup', 'Floating button'];
/** Widgets that have buttons on the first design too. */
export const always = ['Flash banner', 'Popup', 'Floating button'];

const rules: Record<Target, (to: string) => boolean> = {
  page: (to) => /^[a-z0-9_-]{1,80}$/i.test(to),
  section: (to) => /^[a-z0-9_-]{1,90}$/i.test(to),
  web: (to) => to.length <= 2048 && /^https:\/\//i.test(to) && URL.canParse(to),
  email: (to) => to.length <= 254 && /^[^\s@?&#<>"']+@[^\s@?&#<>"']+\.[^\s@?&#<>"']+$/.test(to),
  phone: (to) => /^\+?[0-9][0-9 ().-]{2,23}$/.test(to)
};
const help: Record<Target, string> = {
  page: 'Choose a page for the button.',
  section: 'Choose a section for the button.',
  web: 'Enter a full HTTPS address.',
  email: 'Enter an email address.',
  phone: 'Enter a phone number.'
};
export function parseActions(raw: unknown): Action[] | undefined {
  if (raw === undefined) return;
  if (!Array.isArray(raw) || raw.length > 3) throw Error('Use up to three buttons.');
  return raw.map((value) => {
    const { label, kind, to, outline } = (value ?? {}) as Record<string, unknown>;
    if (typeof label !== 'string' || !label.trim() || label.length > 60)
      throw Error('Give each button a label of up to 60 characters.');
    if (!targets.includes(kind as Target)) throw Error('Choose what the button opens.');
    const target = typeof to === 'string' ? to.trim() : '';
    if (!rules[kind as Target](target)) throw Error(help[kind as Target]);
    return { label, kind: kind as Target, to: target, ...(outline === true ? { outline } : {}) };
  });
}
export function address(a: Action, href: (id: string) => string) {
  switch (a.kind) {
    case 'page':
      return href(a.to);
    case 'section':
      return '#' + a.to;
    case 'email':
      return 'mailto:' + a.to;
    case 'phone':
      return 'tel:' + a.to.replace(/[^+0-9]/g, '');
    default:
      return a.to;
  }
}
/** Saved buttons, or the page's own links when none were chosen. An empty list means no buttons. */
export function actionsFor(block: Block, page: WebPage): (Action & { link?: number })[] {
  if (block.buttons) return block.buttons;
  const linked = page.links.map((l, link) => ({ label: l.label, kind: 'page' as const, to: l.to, link }));
  if (block.kind === 'Button') return block.action === undefined ? [] : linked.slice(block.action, block.action + 1);
  if (block.kind === 'Call to action') return linked.slice(0, 2).map((a, i) => (i ? { ...a, outline: true } : a));
  if (block.kind !== 'Hero' && block.kind !== 'Newsletter') return [];
  const used = page.blocks.map((b) => b.action);
  const free = linked.filter((a) => !used.includes(a.link));
  // A page with two links offers the first at the top and the second further down.
  const at = block.kind === 'Newsletter' && free.length > 1 ? 1 : 0;
  return free.slice(at, at + 1);
}
/** Remove buttons that open a page or a widget that no longer exists. */
export function prune(pages: WebPage[]) {
  const ids = new Set(pages.map((p) => p.id));
  for (const p of pages) {
    const nodes = new Set(p.blocks.map((b) => b.nodeId));
    for (const b of p.blocks)
      if (b.buttons)
        b.buttons = b.buttons.filter(
          (a) => (a.kind !== 'page' || (ids.has(a.to) && a.to !== p.id)) && (a.kind !== 'section' || nodes.has(a.to))
        );
  }
}
