import { beforeEach, describe, expect, it } from 'vitest';
import { createClient, type ContenteraClient } from '../api/client';
import { ApiError, ConfirmationRequiredError, RateLimitedError, SessionExpiredError } from '../api/errors';
import { TokenStore } from '../api/tokens';
import { MOCK_CREDENTIALS, expireAccessTokens, fakeBackendFetch, mockState, resetMockBackend, simulateRemoteChange } from './backend';

const mk = (): ContenteraClient => createClient({ baseUrl: 'http://mock.test', fetch: fakeBackendFetch, tokens: new TokenStore(null) });
let anon: ContenteraClient;
let admin: ContenteraClient;
let editor: ContenteraClient;

beforeEach(async () => {
  resetMockBackend({ latencyMs: 0 });
  anon = mk();
  admin = mk();
  editor = mk();
  await admin.login(MOCK_CREDENTIALS.admin.email, MOCK_CREDENTIALS.admin.password);
  await editor.login(MOCK_CREDENTIALS.editor.email, MOCK_CREDENTIALS.editor.password);
});

const code = async (p: Promise<unknown>) => {
  const e = await p.catch((x: unknown) => x);
  expect(e).toBeInstanceOf(ApiError);
  return `${(e as ApiError).status} ${(e as ApiError).code}`;
};

describe('schema endpoints', () => {
  const fields = [{ name: 'title', type: 'string' as const, unique: true }];

  it('require authentication and app access', async () => {
    expect(await code(anon.getSchema())).toBe('401 unauthenticated');
    const s = await editor.getSchema();
    expect(s.collections.map((c) => c.name)).toEqual(['articles', 'tags', 'authors', 'books']);
    expect(await code(editor.createCollection({ name: 'x', fields }))).toBe('403 forbidden');
    await admin.createUser({ email: 'noapp@example.com', password: 'longenough' });
    const noApp = mk();
    await noApp.login('noapp@example.com', 'longenough');
    expect(await code(noApp.getSchema())).toBe('403 forbidden');
  });

  it('dry run returns a plan and leaves state untouched', async () => {
    const res = await admin.createCollection({ name: 'notes', fields }, { dryRun: true });
    expect(res.dryRun).toBe(true);
    expect(res.plan.map((p) => p.class)).toEqual(['instant', 'instant']);
    expect((await admin.getSchema()).collections.map((c) => c.name)).not.toContain('notes');
  });

  it('applies an instant plan and bumps the version', async () => {
    const res = await admin.createCollection({ name: 'notes', fields });
    expect(res.applied).toBe(true);
    expect(res.version).toBe(2);
    const s = await admin.getSchema();
    expect(s.collections.find((c) => c.name === 'notes')?.fields[0]).toMatchObject({ name: 'title', unique: true });
    expect((await admin.listItems('notes')).total).toBe(0);
  });

  it('requires confirm for rewrite/destructive plans', async () => {
    const err = await admin.createCollection({ name: 'demo_rewrite_x', fields }).catch((e: unknown) => e);
    expect(err).toBeInstanceOf(ConfirmationRequiredError);
    expect((err as ConfirmationRequiredError).plan.some((p) => p.class === 'rewrite')).toBe(true);
    expect((await admin.getSchema()).version).toBe(1);
    const ok = await admin.createCollection({ name: 'demo_destructive_x', fields }, { confirm: true });
    expect(ok.plan.some((p) => p.class === 'destructive')).toBe(true);
  });

  it('previews, confirms and reverses a workflow on populated collections', async () => {
    await admin.createCollection({ name: 'notes', fields });
    await admin.createItem('notes', { title: 'Old' });
    const before = await admin.getSchema();
    const preview = await admin.setWorkflow('notes', 'draft_publish', { dryRun: true });
    expect(preview.plan.some((p) => p.class === 'rewrite')).toBe(true);
    expect(await admin.getSchema()).toEqual(before);
    await expect(admin.setWorkflow('notes', 'draft_publish')).rejects.toBeInstanceOf(ConfirmationRequiredError);
    await admin.setWorkflow('notes', 'draft_publish', { confirm: true });
    expect((await admin.listItems('notes')).data[0].status).toBe('published');
    const draft = await admin.createItem('notes', { title: 'New' });
    expect(draft.status).toBe('draft');
    await admin.setPermissions('public', [{
      collection: 'notes', action: 'read', fields: null, filter: null, presets: null, validation: null
    }]);
    expect((await anon.listItems('notes')).total).toBe(1);
    await expect(anon.getItem('notes', draft.id)).rejects.toMatchObject({ status: 404 });
    await expect(admin.deleteField('notes', 'status', { confirm: true })).rejects.toMatchObject({ status: 422 });
    const disable = await admin.setWorkflow('notes', 'none', { dryRun: true });
    expect(disable.plan.map((step) => step.class)).toEqual(Array(4).fill('destructive'));
    await expect(admin.setWorkflow('notes', 'none')).rejects.toBeInstanceOf(ConfirmationRequiredError);
    await admin.setWorkflow('notes', 'none', { confirm: true });
    expect((await admin.listItems('notes')).data[0]).not.toHaveProperty('status');
  });

  it('reviews pending versions, refuses stale publications and preserves the published item until approval', async () => {
    await admin.createCollection({ name: 'notes', workflow: 'draft_publish', fields });
    const { id } = await admin.createItem('notes', { title: 'Original' });
    expect(await admin.canPublish('notes', id)).toBe(true);
    expect(await editor.canPublish('notes', id)).toBe(false);
    await admin.transitionItem('notes', id, 'publish', 0);
    await admin.updateItem('notes', id, { title: 'First edit' }, 0);
    const first = await admin.draftInfo('notes', id);
    expect(first?.changed_fields).toEqual(['title']);
    await admin.updateItem('notes', id, { title: 'Second edit' }, first!.version);
    await expect(admin.transitionItem('notes', id, 'publish', first!.version)).rejects.toMatchObject({ code: 'version_conflict' });
    expect((await admin.getItem('notes', id)).title).toBe('Original');
    expect((await admin.getItem('notes', id, 'draft')).title).toBe('Second edit');
    const current = await admin.draftInfo('notes', id);
    await admin.transitionItem('notes', id, 'publish', current!.version);
    expect((await admin.getItem('notes', id)).title).toBe('Second edit');
    expect(await admin.draftInfo('notes', id)).toBeNull();
    await admin.scheduleItem('notes', id, { unpublish_at: '2099-01-01T00:00:00Z' });
    await admin.transitionItem('notes', id, 'archive');
    expect((await admin.getItem('notes', id)).status).toBe('archived');
    expect((await admin.itemRevisions('notes', id)).map((r) => r.action)).toContain('item.schedule');
  });

  it('validates names and rejects duplicates', async () => {
    expect(await code(admin.createCollection({ name: 'Bad', fields }))).toBe('422 validation_error');
    expect(await code(admin.createCollection({ name: 'articles', fields }))).toBe('409 conflict');
  });

  it('deleting a collection needs confirmation', async () => {
    // `authors` and `tags` are targets of the relations of `books` (ADR-019); `articles` is not.
    expect(await admin.deleteCollection('articles').catch((e: unknown) => e)).toBeInstanceOf(ConfirmationRequiredError);
    const res = await admin.deleteCollection('articles', { confirm: true });
    expect(res.plan[0].class).toBe('destructive');
    expect((await admin.getSchema()).collections.map((c) => c.name)).toEqual(['tags', 'authors', 'books']);
  });

  it('adds fields: nullable instantly, NOT NULL without default is a rewrite', async () => {
    const instant = await admin.addField('articles', { name: 'sub', type: 'string', nullable: true });
    expect(instant.plan[0].class).toBe('instant');
    const err = await admin.addField('articles', { name: 'must', type: 'integer', nullable: false }).catch((e: unknown) => e);
    expect(err).toBeInstanceOf(ConfirmationRequiredError);
    expect(await code(admin.addField('articles', { name: 'must', type: 'integer', nullable: false }, { confirm: true }))).toBe('409 migration_failed');
  });

  it('patches and drops fields', async () => {
    const r = await admin.updateField('tags', 'color', { name: 'colour' });
    expect(r.plan[0].op).toBe('rename_column');
    const items = await admin.listItems('tags', { fields: ['colour'] });
    expect(items.data[0]).toHaveProperty('colour');
    const noop = await admin.updateField('tags', 'colour', {});
    expect(noop.applied).toBe(false);
    expect(await admin.deleteField('tags', 'colour').catch((e: unknown) => e)).toBeInstanceOf(ConfirmationRequiredError);
    await admin.deleteField('tags', 'colour', { confirm: true });
    expect((await admin.getSchema()).collections.find((c) => c.name === 'tags')?.fields.map((f) => f.name)).toEqual(['name']);
  });

  it('simulateRemoteChange bumps the version', async () => {
    simulateRemoteChange();
    expect((await admin.getSchema()).version).toBe(2);
  });
});

