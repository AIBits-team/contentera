import { makePage, section, type Block, type WebPage } from './site';
import { entry, type Options } from './catalog';
import { row } from './grid';
import type { Band } from './look';
import type { Motion } from './motion';

/** One calm entrance. Lists bring in their items one after another. */
const enter: Motion = { effect: 'slide', when: 'view', repeat: 'once', side: 'up' };
const cascade: Motion = { ...enter, stagger: 90 };
const count: Motion = { effect: 'count', when: 'view', repeat: 'once' };

function tile(kind: Block['kind'], heading: string, text = '', settings?: Options, motions?: Motion[]): Block {
  const block = section(kind, heading);
  return {
    ...block,
    text,
    ...(settings ? { settings: { ...block.settings, ...settings } } : {}),
    ...(motions ? { motions } : {})
  };
}
const list = (items: string[][]) => items.map(([label, detail]) => entry(label, detail));

export type Section = {
  name: string;
  art: number;
  spans: number[];
  blocks: Block[];
  band?: Band;
  /** The first block gets a button to the first later widget of this kind, when the page has one. */
  go?: { label: string; kind: Block['kind'] };
};
const library = {
  walk: {
    name: 'Opening: picture beside a title',
    art: 1,
    spans: [12],
    blocks: [
      tile(
        'Hero',
        'Find a quieter Kyoto',
        'Leave the main road behind. Follow a local guide through moss gardens and lantern-lit lanes.',
        { variant: 'split' }
      )
    ],
    go: { label: 'See the walks', kind: 'Features' }
  },
  cover: {
    name: 'Opening: title over a picture',
    art: 2,
    spans: [12],
    blocks: [
      tile('Hero', 'A day by the lake', 'Field notes from the eastern shore, just beyond the mountains.', {
        variant: 'cover'
      })
    ],
    go: { label: 'Look at the pictures', kind: 'Gallery' }
  },
  studio: {
    name: 'Opening: centered title',
    art: 3,
    spans: [12],
    blocks: [
      tile(
        'Hero',
        'Design for everyday life',
        'An independent studio making identities, spaces and digital products.',
        { variant: 'center' }
      )
    ],
    go: { label: 'See our work', kind: 'Gallery' }
  },
  product: {
    name: 'Opening: product launch',
    art: 0,
    spans: [12],
    blocks: [
      tile(
        'Hero',
        'Plan the week in ten minutes',
        'One calm page for your team’s work. No boards to maintain and no meetings about meetings.',
        { variant: 'reverse' }
      )
    ],
    go: { label: 'Compare plans', kind: 'Pricing' }
  },
  guides: {
    name: 'Opening: about us',
    art: 1,
    spans: [12],
    blocks: [
      tile('Hero', 'We live where you walk', 'A small group of guides who know every lane, tea room and shortcut.', {
        variant: 'reverse'
      })
    ],
    go: { label: 'Meet the team', kind: 'Team' }
  },
  parts: {
    name: 'Section menu',
    art: 3,
    spans: [12],
    blocks: [tile('Section menu', 'On this page')]
  },
  logos: {
    name: 'Moving logo strip',
    art: 3,
    spans: [12],
    blocks: [
      tile('Logo strip', 'Seen in', '', {
        marquee: true,
        entries: list([['Northern Review'], ['Paper & Path'], ['The Slow Guide'], ['Harbor'], ['Field Notes']])
      })
    ]
  },
  walks: {
    name: 'Three experiences',
    art: 0,
    spans: [12],
    blocks: [
      tile(
        'Features',
        'Three ways to walk',
        '',
        {
          entries: list([
            ['First light', 'Walk the river before breakfast.'],
            ['Tea and craft', 'Meet the makers behind a tea bowl.'],
            ['After dark', 'Follow the glow of Gion’s lanterns.']
          ])
        },
        [cascade]
      )
    ]
  },
  services: {
    name: 'Services',
    art: 1,
    spans: [12],
    blocks: [
      tile(
        'Features',
        'What we do',
        '',
        {
          entries: list([
            ['Strategy', 'Workshops and research to define your audience.'],
            ['Identity', 'A visual language that works in print and on screen.'],
            ['Digital', 'Websites designed for people and built to last.']
          ])
        },
        [cascade]
      )
    ]
  },
  benefits: {
    name: 'Product benefits',
    art: 0,
    spans: [12],
    blocks: [
      tile(
        'Features',
        'Less to manage',
        '',
        {
          entries: list([
            ['One page', 'Everything for the week in one place.'],
            ['Quiet updates', 'One summary a day instead of a stream of messages.'],
            ['Easy start', 'Bring your list. You can begin in ten minutes.']
          ])
        },
        [cascade]
      )
    ]
  },
  steps: {
    name: 'How it works',
    art: 0,
    spans: [5, 7],
    band: { tone: 'surface' },
    blocks: [
      tile('Text', 'From first call to first day', 'Three steps, about two weeks, and one person to talk to.'),
      tile('Timeline', 'How it works', '', {
        entries: list([
          ['Step 1', 'We listen\nA short call about your goals, budget and timing.'],
          ['Step 2', 'You see a draft\nReal pages you can open and comment on.'],
          ['Step 3', 'We go live\nTogether, on a day that suits you.']
        ])
      })
    ]
  },
  numbers: {
    name: 'Numbers that count up',
    art: 2,
    spans: [12],
    band: { tone: 'ink', space: 'medium' },
    blocks: [tile('Stats', 'So far', '', undefined, [count])]
  },
  quotes: {
    name: 'Guest quotes',
    art: 1,
    spans: [12],
    band: { tone: 'surface' },
    blocks: [
      tile('Testimonials', 'What guests say', '', {
        slides: true,
        columns: 2,
        entries: list([
          ['Maya', 'The little details made our trip.'],
          ['Eli', 'My favorite way to explore.'],
          ['Jun', 'We came back twice, once in the rain.']
        ])
      })
    ]
  },
  plans: {
    name: 'Pricing with a highlighted plan',
    art: 0,
    spans: [12],
    blocks: [
      tile(
        'Pricing',
        'Simple prices',
        '',
        {
          pick: 1,
          entries: list([
            ['Starter', '$9 / month\nOne person\nThree projects'],
            ['Studio', '$29 / month\nFive people\nUnlimited projects\nShared calendar'],
            ['Team', '$59 / month\nTwenty people\nEverything in Studio\nPriority support']
          ])
        },
        [cascade]
      )
    ]
  },
  compare: {
    name: 'Comparison table',
    art: 3,
    spans: [12],
    band: { tone: 'surface' },
    blocks: [
      tile('Comparison table', 'What is included', '', {
        heads: ['Starter', 'Studio', 'Team'],
        entries: list([
          ['Shared calendar', 'no\nyes\nyes'],
          ['Projects', '3\nUnlimited\nUnlimited'],
          ['Priority support', 'no\nno\nyes']
        ])
      })
    ]
  },
  change: {
    name: 'Before and after',
    art: 2,
    spans: [5, 7],
    blocks: [
      tile(
        'Text',
        'The garden room',
        'We paired warm timber and handmade paper with a restrained palette inspired by the courtyard. Drag the handle to see the change.'
      ),
      tile('Before and after', 'Before and after')
    ]
  },
  work: {
    name: 'Selected projects',
    art: 2,
    spans: [12],
    blocks: [
      tile(
        'Gallery',
        'Selected projects',
        '',
        { zoom: true, entries: list([['Paper and ink'], ['The garden room'], ['Light studies']]) },
        [cascade]
      )
    ]
  },
  photos: {
    name: 'Photo slides',
    art: 2,
    spans: [12],
    blocks: [tile('Carousel', 'From the trail', '', { columns: 2 })]
  },
  pictures: {
    name: 'Photo collection',
    art: 1,
    spans: [12],
    blocks: [
      tile(
        'Gallery',
        'From the shore',
        '',
        { zoom: true, entries: list([['Morning mist'], ['The old pier'], ['Evening light']]) },
        [cascade]
      )
    ]
  },
  team: {
    name: 'Team',
    art: 0,
    spans: [12],
    blocks: [tile('Team', 'The people you will meet', '', undefined, [cascade])]
  },
  story: { name: 'Our story', art: 1, spans: [12], blocks: [tile('Timeline', 'Our story')] },
  visit: {
    name: 'Visit details with a map',
    art: 3,
    spans: [5, 7],
    blocks: [
      tile(
        'Text',
        'Meet your guide',
        'We meet at the station entrance at 9 am. Look for the green umbrella. Wear comfortable shoes and bring water.'
      ),
      tile('Map', 'Where we meet', '', { place: '34.9858, 135.7588', ratio: '16:9' })
    ]
  },
  questions: { name: 'Guest questions', art: 1, spans: [12], blocks: [tile('FAQ', 'Before you visit')] },
  answers: {
    name: 'Product questions',
    art: 0,
    spans: [12],
    blocks: [
      tile('FAQ', 'Questions about plans', '', {
        entries: list([
          ['Can I change my plan later?', 'Yes. Move up or down whenever your team changes.'],
          ['Can I take my data with me?', 'Yes. You can export everything at any time.']
        ])
      })
    ]
  },
  terms: {
    name: 'Working together',
    art: 1,
    spans: [12],
    blocks: [
      tile('FAQ', 'Working together', '', {
        entries: list([
          ['How does a project start?', 'We begin with a conversation about goals, budget and timing.'],
          ['Can we collaborate remotely?', 'Yes. We share progress in regular video calls and written reviews.']
        ])
      })
    ]
  },
  close: {
    name: 'Closing call to action',
    art: 0,
    spans: [12],
    blocks: [tile('Call to action', 'Ready when you are', 'Tell us what you have in mind. We answer within a day.', undefined, [enter])]
  }
} satisfies Record<string, Section>;
type Key = keyof typeof library;
export const sections: Section[] = Object.values(library);
export type PageTemplate = { name: string; art: number; sections: Key[] };
export const pageTemplates: PageTemplate[] = [
  { name: 'Walking tours', art: 0, sections: ['walk', 'walks', 'numbers', 'quotes', 'visit', 'questions', 'close'] },
  { name: 'Travel journal', art: 2, sections: ['cover', 'pictures', 'photos', 'story', 'close'] },
  { name: 'Visitor guide', art: 1, sections: ['walk', 'parts', 'walks', 'visit', 'photos', 'questions'] },
  { name: 'Creative agency', art: 3, sections: ['studio', 'logos', 'services', 'work', 'steps', 'terms', 'close'] },
  { name: 'Design portfolio', art: 2, sections: ['studio', 'work', 'change', 'services', 'close'] },
  { name: 'Product launch', art: 0, sections: ['product', 'logos', 'benefits', 'plans', 'compare', 'answers', 'close'] },
  { name: 'About us', art: 1, sections: ['guides', 'numbers', 'story', 'team', 'quotes', 'close'] }
];

export function insertSection(page: WebPage, template: Section, at: number, offset: number) {
  const grid = row([...template.spans]);
  grid.counts.fill(1);
  if (grid.spans.length > 1) grid.Phone = grid.spans.map(() => 12);
  if (template.band) grid.band = { ...template.band };
  page.grids.splice(at, 0, grid);
  page.blocks.splice(
    offset,
    0,
    ...structuredClone(template.blocks).map((b) => ({ ...b, nodeId: crypto.randomUUID() as string }))
  );
}

export function templatePage(template: PageTemplate, name: string, path: string, index: number, brand: string) {
  const page = makePage(name, path, index);
  page.blocks = [tile('Header', brand)];
  const starts = template.sections.map((key) => {
    const at = page.blocks.length;
    insertSection(page, library[key], page.grids.length, at);
    return { at, go: (library[key] as Section).go };
  });
  for (const { at, go } of starts) {
    const target = go && page.blocks.slice(at + 1).find((b) => b.kind === go.kind);
    if (target) page.blocks[at].buttons = [{ label: go.label, kind: 'section', to: target.nodeId! }];
  }
  page.grids.push(row([12], 1));
  page.blocks.push(tile('Footer', brand));
  return page;
}
