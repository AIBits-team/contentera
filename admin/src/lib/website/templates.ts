import { makePage, section, type Block, type WebPage } from './site';
import { entry } from './catalog';
import { row } from './grid';

function tile(kind: Block['kind'], heading: string, text = ''): Block {
  return { ...section(kind, heading), text };
}

export const sections = [
  {
    name: 'Garden introduction',
    art: 1,
    spans: [7, 5],
    blocks: [
      tile(
        'Text',
        'Find a quieter Kyoto',
        'Leave the main road behind. Follow a local guide through moss gardens and lantern-lit lanes.'
      ),
      tile('Image', 'Garden landscape')
    ]
  },
  {
    name: 'Three experiences',
    art: 0,
    spans: [4, 4, 4],
    blocks: [
      tile('Card', 'First light', 'Walk the river before breakfast.'),
      tile('Card', 'Tea and craft', 'Meet the makers behind a tea bowl.'),
      tile('Card', 'After dark', 'Follow the glow of Gion’s lanterns.')
    ]
  },
  {
    name: 'Featured story',
    art: 2,
    spans: [12],
    blocks: [
      tile('Hero', 'A day by the lake', 'Field notes from the eastern shore, just beyond the mountains.')
    ]
  },
  {
    name: 'Visit details',
    art: 3,
    spans: [6, 6],
    blocks: [
      tile(
        'Text',
        'Meet your guide',
        'We meet at the station entrance at 9 am. Look for the green umbrella.'
      ),
      tile('Text', 'What to bring', 'Wear comfortable shoes and bring water. We walk at a relaxed pace.')
    ]
  },
  { name: 'Guest questions', art: 1, spans: [12], blocks: [tile('FAQ', 'Before you visit')] },
  { name: 'Photo collection', art: 2, spans: [12], blocks: [tile('Gallery', 'From the trail')] },
  {
    name: 'Studio introduction',
    art: 3,
    spans: [12],
    blocks: [
      tile(
        'Hero',
        'Design for everyday life',
        'An independent studio making identities, spaces and digital products.'
      )
    ]
  },
  {
    name: 'Studio services',
    art: 1,
    spans: [12],
    blocks: [
      {
        ...tile('Features', 'What we do'),
        settings: {
          entries: [
            entry('Strategy', 'Workshops and research to define your audience.'),
            entry('Identity', 'A visual language that works in print and on screen.'),
            entry('Digital', 'Websites designed for people and built to last.')
          ]
        }
      }
    ]
  },
  {
    name: 'Selected projects',
    art: 2,
    spans: [12],
    blocks: [
      {
        ...tile('Gallery', 'Selected projects'),
        settings: { entries: [entry('Paper and ink'), entry('The garden room'), entry('Light studies')] }
      }
    ]
  },
  {
    name: 'Project brief',
    art: 0,
    spans: [5, 7],
    blocks: [
      tile('Heading', 'The garden room'),
      tile(
        'Text',
        'A space for slow mornings',
        'We paired warm timber and handmade paper with a restrained palette inspired by the courtyard.'
      )
    ]
  },
  {
    name: 'Working together',
    art: 1,
    spans: [12],
    blocks: [
      {
        ...tile('FAQ', 'Working together'),
        settings: {
          entries: [
            entry(
              'How does a project start?',
              'We begin with a conversation about goals, budget and timing.'
            ),
            entry(
              'Can we collaborate remotely?',
              'Yes. We share progress in regular video calls and written reviews.'
            )
          ]
        }
      }
    ]
  }
];
export const pageTemplates = [
  { name: 'Walking tours', art: 0, sections: [0, 1, 3, 4] },
  { name: 'Travel journal', art: 2, sections: [2, 5, 0] },
  { name: 'Visitor guide', art: 1, sections: [0, 3, 5, 4] },
  { name: 'Creative agency', art: 3, sections: [6, 7, 8, 10] },
  { name: 'Design portfolio', art: 2, sections: [9, 8, 7] }
];

export function insertSection(
  page: WebPage,
  template: (typeof sections)[number],
  at: number,
  offset: number
) {
  const grid = row([...template.spans]);
  grid.counts.fill(1);
  if (grid.spans.length > 1) grid.Phone = grid.spans.map(() => 12);
  page.grids.splice(at, 0, grid);
  page.blocks.splice(offset, 0, ...structuredClone(template.blocks));
}

export function templatePage(
  template: (typeof pageTemplates)[number],
  name: string,
  path: string,
  index: number,
  brand: string
) {
  const page = makePage(name, path, index);
  page.blocks = [tile('Header', brand)];
  for (const i of template.sections) insertSection(page, sections[i], page.grids.length, page.blocks.length);
  page.grids.push(row([12], 1));
  page.blocks.push(tile('Footer', brand));
  return page;
}
