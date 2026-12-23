/** What people see of a collection: its display name, and whether the Content menu lists it. */
import type { Collection } from '#lib/api/types.ts';

/** Longest display name the server accepts, in characters. */
export const MAX_DISPLAY_NAME = 100;

/** The name used when none was given (the server does the same): `customer_orders` is "Customer orders". */
export function generatedName(name: string): string {
  const spaced = name.replaceAll('_', ' ').trim();
  return spaced ? spaced.charAt(0).toUpperCase() + spaced.slice(1) : name;
}

type Named = Pick<Collection, 'name' | 'display_name'>;

export const displayName = (c: Named): string => c.display_name?.trim() || generatedName(c.name);

/** The display name of a collection known only by its system name. */
export function displayNameOf(name: string, collections: readonly Named[] | undefined): string {
  return displayName(collections?.find((c) => c.name === name) ?? { name });
}

/** Presentation only: a hidden collection still opens from the Data model, search or its address. */
export const inMenu = (c: Pick<Collection, 'show_in_menu'>): boolean => c.show_in_menu !== false;
