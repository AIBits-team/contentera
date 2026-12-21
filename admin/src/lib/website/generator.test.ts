import { expect, it } from 'vitest';
import {
  planWebsite,
  skeleton,
  design,
  composePage,
  generatePage,
  registry,
  validatePlan
} from './generator';
import { contrast } from './catalog';
import { kinds, parseSite, unreachable } from './site';
import type { ModelAdapter } from '../agent/runner';
const signal = new AbortController().signal;
const plan = {
  name: 'Cedar',
  theme: design({ accent: '246333' }),
  pages: ['Home', 'Tours', 'About'].map((name) => ({ name, goal: 'Explore ' + name }))
};
const page = {
  headline: 'Wander Kyoto',
  intro: 'Walk with us',
  width: 8,
  next: 'About',
  rows: [
    {
      spans: [4, 8],
      widgets: [
        { kind: 'Card', heading: 'Walks', text: 'Quiet trails' },
        { kind: 'FAQ', heading: 'Questions', entries: [{ label: 'Where?', detail: 'Kyoto' }] }
      ]
    }
  ]
};
function reply(data: unknown): ModelAdapter {
  return { complete: async () => ({ text: JSON.stringify(data) }) };
}
it('builds a linked, editable site without mutating earlier previews', async () => {
  const blueprint = await planWebsite('Kyoto', signal, reply(plan));
  const base = skeleton(blueprint);
  let site = base;
  for (let i = 0; i < 3; i++) site = await generatePage('Kyoto', plan, site, i, signal, reply(page));
  expect(parseSite(site)).toEqual(site);
  expect(unreachable(site)).toEqual([]);
  expect(site.pages[0].grids.map((g) => g.spans)).toEqual([[12], [8, 4], [4, 8], [12]]);
  expect(site.pages[0].blocks[0]).toEqual(site.pages[1].blocks[0]);
  expect(site.pages[0].blocks.at(-1)?.settings?.shared).toBe('site-footer');
  expect(site.pages[0].links[site.pages[0].blocks[2].action!].to).toBe(site.pages[2].id);
  expect(base.pages[0].blocks).toHaveLength(1);
});
it('restricts model choices to the native presentation registry', () => {
  expect(registry.map((x) => x.kind)).toEqual(kinds);
  const base = skeleton(plan).pages[0];
  for (const kind of ['HTML and CSS', 'Contact', 'Header', 'unknown'])
    expect(() =>
      composePage({ ...page, rows: [{ widgets: [{ kind, heading: 'test', text: 'bad' }] }] }, base, 'Brand')
    ).toThrow();
  expect(() =>
    composePage({ ...page, rows: [{ ...page.rows[0], spans: [12, 12] }] }, base, 'Brand')
  ).toThrow();
});
it('validates names, paths and theme settings', () => {
  const names = ['Home', 'Café', 'Cafe', '日本語'];
  const pages = names.map((name) => ({ name, goal: name }));
  expect(skeleton({ ...plan, pages }).pages.map((p) => p.path)).toEqual(['/', '/cafe', '/cafe-2', '/page-4']);
  expect(() => validatePlan({ ...plan, pages: [...pages, pages[0]] })).toThrow();
  const t = design({ ink: '#ffffff', paper: '#ffffff', accent: 'url(bad)', width: 99999 });
  expect(contrast(t.ink, t.paper)).toBeGreaterThanOrEqual(4.5);
  expect(t.width).toBe(1280);
});
it('retries only invalid output and never uses tools or applies a canceled response', async () => {
  let calls = 0;
  const model: ModelAdapter = {
    complete: async (input) => {
      expect(input.tools).toEqual([]);
      return { text: ++calls === 1 ? 'bad' : JSON.stringify(plan) };
    }
  };
  expect(await planWebsite('Tours', signal, model)).toEqual(plan);
  expect(calls).toBe(2);
  const controller = new AbortController();
  await expect(
    planWebsite('Tours', controller.signal, {
      complete: async () => {
        controller.abort();
        return { text: JSON.stringify(plan) };
      }
    })
  ).rejects.toThrow();
});
