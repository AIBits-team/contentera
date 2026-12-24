import { describe, expect, it, vi } from 'vitest';
import {
  MAX_CONVERSATIONS,
  MAX_ENTRIES,
  MAX_TITLE,
  clearConversations,
  getConversation,
  loadConversations,
  newConversationId,
  removeConversation,
  saveConversation,
  titleOf,
  type Conversation
} from './history';
import type { KeyValueStore } from './connection';

function memoryStore(): KeyValueStore & { data: Map<string, string> } {
  const data = new Map<string, string>();
  return {
    data,
    getItem: (key) => data.get(key) ?? null,
    setItem: (key, value) => void data.set(key, value),
    removeItem: (key) => void data.delete(key)
  };
}

const conversation = (id: string, updatedAt: string, title = `Conversation ${id}`, ownerId = 'u-1'): Conversation => ({
  id,
  ownerId,
  agentId: 'agent-1',
  title,
  updatedAt,
  entries: [{ kind: 'me', text: title }]
});

describe('titleOf', () => {
  it('takes the first line and trims it', () => {
    expect(titleOf('  Add a field\nand make it required  ')).toBe('Add a field');
  });

  it('cuts a long title and marks it', () => {
    const title = titleOf('x'.repeat(MAX_TITLE + 20));
    expect(title).toHaveLength(MAX_TITLE);
    expect(title.endsWith('…')).toBe(true);
  });
});

describe('the conversation history', () => {
  it('starts empty and stores a conversation', () => {
    const store = memoryStore();
    expect(loadConversations(undefined, store)).toEqual([]);
    saveConversation(conversation('a', '2026-12-18T10:00:00Z'), store);
    const list = loadConversations(undefined, store);
    expect(list).toHaveLength(1);
    expect(list[0]).toMatchObject({ id: 'a', ownerId: 'u-1', agentId: 'agent-1', title: 'Conversation a' });
  });

  it('lists conversations newest first and replaces one that is saved again', () => {
    const store = memoryStore();
    saveConversation(conversation('a', '2026-12-18T10:00:00Z'), store);
    saveConversation(conversation('b', '2026-12-18T11:00:00Z'), store);
    saveConversation(conversation('a', '2026-12-18T12:00:00Z', 'Renamed'), store);
    expect(loadConversations(undefined, store).map((c) => c.id)).toEqual(['a', 'b']);
    expect(getConversation('a', store)?.title).toBe('Renamed');
  });

  it('shows a person only their own conversations', () => {
    const store = memoryStore();
    saveConversation(conversation('mine', '2026-12-18T10:00:00Z', 'Mine', 'u-1'), store);
    saveConversation(conversation('theirs', '2026-12-18T11:00:00Z', 'Theirs', 'u-2'), store);
    expect(loadConversations('u-1', store).map((c) => c.id)).toEqual(['mine']);
    expect(loadConversations('u-2', store).map((c) => c.id)).toEqual(['theirs']);
    expect(loadConversations('u-3', store)).toEqual([]);
    // Without an owner every stored conversation is listed, newest first.
    expect(loadConversations(undefined, store).map((c) => c.id)).toEqual(['theirs', 'mine']);
  });

  it('titles a conversation from its first message when it has no title', () => {
    const store = memoryStore();
    saveConversation(
      { id: 'a', ownerId: 'u-1', agentId: 'agent-1', title: '', updatedAt: '2026-12-18T10:00:00Z', entries: [{ kind: 'agent', reply: { text: 'hi', actions: [] } }, { kind: 'me', text: 'Add a field' }] },
      store
    );
    expect(getConversation('a', store)?.title).toBe('Add a field');
  });

  it('keeps the newest conversations and the newest entries', () => {
    const store = memoryStore();
    for (let i = 0; i < MAX_CONVERSATIONS + 5; i += 1) {
      saveConversation(conversation(`c${i}`, `2026-12-18T10:${String(i).padStart(2, '0')}:00Z`), store);
    }
    const list = loadConversations(undefined, store);
    expect(list).toHaveLength(MAX_CONVERSATIONS);
    expect(list[0].id).toBe(`c${MAX_CONVERSATIONS + 4}`);

    const entries = Array.from({ length: MAX_ENTRIES + 10 }, (_, i) => ({ kind: 'me' as const, text: `m${i}` }));
    saveConversation({ ...conversation('long', '2026-12-19T10:00:00Z'), entries }, store);
    const stored = getConversation('long', store);
    expect(stored?.entries).toHaveLength(MAX_ENTRIES);
    expect(stored?.entries[0]).toEqual({ kind: 'me', text: 'm10' });
  });

  it('keeps an agent reply with its tool traces and change set', () => {
    const store = memoryStore();
    saveConversation(
      {
        id: 'a',
        ownerId: 'u-1',
        agentId: 'agent-1',
        title: 'Add a field',
        updatedAt: '2026-12-18T10:00:00Z',
        entries: [
          { kind: 'me', text: 'Add a field' },
          { kind: 'agent', reply: { text: 'Proposed.', actions: [{ tool: 'propose_changes', arguments: {}, ok: true, summary: 'proposed' }], changeSet: { id: 'cs-1', status: 'proposed' } } },
          { kind: 'problem', text: 'Stopped.', code: 'token' }
        ]
      },
      store
    );
    expect(getConversation('a', store)?.entries[1]).toMatchObject({ kind: 'agent', reply: { changeSet: { id: 'cs-1' } } });
    expect(getConversation('a', store)?.entries[2]).toEqual({ kind: 'problem', text: 'Stopped.', code: 'token' });
  });

  it('removes one conversation and clears them all', () => {
    const store = memoryStore();
    saveConversation(conversation('a', '2026-12-18T10:00:00Z'), store);
    saveConversation(conversation('b', '2026-12-18T11:00:00Z'), store);
    expect(removeConversation('a', store).map((c) => c.id)).toEqual(['b']);
    expect(getConversation('a', store)).toBeNull();
    clearConversations(store);
    expect(loadConversations(undefined, store)).toEqual([]);
  });

  it('ignores corrupt storage and malformed entries', () => {
    const store = memoryStore();
    store.setItem('contentera.agent-conversations', 'not json');
    expect(loadConversations(undefined, store)).toEqual([]);

    store.setItem(
      'contentera.agent-conversations',
      JSON.stringify([
        { id: 'ok', ownerId: 'u-1', agentId: 'agent-1', title: 'Fine', updatedAt: '2026-12-18T10:00:00Z', entries: [{ kind: 'me', text: 'Fine' }, { kind: 'nonsense' }, 42] },
        // Stored before conversations had an owner: nobody may be shown it.
        { id: 'orphan', agentId: 'agent-1', title: 'Orphan', updatedAt: '2026-12-18T11:00:00Z', entries: [{ kind: 'me', text: 'Orphan' }] },
        { id: 7, agentId: 'agent-1' },
        'garbage'
      ])
    );
    const list = loadConversations(undefined, store);
    expect(list).toHaveLength(1);
    expect(list[0].entries).toEqual([{ kind: 'me', text: 'Fine' }]);
  });

  it('answers empty when storage is unavailable', () => {
    expect(loadConversations(undefined, null)).toEqual([]);
    expect(loadConversations('u-1', null)).toEqual([]);
    expect(getConversation('a', null)).toBeNull();
    expect(() => saveConversation(conversation('a', '2026-12-18T10:00:00Z'), null)).not.toThrow();
    expect(() => removeConversation('a', null)).not.toThrow();
    expect(() => clearConversations(null)).not.toThrow();
  });

  it('gives every conversation its own id', () => {
    const ids = new Set(Array.from({ length: 50 }, () => newConversationId()));
    expect(ids.size).toBe(50);
  });

  it('makes a UUID without HTTPS as well', () => {
    vi.stubGlobal('crypto', { getRandomValues: crypto.getRandomValues.bind(crypto) });
    const id = newConversationId();
    vi.unstubAllGlobals();
    expect(id).toMatch(/^[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}$/);
  });
});

