import { diffWordsWithSpace } from 'diff';
import { isRich, marker, sanitize } from '#lib/studio/content.ts';

function fragment(value: string) {
  if (isRich(value)) return sanitize(value.slice(marker.length));
  const root = document.createElement('div');
  root.textContent = value;
  return root;
}

// Keep markup, images and inline emphasis intact. Compare text only, never HTML or image data.
function decorate(root: Element, ranges: [number, number][], tag: 'ins' | 'del') {
  const walker = document.createTreeWalker(root, NodeFilter.SHOW_TEXT);
  const nodes: Text[] = [];
  while (walker.nextNode()) nodes.push(walker.currentNode as Text);
  let offset = 0;
  let index = 0;
  for (const node of nodes) {
    const end = offset + node.length;
    let cursor = offset;
    const result = document.createDocumentFragment();
    while (index < ranges.length && ranges[index][0] < end) {
      const [start, stop] = ranges[index];
      const from = Math.max(offset, start);
      const to = Math.min(end, stop);
      result.append(node.data.slice(cursor - offset, from - offset));
      const mark = document.createElement(tag);
      mark.textContent = node.data.slice(from - offset, to - offset);
      result.append(mark);
      cursor = to;
      if (stop > end) break;
      index++;
    }
    if (cursor > offset) {
      result.append(node.data.slice(cursor - offset));
      node.replaceWith(result);
    }
    offset = end;
  }
}

export function compareText(before: string, after: string) {
  const left = fragment(before);
  const right = fragment(after);
  const a = left.textContent ?? '';
  const b = right.textContent ?? '';
  // Bound the work on long or completely rewritten documents.
  const changes = a.length + b.length <= 100000
    ? diffWordsWithSpace(a, b, { maxEditLength: 500 }) : undefined;
  const removed: [number, number][] = [];
  const added: [number, number][] = [];
  let i = 0;
  let j = 0;
  for (const part of changes ?? []) {
    const size = part.value.length;
    if (part.removed) removed.push([i, i + size]);
    if (part.added) added.push([j, j + size]);
    if (!part.added) i += size;
    if (!part.removed) j += size;
  }
  decorate(left, removed, 'del');
  decorate(right, added, 'ins');
  return { left, right, limited: !changes, sameText: a === b };
}