describe('authentication', () => {
  it('login returns the current user', async () => {
    const c = mk();
    const user = await c.login(MOCK_CREDENTIALS.admin.email, MOCK_CREDENTIALS.admin.password);
    expect(user).toMatchObject({ email: 'admin@example.com', admin: true, app_access: true, role: { name: 'Administrator' } });
  });

  it('wrong password and unknown user are indistinguishable', async () => {
    expect(await code(mk().login('admin@example.com', 'nope'))).toBe('401 invalid_credentials');
    expect(await code(mk().login('nobody@example.com', 'nope'))).toBe('401 invalid_credentials');
  });

  it('throttles repeated failures with 429 and Retry-After', async () => {
    resetMockBackend({ latencyMs: 0, maxLoginFailures: 3, lockoutMs: 10_000 });
    const c = mk();
    for (let i = 0; i < 3; i++) await c.login('admin@example.com', 'bad').catch(() => undefined);
    const e = (await c.login('admin@example.com', MOCK_CREDENTIALS.admin.password).catch((x: unknown) => x)) as RateLimitedError;
    expect(e).toBeInstanceOf(RateLimitedError);
    expect(e.retryAfter).toBeGreaterThan(0);
    expect(e.retryAfter).toBeLessThanOrEqual(10);
  });

  it('refreshes transparently after the access token expires', async () => {
    expireAccessTokens();
    const user = await admin.me();
    expect(user.email).toBe('admin@example.com');
    expect(admin.tokens.access).not.toBeNull();
  });

  it('refresh tokens are single use: reusing one revokes the session', async () => {
    const old = admin.tokens.refresh as string;
    expireAccessTokens();
    await admin.me(); // rotates the refresh token
    const thief = createClient({
      baseUrl: 'http://mock.test',
      fetch: fakeBackendFetch,
      tokens: new TokenStore({ getItem: () => old, setItem: () => undefined, removeItem: () => undefined })
    });
    expect(await thief.restore()).toBeNull();
    // the honest session is gone too
    expireAccessTokens();
    await expect(admin.me()).rejects.toBeInstanceOf(SessionExpiredError);
  });

  it('logout revokes the session', async () => {
    const refresh = admin.tokens.refresh as string;
    await admin.logout();
    const again = createClient({
      baseUrl: 'http://mock.test',
      fetch: fakeBackendFetch,
      tokens: new TokenStore({ getItem: () => refresh, setItem: () => undefined, removeItem: () => undefined })
    });
    expect(await again.restore()).toBeNull();
  });

  it('suspending a user ends their sessions on refresh', async () => {
    const users = await admin.listUsers();
    const ed = users.find((u) => u.email === 'editor@example.com')!;
    await admin.updateUser(ed.id, { status: 'suspended' });
    expireAccessTokens();
    await expect(editor.me()).rejects.toBeInstanceOf(SessionExpiredError);
    expect(await code(mk().login('editor@example.com', MOCK_CREDENTIALS.editor.password))).toBe('401 invalid_credentials');
  });

  it('a bad bearer header is 401, never anonymous', async () => {
    const res = await fakeBackendFetch('http://mock.test/items/articles', { headers: { Authorization: 'Bearer garbage' } });
    expect(res.status).toBe(401);
    expect((await res.json()).error.code).toBe('token_invalid');
  });
});

