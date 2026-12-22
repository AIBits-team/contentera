import type { FieldType } from './api/types';
import type { IconName } from './components/icons.ts';

export interface Starter {
  key: string;
  title: string;
  subtitle: string;
  icon: IconName;
  hue: 'blue' | 'green' | 'orange' | 'purple' | 'pink' | 'gray';
  /** A name such a collection could have, shown as a hint. */
  example: string;
  /** Colours of the illustration in the advanced editor. */
  bg: string;
  ink: string;
  fields: { name: string; type: FieldType; sample: string; required?: boolean }[];
}

export const starters: readonly Starter[] = [
  {
    key: 'articles',
    title: 'Articles',
    subtitle: 'Title, summary and story',
    icon: 'articles',
    hue: 'blue',
    example: 'Blog posts',
    bg: '#eeeaff',
    ink: '#6453cc',
    fields: [
      { name: 'title', type: 'string', sample: 'A weekend in Kyoto', required: true },
      { name: 'summary', type: 'text', sample: 'A two-day guide to the city.' },
      { name: 'story', type: 'text', sample: 'Start with a morning walk along the river.' }
    ]
  },
  {
    key: 'products',
    title: 'Products',
    subtitle: 'Name, price and description',
    icon: 'alias',
    hue: 'green',
    example: 'Shop items',
    bg: '#dff4eb',
    ink: '#228363',
    fields: [
      { name: 'name', type: 'string', sample: 'Canvas tote', required: true },
      { name: 'price', type: 'decimal', sample: '24.90', required: true },
      { name: 'description', type: 'text', sample: 'A lightweight bag for everyday use.' }
    ]
  },
  {
    key: 'events',
    title: 'Events',
    subtitle: 'Event name, date and location',
    icon: 'schedule',
    hue: 'orange',
    example: 'Workshops',
    bg: '#ffebdc',
    ink: '#c55c29',
    fields: [
      { name: 'event_name', type: 'string', sample: 'Summer design meetup', required: true },
      { name: 'date', type: 'timestamp', sample: '2027-06-12T10:00', required: true },
      { name: 'location', type: 'string', sample: 'Riverside Studio' }
    ]
  },
  {
    key: 'team_members',
    title: 'Team members',
    subtitle: 'Name, role and bio',
    icon: 'user',
    hue: 'purple',
    example: 'Our team',
    bg: '#e0efff',
    ink: '#3973c9',
    fields: [
      { name: 'name', type: 'string', sample: 'Alex Nguyen', required: true },
      { name: 'role', type: 'string', sample: 'Designer' },
      { name: 'bio', type: 'text', sample: 'Alex designs our mobile experiences.' }
    ]
  },
  {
    key: 'faqs',
    title: 'FAQs',
    subtitle: 'Question and answer',
    icon: 'question',
    hue: 'pink',
    example: 'Help centre',
    bg: '#fbe6f0',
    ink: '#bb467b',
    fields: [
      { name: 'question', type: 'string', sample: 'How long does shipping take?', required: true },
      { name: 'answer', type: 'text', sample: 'Usually two to four business days.', required: true }
    ]
  },
  {
    key: 'blank',
    title: 'Start from scratch',
    subtitle: 'Choose your own questions',
    icon: 'add',
    hue: 'gray',
    example: 'Recipes',
    bg: '#edeff4',
    ink: '#65708d',
    fields: []
  }
];
