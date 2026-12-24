// @vitest-environment jsdom
import { afterEach, describe, expect, it, vi } from 'vitest';
import { api, type Collection, type Item, type Permission } from '../api';
import { answerForms, completeStore, createStore, csv, fieldName, letVisitorsSend } from './answers';
import { isStore, newAnswers } from './bell';
import { formSpec, parseQuestions, parseReach } from './form';
import { fault, wordsFor, type Question } from './questions';
import { findProblems } from './publishing';
import { parseSite, section, starter } from './site';

const visitor = vi.hoisted(() => ({ access: vi.fn() }));
vi.mock('./delivery', async (original) => ({ ...(await original<object>()), visitorAccess: visitor.access }));
afterEach(() => vi.restoreAllMocks());

const rule = (over: Partial<Permission>): Permission => ({
  collection: 'contact_answers',
  action: 'create',
  fields: null,
  filter: null,
  validation: null,
  presets: null,
  ...over
});
function backend(collections: unknown[], rules: Permission[] = []) {
  vi.spyOn(api, 'me').mockResolvedValue({ admin: true } as never);
  vi.spyOn(api, 'getSchema').mockImplementation(async () => ({ version: 1, collections }) as never);
  vi.spyOn(api, 'getPermissions').mockImplementation(async () => rules);
  vi.spyOn(api, 'setPermissions').mockImplementation(async (_role, next) => (rules = next) as never);
  vi.spyOn(api, 'createCollection').mockResolvedValue({} as never);
  return () => rules;
}

describe('questions', () => {
  it('knows a good answer from a bad one', () => {
    const q = (kind: Question['kind'], extra = {}) => ({ kind, ...extra });
    expect(fault(q('short', { required: true }), '  ')).toBe('empty');
    expect(fault(q('short'), '')).toBeNull();
    expect(fault(q('short'), 'x'.repeat(201))).toBe('long');
    for (const good of ['a@b.vn', 'first.last+tag@mail.example.com']) expect(fault(q('email'), good)).toBeNull();
    for (const bad of ['a@b', 'a b@c.de', 'a@b.vn,c@d.vn', '"<x>"@b.vn']) expect(fault(q('email'), bad)).toBe('email');
    expect(fault(q('phone'), '+84 (0)912 345 678')).toBeNull();
    expect(fault(q('phone'), 'call me')).toBe('phone');
    expect(fault(q('date'), '2027-02-20')).toBeNull();
    expect(fault(q('date'), '20-02-2027')).toBe('date');
    expect(fault(q('choice', { choices: ['A'] }), 'B')).toBe('choice');
  });
  it('speaks the language of the website', () => {
    expect(wordsFor('vi-VN').Contact).toBe('Gửi');
    expect(wordsFor('fr').Contact).toBe('Send');
  });
  it('refuses questions that could not be answered or kept', () => {
    const one = { id: 'a', label: 'Tour', kind: 'choice', choices: [' A ', 'A', ''] };
    expect(parseQuestions([one])[0].choices).toEqual(['A']);
    for (const bad of [[], [{ ...one, choices: [] }], [one, one], [{ ...one, kind: 'file' }], [{ ...one, field: 'Bad Name' }]])
      expect(() => parseQuestions(bad)).toThrow();
    expect(() => parseQuestions([{ ...one, field: 'x' }, { ...one, id: 'b', field: 'x' }])).toThrow(/same field/);
  });
  it('accepts only a plain https address for answers', () => {
    expect(parseReach({ address: 'https://forms.example.com' })).toEqual({ address: 'https://forms.example.com' });
    for (const address of ['http://a.b', 'https://a.b/x', 'https://a.b/', 'data:text/html,x'])
      expect(() => parseReach({ address })).toThrow();
    expect(() => parseReach({ email: 'a@b.c?bcc=d@e.f' })).toThrow();
    expect(parseReach({})).toBeUndefined();
  });
  it('gives websites with questions a new version, and still reads earlier forms', () => {
    const site = starter();
    site.pages[0].blocks[0] = section('Contact');
    expect(parseSite(site).version).toBe(18);
    delete site.pages[0].blocks[0].settings!.questions;
    expect(parseSite(site).version).toBeLessThan(17);
    expect(formSpec(site.pages[0].blocks[0])).toMatchObject({
      consent: true,
      questions: [{ field: 'name' }, { field: 'email' }, { field: 'message' }]
    });
  });
});