describe('items and permissions', () => {
  it('admin lists, sorts, pages and counts', async () => {
    const r = await admin.listItems('articles', { sort: ['-views', 'title'], limit: 5, offset: 5, fields: ['id', 'title', 'views'] });
    expect(r.total).toBe(57);
    expect(r.data).toHaveLength(5);
    expect(Object.keys(r.data[0]).sort()).toEqual(['id', 'title', 'views']);
    const views = r.data.map((x) => x.views as number);
    expect([...views].sort((a, b) => b - a)).toEqual(views);
  });

  it('filters with the full language', async () => {
    const count = async (filter: Record<string, unknown>) => (await admin.listItems('articles', { filter, limit: 0 })).total;
    expect(await count({ featured: { _eq: true } })).toBe(5);
    expect(await count({ published_at: { _null: true } })).toBe(14);
    expect(await count({ _not: { published_at: { _null: true } } })).toBe(43);
    expect(await count({ _or: [{ featured: true }, { views: { _gte: 900 } }] })).toBeGreaterThan(5);
    expect(await count({ title: { _istarts_with: 'RUST' } })).toBeGreaterThan(0);
    expect(await count({ title: { _starts_with: 'RUST' } })).toBe(0);
    expect(await count({ views: { _between: [0, 99] } })).toBeGreaterThan(0);
    expect(await count({ body: { _empty: true } })).toBe(19);
    expect(await count({ meta: { _contains: { tags: ['rust'] } } })).toBeGreaterThan(0);
    expect(await count({ _and: [{ views: { _in: [37, 74] } }, { title: { _contains: 'notes' } }] })).toBe(2);
  });

  it('rejects bad filters with the contract codes', async () => {
    expect(await code(admin.listItems('articles', { filter: { views: { _regex: 'x' } } }))).toBe('400 invalid_operator');
    expect(await code(admin.listItems('articles', { filter: { views: { _contains: 'x' } } }))).toBe('400 invalid_operator');
    expect(await code(admin.listItems('articles', { filter: { nope: { _eq: 1 } } }))).toBe('422 unknown_field');
    expect(await code(admin.listItems('articles', { filter: { views: { _between: [1] } } }))).toBe('400 invalid_filter');
    let deep: Record<string, unknown> = { views: 1 };
    for (let i = 0; i < 16; i++) deep = { _not: deep };
    expect(await code(admin.listItems('articles', { filter: deep }))).toBe('400 filter_too_deep');
    expect(await code(admin.listItems('articles', { limit: 5000 }))).toBe('400 limit_exceeded');
  });

  it('unknown query parameters and collections', async () => {
    const res = await fakeBackendFetch('http://mock.test/items/articles?bogus=1', { headers: { Authorization: `Bearer ${admin.tokens.access}` } });
    expect(res.status).toBe(400);
    expect(await code(admin.listItems('ghosts'))).toBe('404 unknown_collection');
  });

  it('anonymous callers get the Public role: published rows, allowed fields only', async () => {
    const r = await anon.listItems('articles', { limit: 1000 });
    expect(r.total).toBe(43);
    expect(Object.keys(r.data[0]).sort()).toEqual(['body', 'created_at', 'id', 'published_at', 'slug', 'title', 'updated_at']);
    expect(await code(anon.listItems('articles', { fields: ['views'] }))).toBe('403 field_not_allowed');
    expect(await code(anon.listItems('articles', { filter: { views: { _gt: 1 } } }))).toBe('403 field_not_allowed');
    expect(await code(anon.listItems('tags'))).toBe('401 unauthenticated');
    expect(await code(anon.createItem('articles', { title: 'x' }))).toBe('401 unauthenticated');
  });

  it('editors: row scope on update, presets on create, no delete', async () => {
    const mine = await editor.listItems('articles', { filter: { owner: { _eq: '$CURRENT_USER' } }, limit: 1 });
    const theirs = await editor.listItems('articles', { filter: { owner: { _neq: '$CURRENT_USER' } }, limit: 1 });
    const mineId = mine.data[0].id;
    const theirId = theirs.data[0].id;
    await expect(editor.updateItem('articles', mineId, { title: 'Edited' })).resolves.toMatchObject({ title: 'Edited' });
    expect(await code(editor.updateItem('articles', theirId, { title: 'Nope' }))).toBe('404 not_found');
    expect(await code(editor.updateItem('articles', mineId, { slug: 'new-slug' }))).toBe('403 field_not_allowed');
    expect(await code(editor.deleteItem('articles', mineId))).toBe('403 forbidden');

    const created = await editor.createItem('articles', { title: 'New', slug: 'brand-new' });
    const users = await admin.listUsers();
    expect(created.owner).toBe(users.find((u) => u.email === 'editor@example.com')!.id); // forced by the preset
    expect(await code(editor.createItem('articles', { title: 'x', slug: 'y', owner: users[0].id }))).toBe('403 field_not_allowed');
  });

  it('maps write errors to fields', async () => {
    expect(await code(admin.createItem('articles', { slug: 's' }))).toBe('422 missing_field');
    expect(await code(admin.createItem('articles', { title: 't', slug: 's', bogus: 1 }))).toBe('422 unknown_field');
    expect(await code(admin.createItem('articles', { id: 'x', title: 't', slug: 's' }))).toBe('400 invalid_value');
    const e = (await admin.createItem('articles', { title: 't', slug: 's2', views: 'abc' }).catch((x: unknown) => x)) as ApiError;
    expect(e.code).toBe('invalid_value');
    expect(e.details).toEqual({ field: 'views' });
    const dup = (await admin.createItem('articles', { title: 't', slug: 'postgres-notes-1' }).catch((x: unknown) => x)) as ApiError;
    expect(dup.status).toBe(409);
    expect(dup.details).toEqual({ constraint: 'c_articles_slug_key' });
  });

  it('applies defaults and returns system columns', async () => {
    const item = await admin.createItem('articles', { title: 'D', slug: 'defaults' });
    expect(item).toMatchObject({ views: 0, featured: false, body: null });
    expect(item.id).toMatch(/^[0-9a-f-]{36}$/);
    const fetched = await admin.getItem('articles', item.id);
    expect(fetched.title).toBe('D');
  });

  it('bulk create is all or nothing', async () => {
    const before = (await admin.listItems('tags', { limit: 0 })).total;
    const res = await fetchJson('POST', '/items/tags', [{ name: 'a1' }, { name: 'news' }], admin);
    expect(res.status).toBe(409);
    expect((await admin.listItems('tags', { limit: 0 })).total).toBe(before);
    const ok = await fetchJson('POST', '/items/tags', [{ name: 'a1' }, { name: 'a2' }], admin);
    expect(ok.status).toBe(201);
    expect((await ok.json()).data).toHaveLength(2);
  });

  it('bulk delete by keys', async () => {
    const tags = await admin.listItems('tags');
    await admin.deleteItems('tags', tags.data.slice(0, 2).map((t) => t.id));
    expect((await admin.listItems('tags', { limit: 0 })).total).toBe(3);
  });

  it('bulk update by filter refuses an empty filter', async () => {
    const res = await fetchJson('PATCH', '/items/tags', { filter: {}, data: { color: 'x' } }, admin);
    expect(res.status).toBe(400);
    expect((await res.json()).error.code).toBe('invalid_operation');
  });

  it('validation rules reject writes', async () => {
    const roles = await admin.listRoles();
    const editorRole = roles.find((r) => r.name === 'Editor')!;
    const perms = await admin.getPermissions(editorRole.id);
    await admin.setPermissions(
      editorRole.id,
      perms.map((p) => (p.action === 'create' ? { ...p, validation: { views: { _lt: 10 } } } : p))
    );
    expect(await code(editor.createItem('articles', { title: 't', slug: 'v1', views: 50 }))).toBe('400 validation_failed');
    await expect(editor.createItem('articles', { title: 't', slug: 'v2', views: 5 })).resolves.toBeTruthy();
  });

  it('a role without read permission reads back only system columns after create', async () => {
    const roles = await admin.listRoles();
    const editorRole = roles.find((r) => r.name === 'Editor')!;
    const perms = await admin.getPermissions(editorRole.id);
    await admin.setPermissions(editorRole.id, perms.filter((p) => !(p.collection === 'articles' && p.action === 'read')));
    const created = await editor.createItem('articles', { title: 't', slug: 'sys' });
    expect(Object.keys(created).sort()).toEqual(['created_at', 'id', 'updated_at']);
  });

  it('API tokens authenticate as their user', async () => {
    const t = await admin.createToken({ name: 'ci' });
    expect(t.token).toMatch(/^contentera_pat_/);
    const res = await fakeBackendFetch('http://mock.test/users/me', { headers: { Authorization: `Bearer ${t.token}` } });
    expect((await res.json()).data.email).toBe('admin@example.com');
    await admin.revokeToken(t.id);
    const after = await fakeBackendFetch('http://mock.test/users/me', { headers: { Authorization: `Bearer ${t.token}` } });
    expect(after.status).toBe(401);
  });
});