describe('plans, answers and reactions', () => {
  const record = {
    title: 'Plan', steps: [{ title: 'Look', detail: '', size: 'small' as const, approval: false, tokens: 5 }],
    at: 0, started: true, planning: 3, used: { tokens: 8, cost: 0.01 }
  };
  const reopen = (entries: unknown[]) => {
    const store = memoryStore();
    saveConversation({ ...conversation('a', '2026-12-24T10:00:00Z'), entries: entries as Conversation['entries'] }, store);
    return getConversation('a', store)!.entries;
  };

  it('come back as they were, and a plan that was still running as stopped', () => {
    const entries = [
      { kind: 'me', text: 'Hi', reaction: '👍' },
      { kind: 'answers', answers: [{ question: 'Who?', answer: 'Everyone' }] },
      { kind: 'plan', record },
      { kind: 'proposal', changeSet: 'cs-1' }
    ];
    const read = reopen(entries);
    expect(read.map((e) => e.kind)).toEqual(['me', 'answers', 'plan', 'proposal']);
    expect(read[0]).toEqual(entries[0]);
    expect(read[2]).toMatchObject({ record: { outcome: 'stopped', at: 0 } });
  });

  it('drops a plan that was only offered, a broken one and an unknown emoji', () => {
    expect(reopen([
      { kind: 'me', text: 'Hi', reaction: '<b>' },
      { kind: 'plan', record: { ...record, started: false } },
      { kind: 'plan', record: { ...record, steps: [{ title: 1 }] } }
    ])).toEqual([{ kind: 'me', text: 'Hi' }]);
  });
});
