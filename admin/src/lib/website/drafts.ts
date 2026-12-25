/** Themes that somebody still works on, as the website service keeps them. */
import { delivery } from './publishing';
import type { ThemeCard, ThemePack } from './themes';

export type Draft = {
  id: string;
  /** From theme.json: the name, the ID and the version of the theme. */
  name: string;
  theme: string;
  version: string;
  /** The theme that it was copied from. */
  from: string;
  by: string;
  /** Set when an agent made it. */
  agent?: { id: string; name: string };
  at: string;
  revision: number;
  /** What an agent says about a draft that waits for a person. */
  ready?: string;
};
export type DraftFile = { path: string; size: number; text?: string };
/** Text by path, or `null` for a file that goes away. */
export type Changes = Record<string, string | null>;
/** Where a mistake is. */
export type Place = { file: string; line?: number; code?: string };
export type Checked = { digest: string; theme: ThemeCard; pack: ThemePack };
export type Start = { theme?: { id: string; version: string }; zip?: string; brand?: object; name?: string; next?: boolean };

const ask = <T>(action: string, options: object = {}, signal?: AbortSignal) => delivery<T>('', 'theme-' + action, { options }, signal);
export const listDrafts = () => ask<{ drafts: Draft[] }>('drafts').then((d) => d.drafts);
export const startDraft = (start: Start) => ask<{ draft: Draft; files: DraftFile[] }>('draft-start', start);
export const openDraft = (id: string) => ask<{ draft: Draft; files: DraftFile[] }>('draft', { id });
export const writeDraft = ({ id, revision }: Draft, files: Changes) => ask<{ draft: Draft }>('draft-write', { id, revision, files }).then((d) => d.draft);
export const checkDraft = (id: string, files: Changes = {}, signal?: AbortSignal) => ask<Checked>('draft-check', { id, files }, signal);
export const installDraft = ({ id, revision }: Draft) => ask<{ theme: ThemeCard }>('draft-install', { id, revision }).then((d) => d.theme);
export const removeDraft = (id: string) => ask<object>('draft-remove', { id });
export const zipOf = (id: string) => ask<Blob>('draft-zip', { id });
export const placeOf = (e: unknown) => (e as { details?: { author?: Place } }).details?.author;
export const where = ({ file, line }: Place) => file + (line ? ', line ' + line : '');

/** A file as the service takes it. */
export const encode = (f: File) =>
  new Promise<string>((ok, no) => {
    const reader = new FileReader();
    reader.onload = () => ok(String(reader.result).split(',')[1] ?? '');
    reader.onerror = () => no(Error('This file cannot be read.'));
    reader.readAsDataURL(f);
  });