describe('administration', () => {
  it('is admin only', async () => {
    expect(await code(editor.listRoles())).toBe('403 forbidden');
    expect(await code(anon.listUsers())).toBe('401 unauthenticated');
    expect(await code(editor.listTokens())).toBe('403 forbidden');
  });

  it('roles: create, conflict, patch, delete, public pseudo role', async () => {
    const role = await admin.createRole({ name: 'Proofreader', description: 'x' });
    expect(role).toMatchObject({ name: 'Proofreader', admin_access: false, app_access: false, is_system: false, approve_change_sets: 'none' });
    expect(await code(admin.createRole({ name: 'proofreader' }))).toBe('409 role_exists');
    expect((await admin.updateRole(role.id, { app_access: true })).app_access).toBe(true);
    expect((await admin.getRole('public')).id).toBe('public');
    expect(await code(admin.updateRole('public', { name: 'x' }))).toBe('400 invalid_operation');
    expect((await admin.listRoles()).map((r) => r.name)).toEqual(['Administrator', 'Editor', 'Proofreader', 'Reviewer']);
    await admin.deleteRole(role.id);
    expect(await code(admin.deleteRole(mockState().roles[0].id))).toBe('409 role_in_use'); // built-in
    expect(await code(admin.deleteRole(mockState().roles[1].id))).toBe('409 role_in_use'); // has users
  });

  it('permissions: get/put round trip, duplicates and bad filters', async () => {
    const pub = await admin.getPermissions('public');
    expect(pub).toHaveLength(1);
    expect(await admin.setPermissions('public', pub)).toEqual(pub);
    expect(await code(admin.setPermissions('public', [...pub, ...pub]))).toBe('409 duplicate_permission');
    expect(await code(admin.setPermissions('public', [{ ...pub[0], filter: { x: { _nope: 1 } } }]))).toBe('422 validation_error');
    expect(await code(admin.setPermissions('public', [{ ...pub[0], action: 'burn' as never }]))).toBe('422 validation_error');
    await admin.setPermissions('public', []);
    expect(await code(anon.listItems('articles'))).toBe('401 unauthenticated');
  });

  it('permission changes apply immediately', async () => {
    await admin.setPermissions('public', [{ collection: 'tags', action: 'read', fields: ['name'], filter: null, validation: null, presets: null }]);
    const r = await anon.listItems('tags');
    expect(Object.keys(r.data[0]).sort()).toEqual(['created_at', 'id', 'name', 'updated_at']);
  });

  it('users: invited without password, conflicts, weak passwords, role change, suspend', async () => {
    const roles = await admin.listRoles();
    const invited = await admin.createUser({ email: 'new@example.com', role_id: roles[1].id });
    expect(invited.status).toBe('invited');
    expect(invited).not.toHaveProperty('password');
    expect(await code(mk().login('new@example.com', 'whatever1'))).toBe('401 invalid_credentials');
    expect(await code(admin.createUser({ email: 'NEW@example.com' }))).toBe('409 user_exists');
    expect(await code(admin.createUser({ email: 'x@example.com', password: 'short' }))).toBe('422 weak_password');
    const changed = await admin.updateUser(invited.id, { role_id: roles[0].id, status: 'suspended' });
    expect(changed).toMatchObject({ role_id: roles[0].id, status: 'suspended' });
    const list = await admin.listUsers({ limit: 2 });
    expect(list.map((u) => u.email)).toEqual(['admin@example.com', 'editor@example.com']);
  });

  it('tokens: secret only on create, revoked ones stay listed', async () => {
    const t = await admin.createToken({ name: 'ci', expires_at: new Date(Date.now() + 86_400_000).toISOString() });
    const list = await admin.listTokens();
    expect(list).toHaveLength(1);
    expect(list[0]).not.toHaveProperty('token');
    expect(list[0].prefix).toBe(t.token.slice('contentera_pat_'.length, 'contentera_pat_'.length + 8));
    await admin.revokeToken(t.id);
    await admin.revokeToken(t.id); // idempotent
    expect((await admin.listTokens())[0].revoked_at).not.toBeNull();
    expect(await code(admin.createToken({ name: 'x', expires_at: '2001-01-01T00:00:00Z' }))).toBe('422 validation_error');
  });
});

