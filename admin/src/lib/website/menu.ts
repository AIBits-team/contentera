import type { Block, WebPage } from './site';
const quiet = [
  'Header',
  'Logo',
  'Menu',
  'Breadcrumbs',
  'Section menu',
  'Footer',
  'Social links',
  'Badge',
  'Icon',
  'Divider',
  'Spacer',
  'Button',
  'Button group',
  'Image',
  'Caption',
  'Hero',
  'Flash banner',
  'Popup',
  'Floating button',
  'HTML and CSS',
  'Code',
  'Animated drawing'
];
/** The parts of a page that a section menu can list, in reading order. */
export function menuParts(page: WebPage): Block[] {
  return page.blocks.filter((b) => b.nodeId && b.heading.trim() && !quiet.includes(b.kind)).slice(0, 12);
}
