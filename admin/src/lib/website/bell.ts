/** New answers from website forms, for the bell at the top of the admin. */
import { displayName } from '#lib/collection-name.ts';
import { api, type Collection } from '../api';
import { consentField, stateField } from './form';

export async function countNew(source: string) {
  const { data } = await api.listItems(source, {
    filter: { [stateField]: { _eq: 'new' } },
    fields: ['id'],
    limit: 100,
    totalCount: false
  });
  return data.length;
}

/** Collections that were made for a form, for the bell at the top of the admin. */
export const isStore = (c: Collection) =>
  c.name.includes('_answers') && c.fields.some((f) => f.name === stateField) && c.fields.some((f) => f.name === consentField);

export type NewAnswers = { source: string; name: string; count: number };
/** Forms with unread answers. A collection that this person may not read is left out. */
export async function newAnswers(stores: Collection[]): Promise<NewAnswers[]> {
  const counts = await Promise.all(stores.map((c) => countNew(c.name).catch(() => 0)));
  return stores.map((c, i) => ({ source: c.name, name: displayName(c), count: counts[i] })).filter((a) => a.count);
}