describe('agents', () => {
  it('are admin only', async () => {
    expect(await code(editor.listAgents())).toBe('403 forbidden');
    expect(await code(anon.listAgents())).toBe('401 unauthenticated');
  });

  it('crud, pause/resume, tokens that act for the owner and stop when revoked or paused', async () => {
    const roles = await admin.listRoles();
    const editorRole = roles.find((r) => r.name === 'Editor')!;
    const owner = (await admin.listUsers()).find((u) => u.email === 'editor@example.com')!;
    const a = await admin.createAgent({ name: 'Writer', owner_user_id: owner.id, cap_role_id: editorRole.id });
    expect(a).toMatchObject({ name: 'Writer', status: 'active', autonomy_level: 'draft', cap_role_id: editorRole.id });
    expect(await code(admin.createAgent({ name: 'x', autonomy_level: 'god' as never }))).toBe('422 validation_error');
    expect(await code(admin.createAgent({ name: 'x', cap_role_id: 'nope' }))).toBe('404 not_found');
    const u = await admin.updateAgent(a.id, { autonomy_level: 'edit', cap_role_id: null, max_runs_per_day: 3 });
    expect(u).toMatchObject({ autonomy_level: 'edit', cap_role_id: null, max_runs_per_day: 3 });
    expect((await admin.listAgents()).map((x) => x.name)).toEqual(['Writer']);

    const t = await admin.createAgentToken(a.id, { name: 'run' });
    expect(t.token).toMatch(/^contentera_agt_/);
    expect(Date.parse(t.expires_at!) - Date.now()).toBeGreaterThan(23 * 3_600_000);
    const listed = await admin.listAgentTokens(a.id);
    expect(listed).toHaveLength(1);
    expect(listed[0]).not.toHaveProperty('token');
    const me = () => fakeBackendFetch('http://mock.test/users/me', { headers: { Authorization: `Bearer ${t.token}` } });
    expect((await (await me()).json()).data.email).toBe('editor@example.com');

    expect((await admin.pauseAgent(a.id)).status).toBe('paused');
    expect((await me()).status).toBe(403);
    expect((await admin.resumeAgent(a.id)).status).toBe('active');
    expect((await me()).status).toBe(200);

    await admin.revokeAgentToken(a.id, t.id);
    await admin.revokeAgentToken(a.id, t.id); // idempotent
    expect((await me()).status).toBe(401);
    expect(await code(admin.createAgentToken(a.id, { name: 'x', expires_at: '2001-01-01T00:00:00Z' }))).toBe('422 invalid_input');

    await admin.deleteAgent(a.id);
    expect(await code(admin.listAgentTokens(a.id))).toBe('404 not_found');
  });

  it('an admin-owned agent is admin only with an admin cap role', async () => {
    const roles = await admin.listRoles();
    const adminRole = roles.find((r) => r.admin_access)!;
    const plain = await admin.createAgent({ name: 'plain' });
    const root = await admin.createAgent({ name: 'root', cap_role_id: adminRole.id });
    const roleList = async (agentId: string) => {
      const t = await admin.createAgentToken(agentId, { name: 'x' });
      return (await fakeBackendFetch('http://mock.test/roles', { headers: { Authorization: `Bearer ${t.token}` } })).status;
    };
    expect(await roleList(plain.id)).toBe(403);
    expect(await roleList(root.id)).toBe(200);
  });
});

