import { api, type Item } from '../api';
import { collection, editableSite, parseSite, type Site } from './site';
export async function loadSite(id: string) {
  const current = await api.getItem(collection, id);
  const draft = await api.draftInfo(collection, id);
  const item = draft ? await api.getItem(collection, id, 'draft') : current;
  const published = current.status === 'published';
  return {
    id,
    name: String(item.name),
    site: parseSite(item.document),
    version: draft?.version ?? 0,
    stamp: current.updated_at,
    published: published ? parseSite(current.document) : null,
    canPublish: await api.canPublish(collection, id)
  };
}
export type Loaded = Awaited<ReturnType<typeof loadSite>>;
export async function checkCurrent(loaded: Loaded) {
  const current = await api.getItem(collection, loaded.id);
  const info = await api.draftInfo(collection, loaded.id);
  if (current.updated_at !== loaded.stamp || (info?.version ?? 0) !== loaded.version)
    throw new Error('Someone else updated this site. Reopen it before continuing.');
}
export async function saveSite(site: Site, name: string, loaded: Loaded | null) {
  const document = editableSite(site);
  let item: Item;
  if (loaded) {
    await checkCurrent(loaded);
    item = await api.updateItem(collection, loaded.id, { document }, loaded.version);
  } else item = await api.createItem(collection, { name, document });
  return loadSite(item.id);
}
export async function snapshots(id: string) {
  const { body } = await api.request(
    'GET',
    '/items/' + collection + '/' + encodeURIComponent(id) + '/revisions',
    {
      query: { limit: '20' }
    }
  );
  const revisions = (body as { data: { id: number; action: string; at: string; data: Item | null }[] }).data;
  return revisions.flatMap((row) => {
    try {
      return [{ id: row.id, action: row.action, at: row.at, site: parseSite(row.data?.document) }];
    } catch {
      return [];
    }
  });
}
