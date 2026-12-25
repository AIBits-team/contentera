/** A proposed change to a website, as something a person can look at and talk about. */
import type { ChangeOp } from '../api/types';
import { elementName } from './element';
import { collection, type WebPage } from './site';

export type Proposed = {
  /** Missing for a new website. */
  id?: string;
  document: unknown;
};

/** The websites that these operations write. */
export function proposedSites(ops: { payload: ChangeOp }[]): Proposed[] {
  return ops.flatMap(({ payload: p }) => {
    const data = p.data as Record<string, unknown> | null | undefined;
    if (p.collection !== collection || !data?.document || !['item_create', 'item_update'].includes(p.kind)) return [];
    return [{ ...(p.kind === 'item_update' && { id: String(p.key) }), document: data.document }];
  });
}

/** Names a part of a page in words that the person recognises and the agent finds in its outline. */
export function partOf(page: WebPage, at: number): string {
  const { kind, heading } = page.blocks[at];
  const title = heading && heading !== kind ? ` "${heading.replace(/\s+/g, ' ').trim().slice(0, 60)}"` : '';
  return `${page.name} (${page.path}), part ${at + 1}, ${kind}${title}: `;
}

/** The choices for people who do not point at the page. */
export const partsOf = (page: WebPage): string[] => page.blocks.map((b, i) => `${i + 1}. ${elementName(b, page)}`);
