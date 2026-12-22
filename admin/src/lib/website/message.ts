import type { Block, WebPage } from './site';
/** Names a closable message. A changed message counts as a new one, so people who closed the old one see it. */
export function messageKey(block: Block, page: WebPage) {
  let n = 0;
  for (const c of block.heading + block.text + (block.settings?.until ?? '')) n = (n * 31 + c.charCodeAt(0)) | 0;
  return (block.settings?.shared ?? block.nodeId ?? page.id) + ':' + (n >>> 0).toString(36);
}
