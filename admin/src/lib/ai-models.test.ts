import { describe, expect, it } from 'vitest';
import { amount, money, size, spent, state, used, whose, type Connection } from './ai-models.ts';

const connection = (over: Partial<Connection>): Connection => ({
  id: '1', provider: 'anthropic', name: 'Claude', address: 'https://api.anthropic.com/v1', status: 'ready', trouble: null,
  billing: 'per_token', key_hint: '4f2a', key_set_at: '', checked_at: '', access: 'everyone', roles: [], created_by: null,
  monthly_limit: '50', spent: '12.4', models: [], ...over
});

describe('amounts', () => {
  it('keeps every decimal of a price', () => {
    expect(['4', '0.10', '0.075', '20.00'].map(money)).toEqual(['$4.00', '$0.10', '$0.075', '$20.00']);
  });
  it('never says that nothing was spent when something was', () => {
    expect(['0', '0.004', '12.4'].map(spent)).toEqual(['$0.00', 'Less than $0.01', '$12.40']);
  });
  it('shortens token counts', () => {
    expect([null, 922_000, 1_000_000, 1_050_000, 128_000].map(size)).toEqual(['Not known', '922K', '1M', '1.1M', '128K']);
  });
  it('takes amounts as people type them', () => {
    expect([' $12,50', '50'].map(amount)).toEqual(['12.50', '50']);
  });
});

describe('keys', () => {
  it('names the provider once enough is typed', () => {
    expect(whose('sk-ant-')).toBeNull();
    expect(whose(' sk-ant-api03-abc')).toBe('Claude');
    expect(whose('gsk_0123456789')).toBe('Groq');
    // DeepSeek and older OpenAI keys look the same.
    expect(whose('sk-0123456789abcdef')).toBeNull();
  });
});

describe('the state of a connection', () => {
  it('says what is wrong, or who can use it', () => {
    expect(state(connection({}))).toMatchObject({ label: 'Ready', text: 'Key ends in 4f2a. Everyone who can use the Assistant.' });
    expect(state(connection({ spent: '40' })).label).toBe('Near its limit');
    expect(state(connection({ spent: '50', status: 'limit_reached' })).label).toBe('Limit reached');
    expect(state(connection({ trouble: 'key_refused', status: 'needs_attention' })).text).toContain('4f2a');
  });
  it('tells a server of your own from one elsewhere', () => {
    expect(state(connection({ key_hint: null, address: 'http://host.docker.internal:11434/v1' })).text).toMatch(/^Runs on this server/);
    expect(state(connection({ key_hint: null, address: 'https://ai.example.com/v1' })).text).toMatch(/^At ai\.example\.com\./);
  });
  it('has no share without a limit', () => {
    expect(used(connection({ monthly_limit: null }))).toBeNull();
    expect(used(connection({ spent: '80' }))).toBe(1);
  });
});
