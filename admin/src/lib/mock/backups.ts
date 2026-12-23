/** Sample backups for the mock backend: made up, but the same shape and rules as `/backups` (DC13). */
import type { Backup, BackupState, Kind, Plan, Run } from '../backups.ts';

type Fail = (status: number, code: string, message: string) => never;
const DAY = 86_400_000;

export class MockBackups {
  plan: Plan = { every: 'day', hour: 19, weekday: 1, keep_days: 14, keep_months: 12, check_weekly: true };
  backups: Backup[] = Array.from({ length: 5 }, (_, i) => this.#made(Date.now() - i * DAY - 6 * 3_600_000, 312_000_000 - i * 2_400_000, i));
  runs: Run[] = [];
  #next = 1;

  #made(at: number, bytes: number, i: number): Backup {
    const taken = new Date(at).toISOString();
    return {
      name: `${taken.slice(0, 19).replaceAll(':', '-')}Z-0000000${i}`,
      taken_at: taken, finished_at: new Date(at + 41_000).toISOString(), version: '1.0.0', bytes,
      parts: [{ part: 'main', bytes: bytes * 0.8 }, { part: 'flex', bytes: bytes * 0.2 }],
      checked_at: i === 2 ? new Date(at + 60_000).toISOString() : null, check_error: null
    };
  }

  view(): BackupState {
    // What was asked for is done by the time somebody looks again.
    const state: BackupState = {
      set_up: true, trouble: null, plan: this.plan, backups: [...this.backups], runs: this.runs.map((r) => ({ ...r })),
      storage: { kind: 's3', place: 'contentera-backups/site', key_id: '9f86d081', flex: true, secrets: null }
    };
    for (const r of [...this.runs].reverse()) if (r.state === 'waiting') this.#finish(r);
    return state;
  }

  #finish(run: Run) {
    const b = this.backups.find((x) => x.name === run.backup);
    if (run.kind === 'backup') {
      const made = this.#made(Date.now(), 313_000_000, 9);
      this.backups = [made, ...this.backups];
      run.backup = made.name;
    }
    if (run.kind === 'check' && b) b.checked_at = new Date().toISOString();
    if (run.kind === 'delete') this.backups = this.backups.filter((x) => x !== b);
    if (run.kind === 'restore') {
      run.result = [
        { part: 'main', database: 'contentera_restored_20261223090000' },
        { part: 'flex', database: 'contentera_flex_restored_20261223090000' }
      ];
    }
    run.state = 'done';
    run.finished_at = new Date().toISOString();
  }

  ask(kind: Kind, backup: string | null, fail: Fail): Run {
    if (backup !== null && !this.backups.some((b) => b.name === backup)) fail(404, 'not_found', 'no such backup');
    const run: Run = {
      id: String(this.#next++), kind, state: 'waiting', backup, asked_by: 'admin', asked_at: new Date().toISOString(),
      started_at: null, finished_at: null, error: null, result: null
    };
    this.runs = [run, ...this.runs];
    return run;
  }
}
