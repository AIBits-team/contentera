import { afterEach, describe, expect, it } from 'vitest';
import { doing, hours, lastError, pending, tested, toLocalDay, took, toUtcDay, type Backup, type Run } from './backups.ts';

const run = (over: Partial<Run>): Run => ({
  id: '1', kind: 'backup', state: 'done', backup: null, asked_by: null, asked_at: '', started_at: null,
  finished_at: '2026-12-23T02:00:00Z', error: null, result: null, ...over
});

describe('time', () => {
  const zone = process.env.TZ;
  afterEach(() => { process.env.TZ = zone; });
  const now = new Date('2026-12-23T09:00:00Z');

  it('shows UTC hours in local time', () => {
    process.env.TZ = 'Asia/Ho_Chi_Minh';
    expect(hours(now)[0]).toEqual({ utc: 17, label: '00:00' });
    expect(hours(now).find((h) => h.utc === 2)?.label).toBe('09:00');
    process.env.TZ = 'Asia/Kolkata';
    expect(hours(now)[0]).toEqual({ utc: 19, label: '00:30' });
  });

  it('turns a local weekday into the one in UTC and back', () => {
    process.env.TZ = 'Asia/Ho_Chi_Minh';
    // 02:00 on Monday there is still Sunday in UTC.
    expect(toUtcDay(1, 19, now)).toBe(7);
    expect(toLocalDay(7, 19, now)).toBe(1);
    expect(toUtcDay(1, 2, now)).toBe(1);
    process.env.TZ = 'America/New_York';
    expect(toUtcDay(7, 2, now)).toBe(1);
  });
});

describe('words', () => {
  it('says what is going on', () => {
    expect(doing([run({})])).toBe('');
    const runs = [run({ kind: 'delete', state: 'waiting', finished_at: null }), run({ kind: 'check', state: 'waiting', finished_at: null, backup: 'a' })];
    // The one that was asked for first is next.
    expect(doing(runs)).toBe('Testing a backup');
    expect(doing([...runs, run({ state: 'running', finished_at: null })])).toBe('Making a backup');
    expect(pending(runs, 'check', 'a')).toBe(true);
    expect(pending(runs, 'check', 'b')).toBe(false);
    expect(pending(runs, 'backup')).toBe(false);
  });

  it('shows an error only until something worked again', () => {
    const failed = run({ state: 'failed', error: 'no space' });
    expect(lastError([run({ state: 'running', finished_at: null }), failed])).toBe('no space');
    expect(lastError([run({}), failed])).toBeNull();
  });

  it('sums up a backup', () => {
    const b = { checked_at: null, check_error: null } as Backup;
    expect(tested(b).text).toBe('Not tested');
    expect(tested({ ...b, checked_at: 'x' }).tone).toBe('ok');
    expect(tested({ ...b, checked_at: 'x', check_error: 'cut off' }).tone).toBe('danger');
    expect(took({ taken_at: '2026-12-23T02:00:00Z', finished_at: '2026-12-23T02:00:08Z' })).toBe('8 s');
    expect(took({ taken_at: '2026-12-23T02:00:00Z', finished_at: '2026-12-23T02:03:10Z' })).toBe('3 min');
  });
});
