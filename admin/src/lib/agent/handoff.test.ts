import { describe, expect, it } from 'vitest';
import { saveHandoff, takeHandoff } from './handoff';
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

const brokenStore: KeyValueStore = {
  getItem() { throw new Error('denied'); },
  setItem() { throw new Error('denied'); },
  removeItem() { throw new Error('denied'); }
};

describe('the prompt hand-off', () => {
  it('hands a prompt over exactly once', () => {
    const store = memoryStore();
    saveHandoff('  Add a text field called subtitle to articles  ', store);
    expect(takeHandoff(store)).toBe('Add a text field called subtitle to articles');
    expect(takeHandoff(store)).toBe('');
  });

  it('keeps a multi-line prompt as typed', () => {
    const store = memoryStore();
    saveHandoff('first line\nsecond line', store);
    expect(takeHandoff(store)).toBe('first line\nsecond line');
  });

  it('drops a blank prompt instead of handing over an empty message', () => {
    const store = memoryStore();
    saveHandoff('something', store);
    saveHandoff('   \n  ', store);
    expect(takeHandoff(store)).toBe('');
  });

  it('answers empty when nothing was handed over', () => {
    expect(takeHandoff(memoryStore())).toBe('');
  });

  it('does not throw when storage is unavailable', () => {
    expect(() => saveHandoff('hello', brokenStore)).not.toThrow();
    expect(takeHandoff(brokenStore)).toBe('');
    expect(() => saveHandoff('hello', null)).not.toThrow();
    expect(takeHandoff(null)).toBe('');
  });
});