describe('relations (ADR-019)', () => {
  const bookRows = async () => (await admin.listItems('books')).data;
  const authorRows = async () => (await admin.listItems('authors')).data;
  const tagIds = async () => (await admin.listItems('tags')).data.map((t) => t.id);

  it('exposes relations in the schema and their values on items', async () => {
    const schema = await admin.getSchema();
    const books = schema.collections.find((c) => c.name === 'books')!;
    expect(books.relations?.map((r) => [r.name, r.kind, r.target])).toEqual([
      ['author', 'many_to_one', 'authors'],
      ['tags', 'many_to_many', 'tags']
    ]);
    const rows = await bookRows();
    expect(rows).toHaveLength(4);
    expect(rows[0].author_id).toBe((await authorRows())[0].id);
    expect(Array.isArray(rows[0].tags)).toBe(true);
    expect(rows[2].tags).toEqual([]);
    expect(rows[3].author_id).toBeNull();
  });

  it('writes a many-to-one key and replaces a many-to-many list', async () => {
    const [first] = await bookRows();
    const [, second] = await authorRows();
    const tags = await tagIds();
    const saved = await admin.updateItem('books', first.id, { author_id: second.id, tags: [tags[2], tags[0]] });
    expect(saved.author_id).toBe(second.id);
    expect(saved.tags).toEqual([tags[2], tags[0]]);
    const cleared = await admin.updateItem('books', first.id, { tags: [] });
    expect(cleared.tags).toEqual([]);
    expect(cleared.author_id).toBe(second.id);
    const unlinked = await admin.updateItem('books', first.id, { author_id: null });
    expect(unlinked.author_id).toBeNull();
  });

  it('refuses references that name no item, duplicates and values of the wrong shape', async () => {
    const [first] = await bookRows();
    const tags = await tagIds();
    const missing = '00000000-0000-4000-8000-0000000000ff';
    expect(await code(admin.updateItem('books', first.id, { author_id: missing }))).toBe('400 invalid_reference');
    expect(await code(admin.updateItem('books', first.id, { tags: [missing] }))).toBe('400 invalid_reference');
    expect(await code(admin.updateItem('books', first.id, { tags: [tags[0], tags[0]] }))).toBe('400 invalid_value');
    expect(await code(admin.updateItem('books', first.id, { tags: null }))).toBe('400 invalid_value');
    expect(await code(admin.updateItem('books', first.id, { tags: 'x' }))).toBe('400 invalid_value');
    const err = await admin.updateItem('books', first.id, { author_id: missing }).catch((e: unknown) => e);
    expect((err as ApiError).details).toMatchObject({ field: 'author_id', relation: 'author', target: 'authors' });
  });

  it('creates an item with relation values and applies the role allow-list', async () => {
    const [author] = await authorRows();
    const tags = await tagIds();
    const created = await admin.createItem('books', { title: 'New book', author_id: author.id, tags: [tags[1]] });
    expect(created.author_id).toBe(author.id);
    expect(created.tags).toEqual([tags[1]]);
    const bare = await admin.createItem('books', { title: 'Bare book' });
    expect(bare.author_id).toBeNull();
    expect(bare.tags).toEqual([]);
    expect(await code(editor.updateItem('books', created.id, { unknown: 1 }))).toBe('422 unknown_field');
  });
});

