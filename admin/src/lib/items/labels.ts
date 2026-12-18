/** How an item of another collection is named in a relation picker. */
import { isWorkflowField, type Collection } from '../api/types';

/** Field names that usually hold a human-readable name, best first. */
const PREFERRED = ['name', 'title', 'label', 'slug'];

/** The text field that names an item of the collection, or null when it has none. */
export function pickLabelField(collection: Collection | undefined): string | null {
  if (!collection) return null;
  const text = collection.fields.filter((f) => (f.type === 'string' || f.type === 'text') && !isWorkflowField(f.name));
  const preferred = PREFERRED.map((name) => text.find((f) => f.name === name)).find((f) => f !== undefined);
  return (preferred ?? text.find((f) => !f.nullable) ?? text[0])?.name ?? null;
}

/** The label of one item: its text field when it holds text, else its id. */
export function itemLabel(item: { id: string; [field: string]: unknown }, labelField: string | null): string {
  const raw = labelField ? item[labelField] : null;
  const text = typeof raw === 'string' ? raw.trim() : '';
  return text !== '' ? text : String(item.id);
}