describe('answers', () => {
  it('names fields after the questions', () => {
    expect(fieldName('Bạn muốn đi đâu?', [])).toBe('ban_muon_di_dau');
    expect(fieldName('Order', [])).toBe('order_answer');
    expect(fieldName('Email', ['email'])).toBe('email_2');
    expect(fieldName('2027?', [])).toBe('answer');
    expect(fieldName('Created at', [])).toBe('visitor_created_at');
  });
  it('makes a collection that visitors can only add to', async () => {
    const rules = backend([{ name: 'contact_answers', fields: [] }], [rule({ collection: 'articles', action: 'read' })]);
    const settings = await createStore(section('Contact'));
    expect(settings).toMatchObject({ source: 'contact_answers_2', tracked: true });
    expect(settings.questions!.map((q) => q.field)).toEqual(['name', 'email', 'message']);
    expect(rules()).toEqual([
      rule({ collection: 'articles', action: 'read' }),
      rule({
        collection: 'contact_answers_2',
        fields: ['name', 'email', 'message', 'consent', 'inbox'],
        validation: { inbox: { _in: ['new', 'spam'] } }
      })
    ]);
  });
  it('adds a field for a later question, and keeps earlier rules', async () => {
    const block = section('Contact');
    block.settings = {
      ...block.settings,
      source: 'mine',
      questions: [
        { id: 'a', label: 'Name', kind: 'short', field: 'who' },
        { id: 'b', label: 'Your wish', kind: 'long' }
      ]
    };
    const before = rule({ collection: 'mine', fields: ['who'], presets: { site: 1 } });
    const rules = backend([{ name: 'mine', fields: [{ name: 'who' }] }], [before]);
    const add = vi.spyOn(api, 'addField').mockResolvedValue({} as never);
    const { questions } = await completeStore(block);
    expect(questions![1].field).toBe('your_wish');
    expect(add).toHaveBeenCalledExactlyOnceWith('mine', expect.objectContaining({ name: 'your_wish', type: 'text' }));
    expect(rules()).toEqual([{ ...before, fields: ['who', 'your_wish'] }]);
    await letVisitorsSend('mine', ['who'], false);
    expect(rules()).toHaveLength(1);
  });
  it('checks before publishing that answers arrive and stay private', async () => {
    const site = starter();
    site.pages[3].blocks[0] = section('Contact');
    const settings = site.pages[3].blocks[0].settings!;
    const reasons = async () =>
      (await findProblems(site)).filter((p) => p.places[0]?.kind === 'Contact').map((p) => p.reason);
    const permissions: Permission[] = [];
    backend([{ name: 'contact_answers', fields: ['name', 'email', 'message'].map((name) => ({ name })) }], permissions);
    visitor.access.mockImplementation(async (source: string) => (source === 'contact_answers' ? 'private' : 'open'));
    expect(await reasons()).toEqual(['form']);
    settings.source = 'contact_answers';
    expect(await reasons()).toEqual(['form']);
    for (const q of settings.questions!) q.field = q.id;
    expect(await reasons()).toEqual(['send']);
    permissions.push(rule({ fields: ['name', 'email', 'message'] }));
    expect(await reasons()).toEqual([]);
    visitor.access.mockResolvedValue('open');
    expect(await reasons()).toEqual(['exposed']);
    settings.source = 'gone';
    expect(await reasons()).toEqual(['missing']);
    expect(answerForms(site)).toMatchObject([{ source: 'gone', name: 'Contact on Newsletter' }]);
  });
  it('writes a file that a spreadsheet opens safely', () => {
    const questions: Question[] = [{ id: 'a', label: 'Name', kind: 'short', field: 'name' }];
    const item = (name: string) => ({ id: name, created_at: '2026-12-23', name }) as unknown as Item;
    const lines = csv(questions, [item('=1+1'), item('+84 912'), item('Mai, "Lan"')]).split('\r\n');
    expect(lines).toEqual(['\ufeffSent,Name', "2026-12-23,'=1+1", '2026-12-23,+84 912', '2026-12-23,"Mai, ""Lan"""', '']);
  });
  it('counts new answers for the bell', async () => {
    const store = { name: 'contact_answers', fields: [{ name: 'inbox' }, { name: 'consent' }] } as unknown as Collection;
    expect(isStore(store)).toBe(true);
    expect(isStore({ ...store, name: 'articles' })).toBe(false);
    vi.spyOn(api, 'listItems')
      .mockResolvedValueOnce({ data: [{ id: '1' }, { id: '2' }] } as never)
      .mockRejectedValueOnce(Error('no'));
    expect(await newAnswers([store, { ...store, name: 'signup_answers' }])).toEqual([
      { source: 'contact_answers', name: 'Contact answers', count: 2 }
    ]);
  });
});