describe('relation schema endpoints (ADR-019)', () => {
  const schemaOf = async (name: string) => (await admin.getSchema()).collections.find((c) => c.name === name)!;
  const text = [{ name: 'body', type: 'text' as const }];

  it('creates a collection with relations: key field, junction, instant plan', async () => {
    const res = await admin.createCollection({
      name: 'reviews',
      fields: text,
      relations: [
        { name: 'book', kind: 'many_to_one', target: 'books', on_delete: 'cascade', inverse: 'reviews' },
        { name: 'tags', kind: 'many_to_many', target: 'tags' }
      ]
    });
    expect(res.plan.map((p) => p.op)).toEqual(['create_table', 'add_foreign_key', 'add_index', 'create_junction_table']);
    expect(res.plan.every((p) => p.class === 'instant')).toBe(true);
    const reviews = await schemaOf('reviews');
    expect(reviews.fields.map((f) => f.name)).toEqual(['body', 'book_id']);
    expect(reviews.fields.find((f) => f.name === 'book_id')).toMatchObject({ type: 'uuid', nullable: true });
    expect(reviews.relations?.map((r) => [r.name, r.kind, r.on_delete, r.junction])).toEqual([
      ['book', 'many_to_one', 'cascade', undefined],
      ['tags', 'many_to_many', 'cascade', 'j_reviews__tags']
    ]);
  });

  it('refuses relations that break the ADR rules', async () => {
    const bad = (relations: unknown[]) =>
      code(admin.createCollection({ name: 'reviews', fields: text, relations: relations as never }));
    expect(await bad([{ name: 'body', kind: 'many_to_one', target: 'books' }])).toBe('422 validation_error');
    expect(await bad([{ name: 'a', kind: 'one_to_many', target: 'books' }])).toBe('422 validation_error');
    expect(await bad([{ name: 'a', kind: 'many_to_one', target: 'nope' }])).toBe('422 validation_error');
    expect(await bad([{ name: 'a', kind: 'many_to_many', target: 'books', required: true }])).toBe('422 validation_error');
    expect(await bad([{ name: 'a', kind: 'many_to_many', target: 'books', on_delete: 'set_null' }])).toBe('422 validation_error');
    const required = { name: 'a', kind: 'many_to_one', target: 'books', required: true, on_delete: 'set_null' };
    expect(await bad([required])).toBe('422 validation_error');
    const twice = [
      { name: 'a', kind: 'many_to_one', target: 'books' },
      { name: 'a', kind: 'many_to_one', target: 'tags' }
    ];
    expect(await bad(twice)).toBe('422 validation_error');
    expect(await bad([{ name: 'a', kind: 'many_to_one', target: 'books', inverse: 'title' }])).toBe('422 validation_error');
    expect((await admin.getSchema()).collections.map((c) => c.name)).not.toContain('reviews');
  });

  it('adds a relation to an existing collection, adopting a uuid key field as a rewrite', async () => {
    await admin.createCollection({
      name: 'reviews',
      fields: [...text, { name: 'book_id', type: 'uuid' as const, nullable: true }]
    });
    const dry = await admin.addRelation('reviews', { name: 'book', kind: 'many_to_one', target: 'books' }, { dryRun: true });
    expect(dry.plan.map((p) => [p.op, p.class])).toEqual([
      ['add_foreign_key', 'rewrite'],
      ['add_index', 'rewrite']
    ]);
    expect((await schemaOf('reviews')).relations).toBeUndefined();
    await admin.addRelation('reviews', { name: 'book', kind: 'many_to_one', target: 'books' }, { confirm: true });
    const reviews = await schemaOf('reviews');
    expect(reviews.relations?.map((r) => [r.name, r.kind, r.target, r.on_delete])).toEqual([
      ['book', 'many_to_one', 'books', 'restrict']
    ]);
    expect(reviews.fields.filter((f) => f.name === 'book_id')).toHaveLength(1);
    const again = admin.addRelation('reviews', { name: 'book', kind: 'many_to_one', target: 'books' });
    expect(await code(again)).toBe('409 conflict');
  });

  it('adds an optional many-to-one instantly and a required one as a rewrite', async () => {
    await admin.createCollection({ name: 'reviews', fields: text });
    const optional = await admin.addRelation('reviews', { name: 'book', kind: 'many_to_one', target: 'books' });
    expect(optional.plan.map((p) => p.op)).toEqual(['add_column', 'add_foreign_key', 'add_index']);
    expect(optional.plan.every((p) => p.class === 'instant')).toBe(true);
    const required = { name: 'editor', kind: 'many_to_one' as const, target: 'authors', required: true };
    const dry = await admin.addRelation('reviews', required, { dryRun: true });
    expect(dry.plan.map((p) => [p.op, p.class])).toEqual([
      ['add_column', 'rewrite'],
      ['add_foreign_key', 'instant'],
      ['add_index', 'instant']
    ]);
    expect(await code(admin.addRelation('reviews', required))).toBe('409 confirmation_required');
  });

  it('updates the delete rule and the inverse, then drops both kinds', async () => {
    const patched = await admin.updateRelation('books', 'author', { on_delete: 'cascade', inverse: 'written' });
    expect(patched.plan.map((p) => p.op)).toEqual(['alter_foreign_key', 'set_relation_meta']);
    expect((await schemaOf('books')).relations?.find((r) => r.name === 'author')).toMatchObject({
      on_delete: 'cascade',
      inverse: 'written'
    });
    expect(await code(admin.updateRelation('books', 'author', {}))).toBe('422 validation_error');
    expect(await code(admin.updateRelation('books', 'nope', { on_delete: 'cascade' }))).toBe('404 not_found');
    const cleared = await admin.updateRelation('books', 'author', { inverse: null });
    expect(cleared.plan.map((p) => p.op)).toEqual(['set_relation_meta']);
    expect((await schemaOf('books')).relations?.find((r) => r.name === 'author')?.inverse).toBeUndefined();

    // a many-to-one keeps its column and its data
    const dropKey = await admin.deleteRelation('books', 'author');
    expect(dropKey.plan.map((p) => [p.op, p.class])).toEqual([
      ['drop_foreign_key', 'instant'],
      ['drop_index', 'instant']
    ]);
    const afterKey = await schemaOf('books');
    expect(afterKey.relations?.map((r) => r.name)).toEqual(['tags']);
    expect(afterKey.fields.some((f) => f.name === 'author_id')).toBe(true);
    expect((await admin.listItems('books')).data[0].author_id).toBeTruthy();

    // a many-to-many is destructive and takes its links with it
    expect(await code(admin.deleteRelation('books', 'tags'))).toBe('409 confirmation_required');
    const dropList = await admin.deleteRelation('books', 'tags', { confirm: true });
    expect(dropList.plan.map((p) => [p.op, p.class])).toEqual([['drop_junction_table', 'destructive']]);
    expect((await schemaOf('books')).relations).toEqual([]);
    expect((await admin.listItems('books')).data[0].tags).toBeUndefined();
  });

  it('keeps the key field of a relation managed', async () => {
    expect(await code(admin.deleteField('books', 'author_id'))).toBe('422 validation_error');
    expect(await code(admin.updateField('books', 'author_id', { nullable: false }))).toBe('422 validation_error');
    expect(await code(admin.updateField('books', 'author_id', { type: 'string' }))).toBe('422 validation_error');
    expect((await admin.updateField('books', 'author_id', { description: 'Who wrote it' })).plan.map((p) => p.op)).toEqual(['set_annotations']);
  });

  it('refuses to drop a targeted collection and to reuse a relation or inverse name', async () => {
    await admin.createCollection({
      name: 'reviews',
      fields: text,
      relations: [{ name: 'book', kind: 'many_to_one', target: 'books', inverse: 'reviews' }]
    });
    expect(await code(admin.deleteCollection('books'))).toBe('409 conflict');
    expect(await code(admin.addField('books', { name: 'reviews', type: 'string' }))).toBe('409 conflict');
    expect(await code(admin.addField('reviews', { name: 'book', type: 'string' }))).toBe('422 validation_error');
    expect(await code(admin.updateField('reviews', 'body', { name: 'book' }))).toBe('422 validation_error');
  });
});
describe('flex and hybrid schema endpoints (ADR-008, ADR-023)', () => {
  const schemaOf = async (name: string) => (await admin.getSchema()).collections.find((c) => c.name === name)!;
  const title = { name: 'title', type: 'string' as const };
  const extra = { name: 'extra', type: 'text' as const, storage: 'flex' as const };

  it('creates a hybrid collection: a table of the typed fields plus the flex settings', async () => {
    const res = await admin.createCollection({
      name: 'events',
      mode: 'hybrid',
      infer_attributes: true,
      max_attributes: 20,
      fields: [title, extra]
    });
    expect(res.plan.map((p) => [p.op, p.class])).toEqual([
      ['create_table', 'instant'],
      ['set_flex_options', 'instant']
    ]);
    expect(res.plan[0].sql).toContain('"title"');
    expect(res.plan[0].sql).not.toContain('"extra"');
    const events = await schemaOf('events');
    expect(events).toMatchObject({ mode: 'hybrid', infer_attributes: true, max_attributes: 20 });
    expect(events.fields.find((f) => f.name === 'extra')?.storage).toBe('flex');
    expect(events.fields.find((f) => f.name === 'title')?.storage).toBeUndefined();
  });

  it('creates a flex collection with registry-only operations and the default settings', async () => {
    const res = await admin.createCollection({ name: 'logs', mode: 'flex', fields: [title] });
    expect(res.plan.every((p) => p.class === 'instant')).toBe(true);
    expect(res.plan[0].sql).toBe('');
    expect(res.plan[0].description).toMatch(/^flex, no DDL/);
    expect(await schemaOf('logs')).toMatchObject({ mode: 'flex', infer_attributes: false, max_attributes: 256 });
  });

  it('refuses the flex settings, the storage and the relations where they do not exist', async () => {
    const bad = (input: Parameters<typeof admin.createCollection>[0]) => code(admin.createCollection(input));
    expect(await bad({ name: 'a', fields: [title], infer_attributes: true })).toBe('422 validation_error');
    expect(await bad({ name: 'a', fields: [title], max_attributes: 10 })).toBe('422 validation_error');
    expect(await bad({ name: 'a', fields: [extra] })).toBe('422 validation_error');
    expect(await bad({ name: 'a', mode: 'flex', fields: [extra] })).toBe('422 validation_error');
    expect(await bad({ name: 'a', mode: 'flex', fields: [title], max_attributes: 0 })).toBe('422 validation_error');
    expect(await bad({ name: 'a', mode: 'nope' as never, fields: [title] })).toBe('422 validation_error');
    const storage = [{ name: 'x', type: 'string' as const, storage: 'nope' as never }];
    expect(await bad({ name: 'a', mode: 'hybrid', fields: storage })).toBe('422 validation_error');
    const relation = [{ name: 'book', kind: 'many_to_one' as const, target: 'books' }];
    expect(await bad({ name: 'a', mode: 'hybrid', fields: [title], relations: relation })).toBe('422 validation_error');
    expect((await admin.getSchema()).collections.map((c) => c.name)).not.toContain('a');
  });

  it('keeps the managed workflow fields of a hybrid collection in the table', async () => {
    await admin.createCollection({ name: 'events', mode: 'hybrid', workflow: 'draft_publish', fields: [title, extra] });
    const managed = (await schemaOf('events')).fields.filter((f) =>
      ['status', 'published_at', 'publish_at', 'unpublish_at'].includes(f.name)
    );
    expect(managed).toHaveLength(4);
    expect(managed.every((f) => f.storage === undefined)).toBe(true);
  });

  it('adds a flex field without DDL and bounds the flex part by max_attributes', async () => {
    await admin.createCollection({ name: 'events', mode: 'hybrid', max_attributes: 2, fields: [title, extra] });
    const flex = await admin.addField('events', { name: 'more', type: 'text', storage: 'flex' });
    expect(flex.plan.map((p) => [p.op, p.class, p.sql])).toEqual([['add_column', 'instant', '']]);
    expect(flex.plan[0].description).toMatch(/^flex, no DDL/);
    const third = admin.addField('events', { name: 'third', type: 'text', storage: 'flex' });
    expect(await code(third)).toBe('422 validation_error');
    const typed = await admin.addField('events', { name: 'note', type: 'text' });
    expect(typed.plan.map((p) => [p.op, p.sql !== ''])).toEqual([['add_column', true]]);
  });

  it('changes the flex settings instantly and refuses them on a typed collection', async () => {
    await admin.createCollection({ name: 'events', mode: 'flex', fields: [title] });
    const res = await admin.updateCollection('events', { infer_attributes: true, max_attributes: 40 });
    expect(res.plan.map((p) => [p.op, p.class])).toEqual([['set_flex_options', 'instant']]);
    expect(await schemaOf('events')).toMatchObject({ infer_attributes: true, max_attributes: 40 });
    expect((await admin.updateCollection('events', { max_attributes: 40 })).plan).toEqual([]);
    expect(await code(admin.updateCollection('articles', { max_attributes: 10 }))).toBe('422 validation_error');
    expect(await code(admin.updateCollection('events', {}))).toBe('422 validation_error');
    expect(await code(admin.updateCollection('events', { max_attributes: 1001 }))).toBe('422 validation_error');
  });

  it('promotes a flex collection to typed as a rewrite, and refuses every other mode change', async () => {
    await admin.createCollection({ name: 'logs', mode: 'flex', fields: [title] });
    const dry = await admin.updateCollection('logs', { mode: 'typed' }, { dryRun: true });
    expect(dry.plan.map((p) => [p.op, p.class])).toEqual([
      ['promote_collection', 'rewrite'],
      ['create_table', 'instant']
    ]);
    expect((await schemaOf('logs')).mode).toBe('flex');
    expect(await code(admin.updateCollection('logs', { mode: 'typed' }))).toBe('409 confirmation_required');
    const combined = admin.updateCollection('logs', { mode: 'typed', max_attributes: 10 });
    expect(await code(combined)).toBe('422 validation_error');
    await admin.updateCollection('logs', { mode: 'typed' }, { confirm: true });
    const logs = await schemaOf('logs');
    expect(logs.mode).toBe('typed');
    expect(logs.infer_attributes).toBeUndefined();
    expect(await code(admin.updateCollection('logs', { mode: 'flex' }))).toBe('422 validation_error');
    expect(await code(admin.updateCollection('articles', { mode: 'flex' }))).toBe('422 validation_error');
  });

  it('promotes a flex field of a hybrid collection into the table as a rewrite', async () => {
    await admin.createCollection({ name: 'events', mode: 'hybrid', fields: [title, extra] });
    const dry = await admin.updateField('events', 'extra', { storage: 'typed' }, { dryRun: true });
    expect(dry.plan.map((p) => [p.op, p.class])).toEqual([['promote_field', 'rewrite']]);
    expect(dry.plan[0].sql).toContain('ADD COLUMN "extra"');
    expect((await schemaOf('events')).fields.find((f) => f.name === 'extra')?.storage).toBe('flex');
    const combined = admin.updateField('events', 'extra', { storage: 'typed', nullable: false });
    expect(await code(combined)).toBe('422 validation_error');
    expect(await code(admin.updateField('events', 'extra', { storage: 'typed' }))).toBe('409 confirmation_required');
    await admin.updateField('events', 'extra', { storage: 'typed' }, { confirm: true });
    expect((await schemaOf('events')).fields.find((f) => f.name === 'extra')?.storage).toBeUndefined();
    expect(await code(admin.updateField('events', 'title', { storage: 'flex' }))).toBe('422 validation_error');
    expect(await code(admin.updateField('articles', 'title', { storage: 'flex' }))).toBe('422 validation_error');
    expect(await code(admin.updateField('events', 'title', { storage: 'nope' as never }))).toBe('422 validation_error');
  });
});
async function fetchJson(method: string, path: string, body: unknown, c: ContenteraClient): Promise<Response> {
  return fakeBackendFetch(`http://mock.test${path}`, {
    method,
    headers: { Authorization: `Bearer ${c.tokens.access}`, 'Content-Type': 'application/json' },
    body: JSON.stringify(body)
  });
}
