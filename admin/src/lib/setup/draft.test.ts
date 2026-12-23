import { describe, expect, it } from 'vitest';
import type { Collection } from '../api/types';
import { starters } from '../starters';
import { connector, layout } from './board';
import {
  aliasOf,
  buildRequest,
  checkDraft,
  firstProblem,
  newLink,
  newQuestion,
  storedOnOther,
  type Draft,
  type LinkKind
} from './draft';

const authors = {
  name: 'authors',
  fields: [
    { name: 'name', type: 'string', nullable: false, unique: false, default: null },
    { name: 'posts', type: 'integer', nullable: true, unique: false, default: null }
  ]
} as Collection;

const draft = (over: Partial<Draft> = {}): Draft => ({
  name: 'Posts',
  questions: [newQuestion({ label: 'Title', required: true })],
  links: [],
  drafts: false,
  ...over
});
const link = (kind: LinkKind, outgoing = true, label = 'Author') => ({ ...newLink('authors', outgoing), kind, label });

describe('aliasOf', () => {
  it('makes a field name of any label', () => {
    expect(aliasOf('  Event name? ')).toBe('event_name');
    expect(aliasOf('Tiêu đề chính')).toBe('tieu_de_chinh');
    expect(aliasOf('日本')).toBe('');
  });
});

describe('checkDraft', () => {
  it('accepts every template once it has a name', () => {
    for (const t of starters.filter((s) => s.fields.length)) {
      const questions = t.fields.map((f) => newQuestion({ label: f.name, type: f.type }));
      expect(firstProblem(checkDraft(draft({ questions, drafts: true }), [])), t.key).toBeUndefined();
    }
  });

  it('names what is missing', () => {
    expect(firstProblem(checkDraft(draft({ name: ' ' }), []))).toMatch(/name/);
    expect(firstProblem(checkDraft(draft({ name: 'Authors' }), [authors]))).toMatch(/already have/);
    expect(firstProblem(checkDraft(draft({ questions: [] }), []))).toMatch(/at least one/);
    expect(firstProblem(checkDraft(draft({ questions: [newQuestion()] }), []))).toMatch(/every question/);
  });

  it('refuses an alias that cannot be used', () => {
    const bad = (label: string, drafts = false) =>
      firstProblem(checkDraft(draft({ questions: [newQuestion({ label: 'Title' }), newQuestion({ label })], drafts }), []));
    expect(bad('3D model')).toMatch(/letter/);
    expect(bad('Title')).toMatch(/different/);
    expect(bad('ID')).toMatch(/already uses/);
    expect(bad('Status')).toBeUndefined();
    expect(bad('Status', true)).toMatch(/Drafts/);
  });

  it('refuses a connection label that clashes with a question or another connection', () => {
    const questions = [newQuestion({ label: 'Author' })];
    expect(firstProblem(checkDraft(draft({ questions, links: [link('many_to_one')] }), [authors]))).toMatch(/already used/);
    expect(
      firstProblem(checkDraft(draft({ links: [link('many_to_one'), link('many_to_many')] }), [authors]))
    ).toMatch(/already used/);
  });
});

describe('buildRequest', () => {
  it('sends the questions, and their wording when the alias cannot give it back', () => {
    const { create, after } = buildRequest(
      draft({
        name: 'Bài viết',
        questions: [newQuestion({ label: 'Title', required: true }), newQuestion({ label: 'Who wrote it?', alias: 'writer' })],
        drafts: true
      }),
      []
    );
    expect(create).toEqual({
      name: 'bai_viet',
      display_name: 'Bài viết',
      workflow: 'draft_publish',
      fields: [
        { name: 'title', type: 'string', nullable: false, unique: false },
        { name: 'writer', type: 'string', nullable: true, unique: false, description: 'Who wrote it?' }
      ]
    });
    expect(after).toEqual([]);
  });

  it('starts a connection on the new collection, whichever way it was drawn', () => {
    expect(storedOnOther(newLink('authors', true))).toBe(false);
    expect(storedOnOther(newLink('authors', false))).toBe(false);
  });

  it('stores many to one and many to many on the new collection', () => {
    const { create } = buildRequest(draft({ links: [link('many_to_one'), link('many_to_many', true, 'Editors')] }), [authors]);
    expect(create.relations).toEqual([
      { name: 'author', kind: 'many_to_one', target: 'authors', on_delete: 'restrict' },
      { name: 'editors', kind: 'many_to_many', target: 'authors', on_delete: 'cascade' }
    ]);
  });

  it('makes the key of a one to one unique', () => {
    const { create } = buildRequest(draft({ links: [link('one_to_one')] }), [authors]);
    expect(create.relations?.[0].kind).toBe('many_to_one');
    expect(create.fields.at(-1)).toMatchObject({ name: 'author_id', type: 'uuid', unique: true, nullable: true });
  });

  it('adds a one to many to the other collection, under a free name', () => {
    const request = buildRequest(draft({ links: [link('one_to_many')] }), [authors]);
    expect(request.create.relations).toBeUndefined();
    expect(request.after).toEqual([
      {
        collection: 'authors',
        relation: { name: 'posts_2', kind: 'many_to_one', target: 'posts', on_delete: 'restrict', inverse: 'author' }
      }
    ]);
  });
});

describe('board', () => {
  it('keeps every card on the board and apart from the others', () => {
    for (const width of [300, 700, 860, 1076]) {
      for (let n = 0; n <= 9; n++) {
        const { card, height, me, others } = layout(n, width);
        const all = [me, ...others];
        all.forEach((p, i) => {
          expect(p.x - card.w / 2).toBeGreaterThanOrEqual(0);
          expect(p.x + card.w / 2).toBeLessThanOrEqual(width);
          expect(p.y - card.h / 2).toBeGreaterThanOrEqual(0);
          expect(p.y + card.h / 2).toBeLessThanOrEqual(height);
          for (const q of all.slice(i + 1)) {
            expect(Math.abs(p.x - q.x) >= card.w || Math.abs(p.y - q.y) >= card.h, `${width}/${n}`).toBe(true);
          }
        });
      }
    }
  });

  it('goes around the cards in between', () => {
    const { card } = layout(6, 1000);
    const { middle } = connector({ x: 140, y: 100 }, { x: 140, y: 500 }, card, 1000);
    expect(middle.x).toBeGreaterThan(140 + card.w / 2);
  });
});
