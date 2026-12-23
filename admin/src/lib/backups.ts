/** Data and wording of the Backups screen over `/backups` (DC13). The server counts in UTC, people see local time. */
import { api } from './api/index.ts';

export type Every = 'hour' | 'day' | 'week' | 'never';

export interface Plan {
  every: Every;
  /** In UTC, like `weekday` (1 is Monday). */
  hour: number;
  weekday: number;
  keep_days: number;
  keep_months: number;
  check_weekly: boolean;
}

export type Part = 'main' | 'flex' | 'vault';

export interface Backup {
  name: string;
  taken_at: string;
  finished_at: string;
  version: string;
  bytes: number;
  parts: { part: Part; bytes: number }[];
  checked_at: string | null;
  check_error: string | null;
}

export type Kind = 'backup' | 'check' | 'restore' | 'delete';

export interface Run {
  id: string;
  kind: Kind;
  state: 'waiting' | 'running' | 'done' | 'failed';
  backup: string | null;
  asked_by: string | null;
  asked_at: string;
  started_at: string | null;
  finished_at: string | null;
  error: string | null;
  result: { part: Part; database: string }[] | null;
}

export type Trouble = 'backup_failed' | 'backup_check_failed' | 'backup_late';

export type BackupState = { set_up: false } | {
  set_up: true;
  storage: {
    kind: 'folder' | 's3';
    place: string;
    key_id: string;
    flex: boolean;
    /** `null`: there is no secret manager; `false`: its secrets are in no backup. */
    secrets: boolean | null;
  };
  plan: Plan;
  trouble: Trouble | null;
  backups: Backup[];
  runs: Run[];
};

const at = (name: string) => `/backups/${encodeURIComponent(name)}`;

export const getBackups = async () =>
  ((await api.request('GET', '/backups')).body as { data: BackupState }).data;
export const savePlan = (p: Plan) => {
  const { every, hour, weekday, keep_days, keep_months, check_weekly } = p;
  return api.request('PUT', '/backups/plan', { body: { every, hour, weekday, keep_days, keep_months, check_weekly } });
};
export const backUp = () => api.request('POST', '/backups');
export const checkBackup = (name: string) => api.request('POST', `${at(name)}/check`);
export const restoreBackup = (name: string) => api.request('POST', `${at(name)}/restore`);
export const deleteBackup = (name: string) => api.request('DELETE', at(name));

/* -------------------------------------------------------------------- time */

/** The moment of this week with this UTC weekday and hour. */
function moment(weekday: number, hour: number, now: Date): Date {
  const today = now.getUTCDay() || 7;
  return new Date(Date.UTC(now.getUTCFullYear(), now.getUTCMonth(), now.getUTCDate() + weekday - today, hour));
}

const localDay = (d: Date) => d.getDay() || 7;

/** Every hour of the day in local time, with the UTC hour the server wants. */
export function hours(now = new Date()): { utc: number; label: string }[] {
  return Array.from({ length: 24 }, (_, utc) => ({
    utc,
    label: moment(1, utc, now).toLocaleTimeString('en-GB', { hour: '2-digit', minute: '2-digit' })
  })).sort((a, b) => a.label.localeCompare(b.label));
}

export const WEEKDAYS = ['Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday', 'Saturday', 'Sunday'];

/** The local weekday (1 is Monday) of a moment in UTC. */
export const toLocalDay = (weekday: number, hour: number, now = new Date()) => localDay(moment(weekday, hour, now));

/** The UTC weekday for a local one. */
export const toUtcDay = (local: number, hour: number, now = new Date()) =>
  [1, 2, 3, 4, 5, 6, 7].find((d) => toLocalDay(d, hour, now) === local) ?? local;

/* ------------------------------------------------------------------- words */

export const PARTS: Record<Part, string> = { main: 'Main database', flex: 'Flex database', vault: 'Secrets' };

/** The setting that names each database, for after a restore. */
export const SETTINGS: Record<Part, string> = {
  main: 'DATABASE_URL',
  flex: 'CONTENTERA_FLEX_DATABASE_URL',
  vault: 'CONTENTERA_VAULT_DATABASE_URL_FILE'
};

export const TROUBLE: Record<Trouble, { title: string; text: string }> = {
  backup_failed: { title: 'The last backup failed', text: 'Contentera tries again within half an hour.' },
  backup_check_failed: {
    title: 'A backup did not pass its test',
    text: 'It could not be restored. Make a new backup and test it.'
  },
  backup_late: { title: 'A backup is late', text: 'The newest one is older than the plan allows.' }
};

const DOING: Record<Kind, string> = {
  backup: 'Making a backup',
  check: 'Testing a backup',
  restore: 'Restoring a backup',
  delete: 'Deleting a backup'
};

/** What happens right now, or what will next. */
export function doing(runs: Run[]): string {
  const run = runs.find((r) => r.state === 'running') ?? runs.filter((r) => r.state === 'waiting').at(-1);
  return run ? DOING[run.kind] : '';
}

/** Whether this is asked for or under way. */
export const pending = (runs: Run[], kind: Kind, name: string | null = null) =>
  runs.some((r) => r.kind === kind && (name === null || r.backup === name) && (r.state === 'waiting' || r.state === 'running'));

/** Why the last thing that ended did not work. */
export const lastError = (runs: Run[]) => {
  const last = runs.find((r) => r.finished_at);
  return last?.state === 'failed' ? last.error : null;
};

export function tested(b: Backup): { tone: 'ok' | 'danger' | 'neutral'; text: string } {
  if (!b.checked_at) return { tone: 'neutral', text: 'Not tested' };
  return b.check_error ? { tone: 'danger', text: 'Test failed' } : { tone: 'ok', text: 'Test passed' };
}

export const when = (iso: string) =>
  new Date(iso).toLocaleString('en-GB', { day: 'numeric', month: 'short', year: 'numeric', hour: '2-digit', minute: '2-digit' });

/** How long it took: `8 s`, `3 min`. */
export function took(b: Pick<Backup, 'taken_at' | 'finished_at'>): string {
  const secs = Math.max(1, Math.round((Date.parse(b.finished_at) - Date.parse(b.taken_at)) / 1000));
  return secs < 90 ? `${secs} s` : `${Math.round(secs / 60)} min`;
}
