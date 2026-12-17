import { expect, it } from 'vitest';
import { limit, safeLink, uncertain, type Channel } from './omni';

it('uses platform caption limits and the connected instance’s character limit', () => {
  const channel: Channel = {
    id: '1', kind: 'telegram', name: 'News', status: 'active', config: {},
    adapter: { kind: 'telegram', max_caption: 1024, max_text: 4096, can_delete: true }
  };
  expect(limit(channel, true)).toBe(1024);
  expect(limit(channel, false)).toBe(4096);
  expect(limit({ ...channel, kind: 'mastodon', config: { max_characters: 750 } }, true)).toBe(750);
});

it('requires a duplicate warning for both forms of ambiguous receipt', () => {
  const failed = { id: '1', channel_id: '2', state: 'failed', attempt: 1 };
  expect(uncertain(failed)).toBe(false);
  expect(uncertain({ ...failed, last_error_class: 'outcome_unknown' })).toBe(true);
  expect(uncertain({ ...failed, ambiguous: true })).toBe(true);
});

it('renders only HTTP platform receipts without credentials', () => {
  expect(safeLink('https://example.org/1')).toBe('https://example.org/1');
  for (const value of ['javascript:alert(1)', 'data:text/html,test', 'https://token@example.org', '/internal']) {
    expect(safeLink(value)).toBeUndefined();
  }
});
