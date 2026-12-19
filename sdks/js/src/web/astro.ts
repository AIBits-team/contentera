import type { Loader } from 'astro/loaders';

/** Supply the complete desired collection. Validate before replacing the cached entries. */
export function contenteraLoader<T extends { id: string }>(list: () => Promise<readonly T[]>): Loader {
  return {
    name: 'contentera',
    async load(context) {
      const { store } = context;
      const entries = new Map<string, Record<string, unknown>>();
      for (const row of await list()) {
        if (!row.id || entries.has(row.id)) throw new Error('Expected a unique Contentera item id');
        const data: Record<string, unknown> = { ...row };
        entries.set(row.id, await context.parseData({ id: row.id, data }));
      }
      store.clear();
      for (const [id, data] of entries) store.set({ id, data, digest: context.generateDigest(data) });
    }
  };
}
