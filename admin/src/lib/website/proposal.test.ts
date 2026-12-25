import { describe, expect, it, vi } from 'vitest';
vi.hoisted(() => vi.stubGlobal('location', { hostname: 'localhost', port: '8081' }));
import { parseQuestions } from '../agent/dialogue';
import { summarizeOp } from '../changesets/summary';
import { partOf, partsOf, proposedSites } from './proposal';
import { changes } from './publishing';
import { starter } from './site';

const op = (kind: string, more: object) => ({ payload: { kind, collection: 'studio_sites', ...more } });

describe('a proposed website', () => {
  it('is found in a change set, and other changes are not', () => {
    const document = starter();
    expect(
      proposedSites([
        op('item_update', { key: 7, data: { document }, draft: true }),
        op('item_create', { data: { name: 'New', document } }),
        op('item_update', { key: 7, data: { name: 'Other name' } }),
        op('item_delete', { key: 7 }),
        op('item_update', { collection: 'articles', key: 7, data: { document } })
      ])
    ).toEqual([{ id: '7', document }, { document }]);
  });
  it('is described without its document, and nothing else is left out', () => {
    const update = summarizeOp(op('item_update', { key: 7, data: { document: starter(), status: 'archived' }, draft: true }));
    expect(update.headline).toBe('Change a website');
    expect(update.details).toEqual(['It is saved as a draft in Website Studio. Visitors see it after you publish it.', 'Also sets status = "archived".']);
    expect(summarizeOp(op('item_create', { data: { name: 'Walks', document: {} } })).headline).toBe('Create the website "Walks"');
  });
  it('names a part so that a person and the agent find it', () => {
    const page = starter().pages[0];
    Object.assign(page.blocks[1], { kind: 'Hero', heading: 'Kyoto,\n slowly' });
    expect(partOf(page, 1)).toBe(`${page.name} (/), part 2, Hero "Kyoto, slowly": `);
    page.blocks[1].heading = 'Hero';
    expect(partOf(page, 1)).toBe(`${page.name} (/), part 2, Hero: `);
    expect(partsOf(page)).toHaveLength(page.blocks.length);
  });
  it('tells about a change that the pages do not show', () => {
    const after = { ...starter(), package: { id: 'x', name: 'X', version: '1' } } as unknown as ReturnType<typeof starter>;
    expect(changes(starter(), after)[0].note).toContain('installed theme');
  });
  it('comes with a question as a design to look at', () => {
    const website = { version: 2 };
    const [q] = parseQuestions({ questions: [{ question: 'Which?', options: [{ label: 'A', website }, { label: 'B', website: 'no' }] }] })!;
    expect(q.options).toEqual([{ label: 'A', help: '', website }, { label: 'B', help: '' }]);
  });
});
