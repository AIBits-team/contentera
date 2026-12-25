/**
 * In-memory fake of the Contentera backend (docs/api-phase0.md + docs/api-phase1.md), exposed as a
 * fetch-compatible function so the real API client runs unchanged against it.
 *
 * It implements the contract, not the storage: authentication (login, refresh rotation and
 * reuse detection, logout, API tokens, a login throttle), the permission engine for items
 * (field allow-lists, row filters, presets, validation), the filter language, roles, users,
 * and the schema endpoints with migration plans. State lives in memory and resets on reload.
 *
 * Dev conveniences (documented in the README):
 *  - collection names starting with `demo_rewrite_` / `demo_destructive_` get an extra
 *    rewrite / destructive plan step
 *  - `simulateRemoteChange()` bumps the schema version; `expireAccessTokens()` makes every
 *    access token expire so the refresh path can be tried
 */
import { generatedName } from '#lib/collection-name.ts';
import { MockAi } from './ai-models.ts';
import { MockBackups } from './backups.ts';
import { MockMonitoring, activity } from './monitoring.ts';
import type { NewRule, RangeName } from '../monitoring.ts';
import type { Detail, Delivery } from '../omni';
import {
  APPROVAL_LEVELS,
  AUTONOMY_LEVELS,
  DEFAULT_MAX_ATTRIBUTES,
  MAX_ATTRIBUTES_LIMIT,
  MAX_TYPED_FIELDS,
  PERMISSION_ACTIONS,
  isWorkflowField,
  type Agent,
  type AgentToken,
  type ApprovalLevel,
  type ApiToken,
  type Collection,
  type Field,
  type Item,
  type Permission,
  type PermissionAction,
  type Relation
} from '../api/types';
import {
  QueryError,
  checkFilter,
  filterFieldNames,
  matchesAst,
  parseFilter,
  resolveDeep,
  sortItems,
  type Ast,
  type EvalContext,
  type TypeMap
} from './query';
import {
  COLLECTION_IDENT,
  annotation,
  hasFlexPart,
  inverseOn,
  isFlexField,
  junctionName,
  keyField,
  keyFieldDef,
  managedField,
  normaliseField,
  normaliseRelation,
  planAddFieldIn,
  planAddRelation,
  planAnnotations,
  planCreate,
  planCreateFlex,
  planCreateHybrid,
  planDropCollection,
  planDropFieldIn,
  planDropRelation,
  planFlexOptions,
  planPatchFieldIn,
  planPromoteCollection,
  planPromoteField,
  planUpdateRelation,
  planWorkflow,
  statusIndex,
  storageError,
  workflowFields,
  validateField,
  validateRelation,
  worstClass,
  type MockOperation
} from './schema';
import { ChangeSetEngine, EngineError, type Caller } from './changesets';
import { MOCK_AGENT, MOCK_CREDENTIALS, buildSeed, type MockAccount, type MockRole } from './seed';

export { MOCK_AGENT, MOCK_CREDENTIALS };

/* -------------------------------------------------------------------- state */

interface Session {
  id: string;
  userId: string;
  revoked: boolean;
}

interface AccessToken {
  userId: string;
  sessionId: string;
  expires: number;
}

interface StoredToken extends ApiToken {
  secret: string;
}

interface StoredAgentToken extends AgentToken {
  secret: string;
}

interface MockState {
  version: number;
  nodeId: string;
  requests: number;
  monitoring: MockMonitoring;
  backups: MockBackups;
  ai: MockAi;
  calls: { at: string; summary: { capability: string; outcome: string; duration_ms: number } }[];
  collections: Collection[];
  items: Record<string, Item[]>;
  drafts: Map<string, { version: number; patch: Record<string, unknown> }>;
  revisions: Map<string, { id: number; at: string; action: string }[]>;
  revisionId: number;
  roles: MockRole[];
  permissions: Record<string, Permission[]>;
  users: MockAccount[];
  channels: Record<string, unknown>[];
  posts: Detail[];
  tokens: StoredToken[];
  agents: Agent[];
  agentTokens: StoredAgentToken[];
  engine: ChangeSetEngine;
  sessions: Map<string, Session>;
  access: Map<string, AccessToken>;
  /** refresh token -> session; `used` ones trigger reuse detection. */
  refresh: Map<string, { sessionId: string; used: boolean; expires: number }>;
  failures: Map<string, number[]>;
  lockedUntil: Map<string, number>;
}

export interface MockOptions {
  /** Artificial latency per request in ms (default 60; tests use 0). */
  latencyMs?: number;
  /** Failed logins per email before the throttle answers 429 (default 5). */
  maxLoginFailures?: number;
  /** How long the throttle lasts, in ms (default 15 000). */
  lockoutMs?: number;
  /** Access token lifetime in ms (default 15 minutes, like the server). */
  accessTtlMs?: number;
  /** Start without demo items. */
  noItems?: boolean;
  /** Seed the editor's demo agent and its fixed token (on in the app, off by default in tests). */
  demoAgent?: boolean;
}

const config = { latencyMs: 60, maxLoginFailures: 5, lockoutMs: 15_000, accessTtlMs: 15 * 60_000 };
const REFRESH_TTL_MS = 30 * 24 * 3_600_000;

let counter = 0;

function uuid(): string {
  if (typeof crypto !== 'undefined' && typeof crypto.randomUUID === 'function') return crypto.randomUUID();
  counter += 1;
  const hex = (n: number, w: number) => n.toString(16).padStart(w, '0');
  return `${hex(Date.now() % 0xffffffff, 8)}-${hex(counter, 4)}-4000-8000-${hex(Math.floor(Math.random() * 0xffffffffffff), 12)}`;
}

function randomToken(len = 24): string {
  const chars = 'abcdefghijklmnopqrstuvwxyz0123456789';
  let out = '';
  for (let i = 0; i < len; i++) out += chars[Math.floor(Math.random() * chars.length)];
  return out;
}

const nowIso = () => new Date().toISOString();

function freshState(opts: MockOptions = {}): MockState {
  const seed = buildSeed({ items: !opts.noItems, demoAgent: opts.demoAgent });
  const created = '2026-01-01T09:00:00.000Z';
  const next: MockState = {
    version: 1,
    nodeId: 'mock-node-1', requests: 0, calls: [], monitoring: new MockMonitoring(), backups: new MockBackups(), ai: new MockAi(),
    collections: seed.collections,
    items: seed.items,
    drafts: new Map(), revisions: new Map(), revisionId: 0,
    roles: seed.roles,
    permissions: seed.permissions,
    users: seed.users,
    channels: [], posts: [],
    tokens: [],
    agents: seed.agents,
    agentTokens: seed.agentTokens.map((t, i) => ({
      id: `00000000-0000-4000-8000-0000000000d${i}`,
      agent_id: t.agent_id,
      name: 'demo',
      prefix: t.secret.slice(10, 18),
      created_at: created,
      expires_at: null,
      last_used_at: null,
      revoked_at: null,
      secret: t.secret
    })),
    engine: undefined as unknown as ChangeSetEngine,
    sessions: new Map(),
    access: new Map(),
    refresh: new Map(),
    failures: new Map(),
    lockedUntil: new Map()
  };
  next.engine = new ChangeSetEngine({
    collections: () => next.collections,
    items: () => next.items,
    users: () => next.users,
    roles: () => next.roles,
    agents: () => next.agents,
    schemaChanged: () => ++next.version,
    uuid,
    nowIso
  });
  next.engine.permissionsOf = (roleId) => next.permissions[roleId] ?? [];
  return next;
}

let state: MockState = freshState({ demoAgent: true });

export function resetMockBackend(opts: MockOptions = {}): void {
  config.latencyMs = opts.latencyMs ?? 60;
  config.maxLoginFailures = opts.maxLoginFailures ?? 5;
  config.lockoutMs = opts.lockoutMs ?? 15_000;
  config.accessTtlMs = opts.accessTtlMs ?? 15 * 60_000;
  state = freshState(opts);
}

/** Simulates another node/user changing the schema: bumps the version. */
export function simulateRemoteChange(): number {
  state.version += 1;
  return state.version;
}

/** Makes every issued access token expire, so the next request must refresh. */
export function expireAccessTokens(): void {
  for (const t of state.access.values()) t.expires = Date.now() - 1;
}

/** Test/debug peek into the fake database. */
export function mockState(): Readonly<MockState> {
  return state;
}

/* ------------------------------------------------------------------- plumbing */

class HttpError extends Error {
  constructor(
    readonly status: number,
    readonly code: string,
    message: string,
    readonly details?: unknown,
    readonly headers: Record<string, string> = {}
  ) {
    super(message);
  }
}

const json = (status: number, body: unknown, headers: Record<string, string> = {}): Response =>
  new Response(JSON.stringify(body), { status, headers: { 'Content-Type': 'application/json', ...headers } });

const data = (status: number, d: unknown, meta?: unknown) => json(status, meta ? { data: d, meta } : { data: d });
const noContent = () => new Response(null, { status: 204 });

function errorBody(code: string, message: string, details?: unknown) {
  return { error: details === undefined ? { code, message } : { code, message, details } };
}

const fail = (status: number, code: string, message: string, details?: unknown): never => {
  throw new HttpError(status, code, message, details);
};

const isObj = (v: unknown): v is Record<string, unknown> =>
  typeof v === 'object' && v !== null && !Array.isArray(v);

const SYSTEM_FIELDS = ['id', 'created_at', 'updated_at'];

/* ------------------------------------------------------------------ principals */

type Principal =
  | { kind: 'anonymous' }
  | {
      kind: 'user';
      user: MockAccount;
      role: MockRole | null;
      admin: boolean;
      /** Set when the request came with an agent token. */
      agent?: Agent;
      credential: 'session' | 'api_token' | 'agent';
    };

function principalFor(user: MockAccount, credential: 'session' | 'api_token' = 'session'): Principal {
  const role = state.roles.find((r) => r.id === user.role_id) ?? null;
  return { kind: 'user', user, role, admin: role?.admin_access === true, credential };
}

/** The caller as the change set engine knows them. */
function callerOf(p: Principal): Caller {
  const u = requireUser(p);
  return { user: u.user, role: u.role, admin: u.admin, agent: u.agent, credential: u.credential };
}

function authenticate(headers: Headers): Principal {
  const auth = headers.get('authorization');
  if (auth === null) return { kind: 'anonymous' };
  const m = /^Bearer (\S+)$/.exec(auth);
  if (!m) return fail(401, 'token_invalid', 'invalid credentials');
  const token = m[1];

  if (token.startsWith('contentera_pat_')) {
    const t = state.tokens.find((x) => x.secret === token);
    if (!t || t.revoked_at) return fail(401, 'token_invalid', 'invalid token');
    if (t.expires_at && Date.parse(t.expires_at) <= Date.now()) return fail(401, 'token_expired', 'token expired');
    const user = state.users.find((u) => u.id === t.user_id);
    if (!user || user.status !== 'active') return fail(401, 'token_invalid', 'invalid token');
    t.last_used_at = nowIso();
    return principalFor(user, 'api_token');
  }

  if (token.startsWith('contentera_agt_')) {
    // Simplified: the mock acts as the owner (owner's role, no permission
    // intersection) and is admin only when owner and cap role are both admin.
    const t = state.agentTokens.find((x) => x.secret === token);
    if (!t || t.revoked_at) return fail(401, 'token_invalid', 'invalid token');
    if (t.expires_at && Date.parse(t.expires_at) <= Date.now()) return fail(401, 'token_expired', 'token expired');
    const agent = state.agents.find((x) => x.id === t.agent_id);
    const owner = agent && state.users.find((u) => u.id === agent.owner_user_id);
    if (!agent || !owner || owner.status !== 'active') return fail(401, 'token_invalid', 'invalid token');
    if (agent.status !== 'active') return fail(403, 'forbidden', 'the agent is paused');
    t.last_used_at = nowIso();
    const p = principalFor(owner);
    const cap = state.roles.find((r) => r.id === agent.cap_role_id);
    return p.kind === 'user' ? { ...p, admin: p.admin && cap?.admin_access === true, agent, credential: 'agent' } : p;
  }

  const a = state.access.get(token);
  if (!a) return fail(401, 'token_invalid', 'invalid token');
  if (a.expires <= Date.now()) return fail(401, 'token_expired', 'access token expired');
  const user = state.users.find((u) => u.id === a.userId);
  if (!user) return fail(401, 'token_invalid', 'invalid token');
  return principalFor(user);
}

function requireUser(p: Principal): Extract<Principal, { kind: 'user' }> {
  if (p.kind === 'anonymous') return fail(401, 'unauthenticated', 'authentication required');
  return p;
}

function requireAdmin(p: Principal): Extract<Principal, { kind: 'user' }> {
  const u = requireUser(p);
  if (!u.admin) return fail(403, 'forbidden', 'administrator access required');
  return u;
}

function evalContext(p: Principal): EvalContext {
  return p.kind === 'user' ? { userId: p.user.id, roleId: p.user.role_id } : { userId: null, roleId: null };
}

/* ------------------------------------------------------------------------ auth */

function issueTokens(user: MockAccount, sessionId?: string) {
  let session = sessionId ? state.sessions.get(sessionId) : undefined;
  if (!session) {
    session = { id: uuid(), userId: user.id, revoked: false };
    state.sessions.set(session.id, session);
  }
  const access = `mock.${randomToken(32)}`;
  const refresh = `contentera_rt_${randomToken(32)}`;
  state.access.set(access, { userId: user.id, sessionId: session.id, expires: Date.now() + config.accessTtlMs });
  state.refresh.set(refresh, { sessionId: session.id, used: false, expires: Date.now() + REFRESH_TTL_MS });
  return { access_token: access, refresh_token: refresh, expires_in: Math.round(config.accessTtlMs / 1000) };
}

function revokeSessionsOf(userId: string): void {
  for (const s of state.sessions.values()) if (s.userId === userId) s.revoked = true;
  for (const [tok, a] of state.access) if (a.userId === userId) state.access.delete(tok);
}

function bodyObject(body: unknown): Record<string, unknown> {
  if (!isObj(body)) return fail(400, 'invalid_request', 'request body must be a JSON object');
  return body;
}

function login(body: unknown): Response {
  const b = bodyObject(body);
  const email = typeof b.email === 'string' ? b.email.trim().toLowerCase() : '';
  const password = typeof b.password === 'string' ? b.password : '';
  if (!email || !password) return fail(422, 'validation_error', 'email and password are required');

  const now = Date.now();
  const lock = state.lockedUntil.get(email) ?? 0;
  if (lock > now) {
    const secs = Math.max(1, Math.ceil((lock - now) / 1000));
    throw new HttpError(429, 'too_many_attempts', 'too many failed attempts, try again later', { retry_after: secs }, { 'Retry-After': String(secs) });
  }

  const user = state.users.find((u) => u.email.toLowerCase() === email);
  if (!user || user.status !== 'active' || user.password === null || user.password !== password) {
    const recent = [...(state.failures.get(email) ?? []).filter((t) => now - t < 60_000), now];
    state.failures.set(email, recent);
    if (recent.length >= config.maxLoginFailures) {
      state.lockedUntil.set(email, now + config.lockoutMs);
      state.failures.delete(email);
    }
    return fail(401, 'invalid_credentials', 'invalid email or password');
  }
  state.failures.delete(email);
  user.last_login_at = nowIso();
  return data(200, issueTokens(user));
}

function refresh(body: unknown): Response {
  const b = bodyObject(body);
  const token = typeof b.refresh_token === 'string' ? b.refresh_token : '';
  const rec = state.refresh.get(token);
  if (!rec) return fail(401, 'token_invalid', 'invalid refresh token');
  const session = state.sessions.get(rec.sessionId);
  if (!session || session.revoked) return fail(401, 'token_invalid', 'session revoked');
  if (rec.used) {
    // Reuse of a rotated token: assume theft and end the whole session.
    session.revoked = true;
    return fail(401, 'token_invalid', 'refresh token already used; session revoked');
  }
  if (rec.expires <= Date.now()) return fail(401, 'token_expired', 'refresh token expired');
  const user = state.users.find((u) => u.id === session.userId);
  if (!user || user.status !== 'active') return fail(401, 'token_invalid', 'invalid refresh token');
  rec.used = true;
  return data(200, issueTokens(user, session.id));
}

function logout(body: unknown): Response {
  const b = bodyObject(body);
  const rec = typeof b.refresh_token === 'string' ? state.refresh.get(b.refresh_token) : undefined;
  const session = rec ? state.sessions.get(rec.sessionId) : undefined;
  if (session) session.revoked = true;
  return noContent();
}

function me(p: Principal): Response {
  const u = requireUser(p);
  return data(200, {
    id: u.user.id,
    email: u.user.email,
    first_name: u.user.first_name,
    last_name: u.user.last_name,
    role: u.role ? { id: u.role.id, name: u.role.name } : null,
    admin: u.admin,
    app_access: u.admin || u.role?.app_access === true,
    approve_change_sets: state.engine.approvalLevel(callerOf(p))
  });
}

/* ---------------------------------------------------------------------- schema */

/** Typed relations of a collection (ADR-019). */
const relationsOf = (c: Collection) => c.relations ?? [];

/** A many-to-many value lives under the relation name; a many-to-one uses its ordinary key field. */
const listRelations = (c: Collection) => relationsOf(c).filter((r) => r.kind === 'many_to_many');

const typesOf = (c: Collection): TypeMap => ({
  id: 'uuid',
  created_at: 'timestamp',
  updated_at: 'timestamp',
  ...Object.fromEntries(c.fields.map((f) => [f.name, f.type])),
  ...Object.fromEntries(listRelations(c).map((r) => [r.name, 'json' as const]))
});

function collectionOf(name: string): Collection {
  return state.collections.find((c) => c.name === name) ?? fail(404, 'unknown_collection', `unknown collection '${name}'`);
}

interface ChangeInput {
  ops: MockOperation[];
  dryRun: boolean;
  confirm: boolean;
  /** Applies the change; returns the resulting collection definition. */
  apply: () => Collection | null;
  /** Throws when the change cannot run (a migration_failed). */
  precheck?: () => void;
  status: number;
}

function change(input: ChangeInput): Response {
  const cls = input.ops.length ? worstClass(input.ops) : 'instant';
  const base = {
    node_id: state.nodeId,
    dry_run: input.dryRun,
    class: cls,
    operations: input.ops
  };
  if (input.dryRun) {
    return json(200, { ...base, applied: false, confirmation_required: false, version: state.version, collection: null });
  }
  if (input.ops.length === 0) {
    return json(200, { ...base, applied: false, confirmation_required: false, version: state.version, collection: null });
  }
  if (cls !== 'instant' && !input.confirm) {
    return json(409, {
      ...base,
      applied: false,
      confirmation_required: true,
      version: state.version,
      collection: null,
      error: { code: 'confirmation_required', message: `this change is ${cls}; confirm it to apply` }
    });
  }
  input.precheck?.();
  const collection = input.apply();
  state.version += 1;
  return json(input.status, { ...base, applied: true, confirmation_required: false, version: state.version, collection });
}

function handleSchema(method: string, path: string, query: URLSearchParams, body: unknown, p: Principal): Response | null {
  if (!path.startsWith('/schema')) return null;
  if (method === 'GET' && path === '/schema') {
    const u = requireUser(p);
    if (!u.admin && !u.role?.app_access) return fail(403, 'forbidden', 'no access to the admin app');
    return json(200, { version: state.version, node_id: state.nodeId, collections: state.collections });
  }
  requireAdmin(p);
  const dryRun = query.get('dry_run') === 'true';
  const b = isObj(body) ? body : {};
  const confirm = b.confirm === true || query.get('confirm') === 'true';
  const validation = (message: string) => fail(422, 'validation_error', message);

  if (method === 'POST' && path === '/schema/collections') {
    bodyObject(body);
    const name = String(b.name ?? '');
    if (!COLLECTION_IDENT.test(name) || name.startsWith('ochna_')) {
      return validation(`invalid collection name '${name}': must match [a-z][a-z0-9_]{0,60}`);
    }
    // The mode and the flex settings (ADR-008, ADR-023).
    const rawMode = b.mode === undefined ? 'typed' : b.mode;
    if (rawMode !== 'typed' && rawMode !== 'flex' && rawMode !== 'hybrid') {
      return validation(`unknown collection mode '${String(rawMode)}' (expected 'typed', 'flex' or 'hybrid')`);
    }
    const mode = rawMode;
    const wantsFlex = b.infer_attributes !== undefined || b.max_attributes !== undefined;
    if (wantsFlex && !hasFlexPart(mode)) {
      return validation('infer_attributes and max_attributes only exist on flex and hybrid collections');
    }
    if (b.infer_attributes !== undefined && typeof b.infer_attributes !== 'boolean') {
      return validation('infer_attributes must be a boolean');
    }
    if (
      b.max_attributes !== undefined &&
      (!Number.isInteger(b.max_attributes) ||
        (b.max_attributes as number) < 1 ||
        (b.max_attributes as number) > MAX_ATTRIBUTES_LIMIT)
    ) {
      return validation(`max_attributes must be between 1 and ${MAX_ATTRIBUTES_LIMIT}`);
    }
    const infer = b.infer_attributes === true;
    const max = b.max_attributes === undefined ? DEFAULT_MAX_ATTRIBUTES : (b.max_attributes as number);
    const raw = b.fields === undefined ? [] : b.fields;
    if (!Array.isArray(raw)) return validation('fields must be an array');
    const rawFields = raw as Record<string, unknown>[];
    const fields = rawFields.map(normaliseField);
    const seen = new Set<string>();
    for (let i = 0; i < fields.length; i++) {
      const f = fields[i];
      const err =
        validateField(f) ??
        storageError(rawFields[i].storage) ??
        (seen.has(f.name) ? `duplicate field name '${f.name}'` : null);
      if (err) return validation(err);
      seen.add(f.name);
      if (isFlexField(f) && mode !== 'hybrid') {
        return validation(
          `field '${f.name}': storage "flex" is for hybrid collections (mode: "hybrid"); in a ${mode} collection every field is stored ${mode === 'flex' ? 'in the flex database' : 'in the table'}`
        );
      }
    }
    if (state.collections.some((c) => c.name === name)) return fail(409, 'conflict', `collection '${name}' already exists`);
    const workflow = b.workflow ?? 'none';
    if (workflow !== 'none' && workflow !== 'draft_publish') return validation('Unknown workflow');
    if (workflow === 'draft_publish') {
      if (fields.some((f) => isWorkflowField(f.name))) return validation('A field already uses a workflow field name');
      fields.push(...workflowFields());
    }
    // Typed relations (ADR-019): declared next to the fields, typed collections only.
    const rawRelations = b.relations === undefined ? [] : b.relations;
    if (!Array.isArray(rawRelations)) return validation('relations must be an array');
    if (mode !== 'typed' && (rawRelations as unknown[]).length) {
      return validation(
        `collection '${name}' is a ${mode} collection: typed relations (ADR-019) need typed collections on both sides`
      );
    }
    const relations: Relation[] = [];
    const allFields = [...fields];
    for (const rawRelation of rawRelations as Record<string, unknown>[]) {
      const relation = normaliseRelation(rawRelation);
      const problem = validateRelation(relation, {
        source: null,
        sourceName: name,
        fields: allFields,
        collections: state.collections,
        existing: relations
      });
      if (problem) return validation(problem);
      const key = keyField(relation);
      if (key) {
        const declared = allFields.find((f) => f.name === key);
        if (declared && (declared.type !== 'uuid' || (declared.default !== null && declared.default !== undefined))) {
          return validation(`field '${key}' cannot be the key of relation '${relation.name}': it must be a uuid without a default`);
        }
        if (!declared) allFields.push(keyFieldDef(relation));
      }
      relations.push(relation);
    }
    // The declared fields must fit: the flex part in max_attributes, the table in the typed limit.
    const flexFields = allFields.filter(isFlexField).length;
    if (mode === 'flex' && allFields.length > max) {
      return validation(`a flex collection with max_attributes ${max} cannot declare ${allFields.length} fields`);
    }
    if (mode === 'hybrid') {
      if (flexFields > max) {
        return validation(`a hybrid collection with max_attributes ${max} cannot declare ${flexFields} flex fields`);
      }
      if (allFields.length - flexFields > MAX_TYPED_FIELDS) {
        return validation(`a collection can have at most ${MAX_TYPED_FIELDS} typed fields`);
      }
    }
    const ops =
      mode === 'flex'
        ? planCreateFlex(name, allFields)
        : mode === 'hybrid'
          ? planCreateHybrid(name, allFields, infer, max)
          : planCreate(name, allFields);
    for (const relation of relations) ops.push(...planAddRelation(name, relation, { created: true }));
    if (workflow === 'draft_publish') ops.push(statusIndex(name, 'instant'));
    return change({
      ops,
      dryRun,
      confirm,
      status: 201,
      apply: () => {
        const col: Collection = { id: uuid(), name, workflow, fields: allFields.map((f) => ({ ...f, id: uuid() })) };
        if (mode !== 'typed') {
          col.mode = mode;
          col.infer_attributes = infer;
          col.max_attributes = max;
        }
        const description = annotation(b.description);
        const hint = annotation(b.agent_hint);
        if (description) col.description = description;
        if (hint) col.agent_hint = hint;
        col.display_name = annotation(b.display_name) ?? generatedName(name);
        col.show_in_menu = b.show_in_menu !== false;
        if (relations.length) {
          col.relations = relations.map((r) => {
            const saved: Relation = { ...r, id: uuid() };
            if (saved.kind === 'many_to_many') saved.junction = junctionName(name, saved.name);
            return saved;
          });
        }
        state.collections.push(col);
        state.collections.sort((a, c) => a.name.localeCompare(c.name));
        state.items[name] = [];
        return col;
      }
    });
  }

  const fieldsPath = /^\/schema\/collections\/([^/]+)\/fields$/.exec(path);
  if (method === 'POST' && fieldsPath) {
    const col = collectionOf(decodeURIComponent(fieldsPath[1]));
    bodyObject(body);
    const field = normaliseField(b);
    const err = validateField(field) ?? storageError(b.storage);
    if (err) return validation(err);
    if (isFlexField(field) && col.mode !== 'hybrid') {
      return validation(
        `field '${field.name}': storage "flex" is for hybrid collections (mode: "hybrid"); in a ${col.mode ?? 'typed'} collection every field is stored ${col.mode === 'flex' ? 'in the flex database' : 'in the table'}`
      );
    }
    const limit = col.max_attributes ?? DEFAULT_MAX_ATTRIBUTES;
    const flexCount = col.fields.filter(isFlexField).length + (isFlexField(field) ? 1 : 0);
    if (col.mode === 'flex' && col.fields.length + 1 > limit) {
      return validation(
        `a flex collection with max_attributes ${limit} cannot declare ${col.fields.length + 1} fields`
      );
    }
    if (col.mode === 'hybrid' && flexCount > limit) {
      return validation(`a hybrid collection with max_attributes ${limit} cannot declare ${flexCount} flex fields`);
    }
    if (col.fields.some((f) => f.name === field.name)) return fail(409, 'conflict', `field '${field.name}' already exists`);
    if (inverseOn(col, field.name, state.collections)) {
      return fail(409, 'conflict', `'${field.name}' is the inverse side of a relation pointing at '${col.name}'`);
    }
    if ((col.relations ?? []).some((r) => r.name === field.name)) {
      return validation(`'${field.name}' is already a relation of '${col.name}'`);
    }
    const rows = state.items[col.name]?.length ?? 0;
    return change({
      ops: planAddFieldIn(col.name, col.mode, field),
      dryRun,
      confirm,
      status: 201,
      precheck: () => {
        if (!field.nullable && field.default === null && rows > 0) {
          throw new HttpError(409, 'migration_failed', `cannot add a NOT NULL column without default to a table with ${rows} rows`);
        }
      },
      apply: () => {
        col.fields.push({ ...field, id: uuid() });
        for (const item of state.items[col.name] ?? []) item[field.name] = field.default;
        return col;
      }
    });
  }

  const fieldPath = /^\/schema\/collections\/([^/]+)\/fields\/([^/]+)$/.exec(path);
  if (fieldPath && (method === 'PATCH' || method === 'DELETE')) {
    const col = collectionOf(decodeURIComponent(fieldPath[1]));
    const fname = decodeURIComponent(fieldPath[2]);
    if (col.workflow === 'draft_publish' && isWorkflowField(fname)) return validation('The workflow manages this field');
    const old = col.fields.find((f) => f.name === fname);
    if (!old) return fail(404, 'not_found', `unknown field '${fname}'`);
    const owner = managedField(col, fname);
    if (owner && method === 'DELETE') {
      return validation(`'${fname}' is the key of relation '${owner.name}': drop the relation instead`);
    }
    if (method === 'DELETE') {
      return change({
        ops: planDropFieldIn(col.name, col.mode, old),
        dryRun,
        confirm,
        status: 200,
        apply: () => {
          col.fields = col.fields.filter((f) => f.name !== fname);
          for (const item of state.items[col.name] ?? []) delete item[fname];
          return col;
        }
      });
    }
    bodyObject(body);
    // Moving a flex field of a hybrid collection into the table (ADR-023): a rewrite on its own.
    const storageProblem = storageError(b.storage);
    if (storageProblem) return validation(storageProblem);
    if (b.storage !== undefined && b.storage !== (old.storage ?? 'typed')) {
      if (col.mode !== 'hybrid') {
        return validation(
          `'${col.name}' is a ${col.mode ?? 'typed'} collection: storage applies to the fields of hybrid collections`
        );
      }
      if (b.storage === 'flex') {
        return validation(`field '${fname}' is stored in the table: moving a typed field to the flex part is not supported`);
      }
      if (owner) {
        return validation(`'${fname}' is the key of relation '${owner.name}': change the relation instead`);
      }
      const others = ['name', 'type', 'nullable', 'unique', 'default', 'description', 'agent_hint'];
      if (others.some((k) => k in b)) {
        return validation('promoting a field to the table cannot be combined with other changes');
      }
      return change({
        ops: planPromoteField(col.name, old),
        dryRun,
        confirm,
        status: 200,
        apply: () => {
          delete old.storage;
          return col;
        }
      });
    }
    const next: Field = {
      ...old,
      name: typeof b.name === 'string' ? b.name : old.name,
      type: (b.type as Field['type'] | undefined) ?? old.type,
      nullable: typeof b.nullable === 'boolean' ? b.nullable : old.nullable,
      unique: typeof b.unique === 'boolean' ? b.unique : old.unique,
      default: 'default' in b ? (b.default ?? null) : old.default
    };
    const annotated = 'description' in b || 'agent_hint' in b;
    if ('description' in b) next.description = annotation(b.description);
    if ('agent_hint' in b) next.agent_hint = annotation(b.agent_hint);
    const err = validateField(next);
    if (err) return validation(err);
    if (owner) {
      const structural =
        next.name !== old.name ||
        next.type !== old.type ||
        next.nullable !== old.nullable ||
        next.unique !== old.unique ||
        JSON.stringify(next.default) !== JSON.stringify(old.default);
      if (structural) {
        return validation(`'${fname}' is the key of relation '${owner.name}': change the relation instead`);
      }
    }
    if (next.name !== old.name && col.fields.some((f) => f.name === next.name)) return validation(`duplicate field name '${next.name}'`);
    if (next.name !== old.name && (col.relations ?? []).some((r) => r.name === next.name)) {
      return validation(`'${next.name}' is already a relation of '${col.name}'`);
    }
    return change({
      ops: [
        ...planPatchFieldIn(col.name, col.mode, old, next),
        ...(annotated ? [planAnnotations(col.name, next.name)] : [])
      ],
      dryRun,
      confirm,
      status: 200,
      apply: () => {
        Object.assign(old, next);
        if (next.name !== fname) {
          for (const item of state.items[col.name] ?? []) {
            item[next.name] = item[fname];
            delete item[fname];
          }
        }
        return col;
      }
    });
  }

  /* ------------------------------------------------------ relations (ADR-019) */

  const relationsPath = /^\/schema\/collections\/([^/]+)\/relations$/.exec(path);
  if (method === 'POST' && relationsPath) {
    const col = collectionOf(decodeURIComponent(relationsPath[1]));
    bodyObject(body);
    const relation = normaliseRelation(b);
    if ((col.relations ?? []).some((r) => r.name === relation.name)) {
      return fail(409, 'conflict', `relation '${relation.name}' already exists on '${col.name}'`);
    }
    const problem = validateRelation(relation, {
      source: col,
      sourceName: col.name,
      fields: col.fields,
      collections: state.collections
    });
    if (problem) return validation(problem);
    const key = keyField(relation);
    const declared = key ? col.fields.find((f) => f.name === key) : undefined;
    if (key && declared && (declared.type !== 'uuid' || (declared.default !== null && declared.default !== undefined))) {
      return validation(`field '${key}' cannot be the key of relation '${relation.name}': it must be a uuid without a default`);
    }
    const adopt = declared !== undefined;
    const rows = state.items[col.name]?.length ?? 0;
    return change({
      ops: planAddRelation(col.name, relation, { adopt }),
      dryRun,
      confirm,
      status: 201,
      precheck: () => {
        if (relation.kind !== 'many_to_one') return;
        if (relation.required && rows > 0) {
          throw new HttpError(409, 'migration_failed', `cannot add a required relation to '${col.name}': the table has ${rows} rows`);
        }
        if (adopt && key) {
          const known = new Set((state.items[relation.target] ?? []).map((i) => String(i.id)));
          const dangling = (state.items[col.name] ?? []).some((i) => i[key] != null && !known.has(String(i[key])));
          if (dangling) {
            throw new HttpError(
              409,
              'migration_failed',
              `cannot adopt '${key}': a row names an item of '${relation.target}' that does not exist`
            );
          }
        }
      },
      apply: () => {
        const saved: Relation = { ...relation, id: uuid() };
        if (saved.kind === 'many_to_many') saved.junction = junctionName(col.name, saved.name);
        col.relations = [...(col.relations ?? []), saved];
        if (key && !adopt) {
          col.fields.push({ ...keyFieldDef(relation), id: uuid() });
          for (const item of state.items[col.name] ?? []) item[key] = null;
        } else if (key && declared) {
          declared.nullable = !relation.required;
        }
        if (saved.kind === 'many_to_many') {
          for (const item of state.items[col.name] ?? []) item[saved.name] = [];
        }
        return col;
      }
    });
  }

  const relationPath = /^\/schema\/collections\/([^/]+)\/relations\/([^/]+)$/.exec(path);
  if (relationPath && (method === 'PATCH' || method === 'DELETE')) {
    const col = collectionOf(decodeURIComponent(relationPath[1]));
    const rname = decodeURIComponent(relationPath[2]);
    const before = (col.relations ?? []).find((r) => r.name === rname);
    if (!before) return fail(404, 'not_found', `unknown relation '${rname}' on '${col.name}'`);
    if (method === 'DELETE') {
      return change({
        ops: planDropRelation(col.name, before),
        dryRun,
        confirm,
        status: 200,
        apply: () => {
          col.relations = (col.relations ?? []).filter((r) => r !== before);
          const key = keyField(before);
          if (key) {
            const field = col.fields.find((f) => f.name === key);
            if (field) field.nullable = true; // the column stays, as an ordinary uuid field
          } else {
            for (const item of state.items[col.name] ?? []) delete item[before.name];
          }
          return col;
        }
      });
    }
    bodyObject(body);
    const patchKeys = ['on_delete', 'required', 'inverse', 'description', 'agent_hint'] as const;
    if (!patchKeys.some((k) => k in b)) return validation('nothing to change');
    const after: Relation = { ...before };
    if ('on_delete' in b) after.on_delete = b.on_delete as Relation['on_delete'];
    if ('required' in b) after.required = b.required === true;
    for (const k of ['inverse', 'description', 'agent_hint'] as const) {
      if (!(k in b)) continue;
      const value = annotation(b[k]);
      if (value) after[k] = value;
      else delete after[k];
    }
    const problem = validateRelation(after, {
      source: col,
      sourceName: col.name,
      fields: col.fields,
      collections: state.collections,
      existing: (col.relations ?? []).filter((r) => r !== before)
    });
    if (problem) return validation(problem);
    const key = keyField(after);
    return change({
      ops: planUpdateRelation(col.name, before, after),
      dryRun,
      confirm,
      status: 200,
      precheck: () => {
        if (!after.required || before.required || !key) return;
        if ((state.items[col.name] ?? []).some((i) => i[key] == null)) {
          throw new HttpError(
            409,
            'migration_failed',
            `cannot make '${col.name}.${after.name}' required: a row has no ${key}`
          );
        }
      },
      apply: () => {
        const next: Relation = { ...after, id: before.id, junction: before.junction };
        col.relations = (col.relations ?? []).map((r) => (r === before ? next : r));
        if (key) {
          const field = col.fields.find((f) => f.name === key);
          if (field) field.nullable = !next.required;
        }
        return col;
      }
    });
  }

  const colPath = /^\/schema\/collections\/([^/]+)$/.exec(path);
  if (method === 'PATCH' && colPath) {
    const col = collectionOf(decodeURIComponent(colPath[1]));
    const patchKeys = ['display_name', 'show_in_menu', 'description', 'agent_hint', 'workflow', 'mode', 'infer_attributes', 'max_attributes'];
    if (!patchKeys.some((k) => k in b)) {
      return validation(
        'nothing to change: give display_name, show_in_menu, description, agent_hint, workflow, mode, infer_attributes and/or max_attributes'
      );
    }
    const wantsFlex = b.infer_attributes !== undefined || b.max_attributes !== undefined;
    if (wantsFlex && !hasFlexPart(col.mode)) {
      return validation(
        `'${col.name}' is a typed collection: infer_attributes and max_attributes only exist on flex and hybrid collections`
      );
    }
    // The mode: only a flex collection can be promoted to typed, and only on its own (ADR-018).
    if (b.mode !== undefined) {
      if (b.mode !== 'typed' && b.mode !== 'flex' && b.mode !== 'hybrid') {
        return validation(`unknown collection mode '${String(b.mode)}' (expected 'typed', 'flex' or 'hybrid')`);
      }
      if (b.mode !== (col.mode ?? 'typed')) {
        if (col.mode !== 'flex' || b.mode !== 'typed') {
          return validation(
            `cannot change the mode of '${col.name}' from ${col.mode ?? 'typed'} to ${b.mode}: only a flex collection can be promoted to typed`
          );
        }
        if (wantsFlex || 'display_name' in b || 'show_in_menu' in b || 'description' in b || 'agent_hint' in b || 'workflow' in b) {
          return validation('promoting a collection to typed cannot be combined with other changes');
        }
        return change({
          ops: planPromoteCollection(col.name, col.fields),
          dryRun,
          confirm,
          status: 200,
          apply: () => {
            col.mode = 'typed';
            delete col.infer_attributes;
            delete col.max_attributes;
            return col;
          }
        });
      }
    }
    if (b.infer_attributes !== undefined && typeof b.infer_attributes !== 'boolean') {
      return validation('infer_attributes must be a boolean');
    }
    if (
      b.max_attributes !== undefined &&
      (!Number.isInteger(b.max_attributes) ||
        (b.max_attributes as number) < 1 ||
        (b.max_attributes as number) > MAX_ATTRIBUTES_LIMIT)
    ) {
      return validation(`max_attributes must be between 1 and ${MAX_ATTRIBUTES_LIMIT}`);
    }
    const infer = b.infer_attributes === undefined ? col.infer_attributes === true : b.infer_attributes === true;
    const max =
      b.max_attributes === undefined ? (col.max_attributes ?? DEFAULT_MAX_ATTRIBUTES) : (b.max_attributes as number);
    if (wantsFlex) {
      const flexFields = col.fields.filter(isFlexField).length;
      if (col.mode === 'flex' && col.fields.length > max) {
        return validation(`a flex collection with max_attributes ${max} cannot declare ${col.fields.length} fields`);
      }
      if (col.mode === 'hybrid' && flexFields > max) {
        return validation(`a hybrid collection with max_attributes ${max} cannot declare ${flexFields} flex fields`);
      }
    }
    const flexChanged =
      wantsFlex && (infer !== (col.infer_attributes === true) || max !== (col.max_attributes ?? DEFAULT_MAX_ATTRIBUTES));
    const annotationsChanged = 'display_name' in b || 'show_in_menu' in b || 'description' in b || 'agent_hint' in b;
    const workflow = b.workflow === undefined ? (col.workflow ?? 'none') : b.workflow;
    if (workflow !== 'none' && workflow !== 'draft_publish') return validation('Unknown workflow');
    const enable = workflow === 'draft_publish';
    const changed = workflow !== (col.workflow ?? 'none');
    if (changed && enable && col.fields.some((f) => isWorkflowField(f.name))) {
      return validation('A field already uses a workflow field name');
    }
    return change({
      ops: [
        ...(changed ? planWorkflow(col.name, enable) : []),
        ...(flexChanged ? [planFlexOptions(col.name, infer, max)] : []),
        ...(annotationsChanged ? [planAnnotations(col.name)] : [])
      ],
      dryRun, confirm, status: 200,
      apply: () => {
        const managed = workflowFields();
        col.workflow = workflow;
        col.fields = enable ? [...col.fields, ...managed.map((f) => ({ ...f, id: uuid() }))] :
          col.fields.filter((f) => !isWorkflowField(f.name));
        for (const row of state.items[col.name] ?? []) {
          if (!enable) state.drafts.delete(row.id);
          for (const f of managed) {
            if (enable) row[f.name] = f.name === 'status' ? 'published' : null;
            else delete row[f.name];
          }
        }
        if (wantsFlex) {
          col.infer_attributes = infer;
          col.max_attributes = max;
        }
        if ('display_name' in b) col.display_name = annotation(b.display_name) ?? generatedName(col.name);
        if (typeof b.show_in_menu === 'boolean') col.show_in_menu = b.show_in_menu;
        if ('description' in b) {
          const value = annotation(b.description);
          if (value) col.description = value;
          else delete col.description;
        }
        if ('agent_hint' in b) {
          const value = annotation(b.agent_hint);
          if (value) col.agent_hint = value;
          else delete col.agent_hint;
        }
        return col;
      }
    });
  }
  if (method === 'DELETE' && colPath) {
    const col = collectionOf(decodeURIComponent(colPath[1]));
    const incoming = state.collections.flatMap((c) =>
      c === col ? [] : (c.relations ?? []).filter((r) => r.target === col.name).map((r) => `${c.name}.${r.name}`)
    );
    if (incoming.length) {
      return fail(409, 'conflict', `cannot drop '${col.name}': ${incoming.join(', ')} targets it`);
    }
    return change({
      ops: [
        ...(col.relations ?? [])
          .filter((r) => r.kind === 'many_to_many')
          .flatMap((r) => planDropRelation(col.name, r)),
        ...planDropCollection(col.name)
      ],
      dryRun,
      confirm,
      status: 200,
      apply: () => {
        state.collections = state.collections.filter((c) => c !== col);
        for (const row of state.items[col.name] ?? []) state.drafts.delete(row.id);
        delete state.items[col.name];
        return null;
      }
    });
  }
  return fail(404, 'not_found', `no route for ${method} ${path}`);
}

/* ----------------------------------------------------------------------- items */

type Scope = 'admin' | Permission;

function rolePermissions(p: Principal): Permission[] {
  const roleId = p.kind === 'user' ? (p.user.role_id ?? 'public') : 'public';
  return state.permissions[roleId] ?? [];
}

function scopeFor(p: Principal, collection: string, action: PermissionAction): Scope {
  if (p.kind === 'user' && p.admin) return 'admin';
  const perm = rolePermissions(p).find((x) => x.collection === collection && x.action === action);
  if (!perm) {
    return p.kind === 'anonymous'
      ? fail(401, 'unauthenticated', 'authentication required')
      : fail(403, 'forbidden', `no permission to ${action} '${collection}'`);
  }
  return perm;
}

const allowedFields = (scope: Scope, c: Collection): string[] =>
  scope !== 'admin' && scope.fields
    ? [...SYSTEM_FIELDS, ...scope.fields]
    : [...SYSTEM_FIELDS, ...c.fields.map((f) => f.name), ...listRelations(c).map((r) => r.name)];

function scopeAst(scope: Scope, types: TypeMap): Ast | null {
  if (scope === 'admin' || !scope.filter || Object.keys(scope.filter).length === 0) return null;
  const ast = parseFilter(scope.filter);
  checkFilter(ast, types);
  return ast;
}

function inScope(item: Item, ast: Ast | null, types: TypeMap, ctx: EvalContext): boolean {
  return ast === null || matchesAst(item, ast, types, ctx);
}

function project(item: Item, fields: readonly string[]): Item {
  const out: Record<string, unknown> = {};
  for (const f of fields) if (f in item) out[f] = item[f];
  return out as Item;
}

/** What the caller may read back from a write: the readable fields, or just the system columns. */
function readBack(p: Principal, c: Collection, item: Item): Item {
  let fields: string[] = SYSTEM_FIELDS;
  try {
    fields = allowedFields(scopeFor(p, c.name, 'read'), c);
  } catch (e) {
    if (!(e instanceof HttpError)) throw e;
  }
  return project(item, fields);
}

function queryError(e: unknown): never {
  if (e instanceof QueryError) throw new HttpError(e.status, e.code, e.message, e.details);
  throw e;
}

const RFC3339 = /^\d{4}-\d{2}-\d{2}[Tt ]\d{2}:\d{2}(:\d{2}(\.\d+)?)?([Zz]|[+-]\d{2}:\d{2})$/;
const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/i;

function invalidValue(field: string, message: string): never {
  return fail(400, 'invalid_value', `invalid value for field '${field}': ${message}`, { field });
}

/** The ids of a many-to-many value: unique uuids that name items of the target. */
function relationList(r: Relation, value: unknown): string[] {
  if (!Array.isArray(value)) invalidValue(r.name, 'expected a list of ids');
  if (value.length > 1000) invalidValue(r.name, 'at most 1000 ids');
  const ids = value.map((id) =>
    typeof id === 'string' && UUID_RE.test(id) ? id.toLowerCase() : invalidValue(r.name, 'expected a list of uuids')
  );
  if (new Set(ids).size !== ids.length) invalidValue(r.name, 'the same item is linked twice');
  for (const id of ids) {
    if (!(state.items[r.target] ?? []).some((t) => t.id === id)) {
      fail(400, 'invalid_reference', `field '${r.name}' names no item of '${r.target}'`, {
        field: r.name,
        relation: r.name,
        target: r.target
      });
    }
  }
  return ids;
}

/** Convert one written value to its stored form, as the server does. */
function coerce(f: Field, v: unknown): unknown {
  if (v === null) {
    if (!f.nullable) invalidValue(f.name, 'null is not allowed (NOT NULL)');
    return null;
  }
  switch (f.type) {
    case 'string':
      if (typeof v !== 'string') return invalidValue(f.name, 'expected a string');
      if (v.length > 255) return invalidValue(f.name, 'at most 255 characters');
      return v;
    case 'text':
      return typeof v === 'string' ? v : invalidValue(f.name, 'expected a string');
    case 'integer':
    case 'bigint': {
      const n = typeof v === 'number' ? v : typeof v === 'string' && /^[+-]?\d+$/.test(v.trim()) ? Number(v) : NaN;
      if (!Number.isInteger(n)) return invalidValue(f.name, 'expected an integer');
      if (f.type === 'integer' && (n < -2147483648 || n > 2147483647)) return invalidValue(f.name, 'out of range for integer');
      return n;
    }
    case 'boolean':
      return typeof v === 'boolean' ? v : invalidValue(f.name, 'expected true or false');
    case 'decimal': {
      const s = typeof v === 'number' ? String(v) : typeof v === 'string' ? v.trim() : '';
      return /^[+-]?(\d+(\.\d*)?|\.\d+)$/.test(s) ? s : invalidValue(f.name, 'expected a decimal number');
    }
    case 'timestamp': {
      if (typeof v !== 'string' || !RFC3339.test(v)) return invalidValue(f.name, 'expected an RFC 3339 timestamp');
      const t = Date.parse(v);
      return Number.isNaN(t) ? invalidValue(f.name, 'expected an RFC 3339 timestamp') : new Date(t).toISOString();
    }
    case 'uuid':
      return typeof v === 'string' && UUID_RE.test(v) ? v.toLowerCase() : invalidValue(f.name, 'expected a UUID');
    case 'json':
      return v;
  }
}

function checkNoSystemFields(row: Record<string, unknown>): void {
  for (const k of SYSTEM_FIELDS) if (k in row) invalidValue(k, 'system fields cannot be written');
}

/**
 * Build the stored form of a write: validates names, applies the allow-list and presets, coerces.
 * `partial` rows (updates) keep untouched fields.
 */
function prepareWrite(
  c: Collection,
  scope: Scope,
  raw: unknown,
  ctx: EvalContext,
  existing: Item | null
): Record<string, unknown> {
  if (!isObj(raw)) fail(400, 'invalid_request', 'items must be JSON objects');
  const row = raw as Record<string, unknown>;
  checkNoSystemFields(row);
  const allowed = new Set(allowedFields(scope, c));
  const known = new Set([...c.fields.map((f) => f.name), ...listRelations(c).map((r) => r.name)]);
  for (const key of Object.keys(row)) {
    if (!known.has(key)) fail(422, 'unknown_field', `unknown field '${key}' in collection '${c.name}'`);
    if (!allowed.has(key)) fail(403, 'field_not_allowed', `field '${key}' is not allowed (not in the role's allow-list)`, { field: key });
  }
  const presets = scope !== 'admin' && scope.presets ? (resolveDeep(scope.presets, ctx) as Record<string, unknown>) : {};
  for (const key of Object.keys(presets)) {
    if (!known.has(key)) fail(422, 'unknown_field', `unknown field '${key}' in a preset`);
  }
  const merged = { ...row, ...presets };
  if (c.workflow === 'draft_publish') {
    for (const key of Object.keys(merged)) if (isWorkflowField(key)) invalidValue(key, 'managed by the workflow');
  }
  const out: Record<string, unknown> = {};
  for (const f of c.fields) {
    if (f.name in merged) out[f.name] = coerce(f, merged[f.name]);
    else if (!existing) {
      if (f.default !== null && f.default !== undefined) out[f.name] = coerce(f, f.default);
      else if (!f.nullable) fail(422, 'missing_field', `field '${f.name}' is required`);
      else out[f.name] = null;
    }
  }
  // Relations (ADR-019): the key of a many-to-one must name an item of the target; a
  // many-to-many is the whole ordered id list, which replaces the links on update.
  for (const r of relationsOf(c)) {
    if (r.kind === 'many_to_many') {
      if (r.name in merged) out[r.name] = relationList(r, merged[r.name]);
      else if (!existing) out[r.name] = [];
      continue;
    }
    const key = `${r.name}_id`;
    if (key in out) {
      const id = out[key];
      if (id === null) {
        if (r.required) invalidValue(key, 'this relation is required');
      } else if (typeof id !== 'string' || !(state.items[r.target] ?? []).some((t) => t.id === id)) {
        fail(400, 'invalid_reference', `field '${key}' names no item of '${r.target}'`, {
          field: key,
          relation: r.name,
          target: r.target
        });
      }
    } else if (!existing && r.required) {
      fail(422, 'missing_field', `field '${key}' is required`);
    }
  }
  return out;
}

function checkUnique(c: Collection, rows: Record<string, unknown>[], skipId?: (string | null)[]): void {
  const existing = state.items[c.name] ?? [];
  for (const f of c.fields.filter((x) => x.unique)) {
    const seen = new Set<unknown>();
    rows.forEach((r, i) => {
      const v = r[f.name];
      if (v === null || v === undefined) return;
      const clash =
        seen.has(v) || existing.some((e) => e[f.name] === v && e.id !== (skipId?.[i] ?? null));
      if (clash) fail(409, 'conflict', 'a unique constraint was violated', { constraint: `c_${c.name}_${f.name}_key` });
      seen.add(v);
    });
  }
}

/** Scope + validation checks on rows about to be written (in-transaction checks). */
function checkWritten(scope: Scope, types: TypeMap, rows: Item[], ctx: EvalContext): void {
  if (scope === 'admin') return;
  const ast = scopeAst(scope, types);
  try {
    if (ast && rows.some((r) => !matchesAst(r, ast, types, ctx))) {
      fail(403, 'forbidden', 'the written row falls outside the rows this role may write');
    }
    if (scope.validation && Object.keys(scope.validation).length > 0) {
      const v = parseFilter(scope.validation);
      checkFilter(v, types);
      const bad = rows.filter((r) => !matchesAst(r, v, types, ctx)).length;
      if (bad > 0) fail(400, 'validation_failed', `${bad} row(s) violate the role's validation rule`, { rows: bad });
    }
  } catch (e) {
    queryError(e);
  }
}

function listItems(p: Principal, c: Collection, query: URLSearchParams): Response {
  for (const k of query.keys()) {
    if (!['fields', 'filter', 'sort', 'limit', 'offset', 'meta'].includes(k)) fail(400, 'invalid_request', `unknown query parameter '${k}'`);
  }
  const scope = scopeFor(p, c.name, 'read');
  const types = typesOf(c);
  const ctx = evalContext(p);
  const readable = allowedFields(scope, c);
  const mustRead = (field: string) => {
    if (!(field in types)) fail(422, 'unknown_field', `unknown field '${field}' in collection '${c.name}'`);
    if (!readable.includes(field)) fail(403, 'field_not_allowed', `field '${field}' is not allowed`, { field });
  };

  const fieldsParam = query.get('fields');
  let fields = readable;
  if (fieldsParam !== null && fieldsParam !== '*') {
    fields = fieldsParam.split(',').map((s) => s.trim()).filter(Boolean);
    fields.forEach(mustRead);
  }

  let rows = visibleRows(p, c, scope);
  try {
    const filterParam = query.get('filter');
    if (filterParam) {
      let raw: unknown;
      try {
        raw = JSON.parse(filterParam);
      } catch {
        fail(400, 'invalid_filter', 'filter is not valid JSON');
      }
      const ast = parseFilter(raw);
      checkFilter(ast, types);
      new Set(filterFieldNames(ast)).forEach(mustRead);
      rows = rows.filter((r) => matchesAst(r, ast, types, ctx));
    }
    const sortParam = query.get('sort');
    const sort = sortParam ? sortParam.split(',').map((s) => s.trim()).filter(Boolean) : ['created_at'];
    sort.forEach((s) => mustRead(s.replace(/^-/, '')));
    rows = sortItems(rows, sort, types);
  } catch (e) {
    queryError(e);
  }

  const limitParam = query.get('limit');
  const offsetParam = query.get('offset');
  const limit = limitParam === null ? 100 : Number(limitParam);
  const offset = offsetParam === null ? 0 : Number(offsetParam);
  if (!Number.isInteger(limit) || limit < 0) fail(400, 'invalid_request', 'limit must be a non-negative integer');
  if (limit > 1000) fail(400, 'limit_exceeded', 'limit is at most 1000');
  if (!Number.isInteger(offset) || offset < 0) fail(400, 'invalid_request', 'offset must be a non-negative integer');

  const meta = query.get('meta');
  const page = rows.slice(offset, offset + limit).map((r) => project(r, fields));
  return data(200, page, meta === 'total_count' || meta === '*' ? { total_count: rows.length } : undefined);
}

/** Rows a single-item or bulk operation may touch: in the permission scope. */
function visibleRows(p: Principal, c: Collection, scope: Scope): Item[] {
  const types = typesOf(c);
  const ctx = evalContext(p);
  try {
    const ast = scopeAst(scope, types);
    const rows = (state.items[c.name] ?? []).filter((r) => inScope(r, ast, types, ctx));
    if (c.workflow !== 'draft_publish' || scope === 'admin' || scope.action !== 'read') return rows;
    const draftScopes = rolePermissions(p)
      .filter((perm) => perm.collection === c.name && ['create', 'update', 'publish'].includes(perm.action))
      .map((perm) => scopeAst(perm, types));
    return rows.filter((r) => r.status === 'published' || draftScopes.some((filter) => inScope(r, filter, types, ctx)));
  } catch (e) {
    return queryError(e);
  }
}

function createItems(p: Principal, c: Collection, body: unknown): Response {
  const scope = scopeFor(p, c.name, 'create');
  const ctx = evalContext(p);
  const types = typesOf(c);
  const isBatch = Array.isArray(body);
  const list = isBatch ? (body as unknown[]) : [body];
  if (list.length === 0) fail(400, 'invalid_operation', 'at least one item is required');
  if (list.length > 1000) fail(400, 'limit_exceeded', 'at most 1000 items per request');
  try {
    const prepared = list.map((r) => prepareWrite(c, scope, r, ctx, null));
    checkUnique(c, prepared);
    const stamp = nowIso();
    const rows: Item[] = prepared.map((r) => ({ id: uuid(), created_at: stamp, updated_at: stamp, ...r }));
    checkWritten(scope, types, rows, ctx);
    state.items[c.name] = [...(state.items[c.name] ?? []), ...rows];
    const out = rows.map((r) => readBack(p, c, r));
    return data(201, isBatch ? out : out[0]);
  } catch (e) {
    return queryError(e);
  }
}

function recordRevision(id: string, action: string) {
  const revision = { id: ++state.revisionId, at: nowIso(), action };
  state.revisions.set(id, [revision, ...(state.revisions.get(id) ?? [])]);
  return revision.id;
}

function checkDraftVersion(id: string, query: URLSearchParams) {
  const expected = query.get('expected_draft_version');
  if (expected !== null && Number(expected) !== (state.drafts.get(id)?.version ?? 0)) {
    fail(409, 'version_conflict', 'The pending draft version changed');
  }
}

function requireDraftAccess(p: Principal, c: Collection, item: Item) {
  if (c.mode === 'flex') fail(501, 'not_supported', 'Flex has no pending versions');
  if (p.kind === 'user' && p.admin) return;
  const scopes = rolePermissions(p).filter((perm) => perm.collection === c.name && ['update', 'publish'].includes(perm.action));
  if (!scopes.length) fail(403, 'forbidden', 'Draft access requires update or publish');
  if (!scopes.some((s) => visibleRows(p, c, s).includes(item))) fail(404, 'not_found', 'item not found');
}

function handleWorkflow(method: string, path: string, query: URLSearchParams, body: unknown, p: Principal): Response | null {
  const match = /^\/items\/([^/]+)\/([^/]+)\/(draft|publish|unpublish|schedule|revisions)$/.exec(path);
  if (!match) return null;
  const [, name, id, op] = match;
  const discard = op === 'draft' && method === 'DELETE';
  const scope = discard ? null : scopeFor(p, name, op === 'draft' || op === 'revisions' ? 'read' : 'publish');
  if (discard && !(p.kind === 'user' && p.admin) && !rolePermissions(p).some((perm) =>
    perm.collection === name && (perm.action === 'update' || perm.action === 'publish'))) {
    return fail(p.kind === 'anonymous' ? 401 : 403, p.kind === 'anonymous' ? 'unauthenticated' : 'forbidden', 'Draft access requires update or publish');
  }
  const c = collectionOf(name);
  const item = (scope ? visibleRows(p, c, scope) : state.items[name]).find((r) => r.id === id);
  if (!item) return fail(404, 'not_found', 'item not found');
  if (op === 'revisions' && method === 'GET') return data(200, (state.revisions.get(id) ?? []).slice(0, 20));
  if (c.workflow !== 'draft_publish') return fail(422, 'workflow_not_enabled', 'Enable the collection workflow first');
  const pending = state.drafts.get(id);
  if (op === 'draft') {
    requireDraftAccess(p, c, item);
    if (method === 'DELETE') checkDraftVersion(id, query);
    if (!pending) return method === 'DELETE' ? data(200, readBack(p, c, item)) : fail(404, 'not_found', 'No pending draft');
    if (method === 'GET') return data(200, { version: pending.version,
      changed_fields: Object.keys(pending.patch).filter((f) => allowedFields(scopeFor(p, name, 'read'), c).includes(f)) });
    if (method !== 'DELETE') return null;
    state.drafts.delete(id);
    item.publish_at = null;
    recordRevision(id, 'item.draft_discard');
  } else if (op === 'publish' && method === 'GET') {
    return noContent();
  } else if (op === 'publish' && method === 'POST') {
    checkDraftVersion(id, query);
    if (item.status !== 'published' || pending) {
      const merged = { ...item, ...pending?.patch };
      checkUnique(c, [merged], [id]);
      Object.assign(item, merged, { status: 'published', published_at: nowIso(), publish_at: null });
      state.drafts.delete(id);
      recordRevision(id, 'item.publish');
    }
  } else if (op === 'unpublish' && method === 'POST') {
    if (item.status === 'published') {
      const merged = { ...item, ...pending?.patch };
      checkUnique(c, [merged], [id]);
      Object.assign(item, merged, { status: query.get('to') === 'archived' ? 'archived' : 'draft', unpublish_at: null });
      state.drafts.delete(id);
      recordRevision(id, 'item.unpublish');
    }
  } else if (op === 'schedule' && method === 'PUT') {
    if (c.mode === 'flex') return fail(501, 'not_supported', 'Flex does not support scheduling');
    const dates = bodyObject(body);
    if (!Object.keys(dates).length) return fail(400, 'invalid_operation', 'Give at least one schedule field');
    for (const key of Object.keys(dates)) {
      if (!['publish_at', 'unpublish_at'].includes(key)) return fail(400, 'invalid_request', 'Unknown schedule field');
      const value = dates[key];
      if (value !== null && (typeof value !== 'string' || !(Date.parse(value) > Date.now()))) invalidValue(key, 'Choose a future date');
    }
    const next = { ...item, ...dates };
    if (next.publish_at && item.status === 'published' && !pending) return fail(409, 'invalid_state', 'There is no pending draft to publish');
    if (next.publish_at && next.unpublish_at && Date.parse(String(next.unpublish_at)) <= Date.parse(String(next.publish_at))) {
      invalidValue('unpublish_at', 'Unpublish time must follow publish time');
    }
    Object.assign(item, dates);
    recordRevision(id, 'item.schedule');
  } else return null;
  return data(200, readBack(p, c, item));
}

function getItem(p: Principal, c: Collection, id: string, query: URLSearchParams): Response {
  for (const k of query.keys()) if (k !== 'fields' && k !== 'version') fail(400, 'invalid_request', `unknown query parameter '${k}'`);
  const scope = scopeFor(p, c.name, 'read');
  const item = visibleRows(p, c, scope).find((r) => r.id === id);
  if (!item) return fail(404, 'not_found', 'item not found');
  const readable = allowedFields(scope, c);
  const param = query.get('fields');
  let fields = readable;
  if (param !== null && param !== '*') {
    fields = param.split(',').map((s) => s.trim()).filter(Boolean);
    for (const f of fields) {
      if (!readable.includes(f)) fail(403, 'field_not_allowed', `field '${f}' is not allowed`, { field: f });
    }
  }
  if (query.get('version') === 'draft') {
    requireDraftAccess(p, c, item);
    return data(200, project({ ...item, ...state.drafts.get(id)?.patch }, fields));
  }
  return data(200, project(item, fields));
}

function applyUpdate(p: Principal, c: Collection, scope: Scope, targets: Item[], patch: unknown): Item[] {
  const ctx = evalContext(p);
  const types = typesOf(c);
  if (!isObj(patch) || Object.keys(patch).length === 0) fail(400, 'invalid_operation', 'a patch needs at least one field');
  try {
    const prepared = targets.map((t) => ({ t, row: prepareWrite(c, scope, patch, ctx, t) }));
    const merged = prepared.map(({ t, row }) => ({ ...t, ...state.drafts.get(t.id)?.patch, ...row, updated_at: nowIso() }) as Item);
    checkUnique(c, merged, targets.map((t) => t.id));
    checkWritten(scope, types, merged, ctx);
    merged.forEach((m, i) => {
      if (c.workflow === 'draft_publish' && c.mode !== 'flex' && targets[i].status === 'published') {
        state.drafts.set(m.id, { version: recordRevision(m.id, 'item.draft'),
          patch: { ...state.drafts.get(m.id)?.patch, ...prepared[i].row } });
      } else {
        const list = state.items[c.name];
        list[list.indexOf(targets[i])] = m;
      }
    });
    return merged;
  } catch (e) {
    return queryError(e);
  }
}

/** Bulk target selection: exactly one of `keys` / `filter`. */
function bulkTargets(p: Principal, c: Collection, scope: Scope, b: Record<string, unknown>): Item[] {
  const hasKeys = 'keys' in b;
  const hasFilter = 'filter' in b;
  if (hasKeys === hasFilter) fail(400, 'invalid_operation', 'give exactly one of keys or filter');
  const visible = visibleRows(p, c, scope);
  if (hasKeys) {
    if (!Array.isArray(b.keys)) fail(400, 'invalid_request', 'keys must be an array');
    const keys = b.keys as unknown[];
    if (keys.length > 1000) fail(400, 'limit_exceeded', 'at most 1000 keys');
    return visible.filter((r) => keys.includes(r.id));
  }
  if (!isObj(b.filter) || Object.keys(b.filter).length === 0) fail(400, 'invalid_operation', 'an empty filter never means every row');
  try {
    const ast = parseFilter(b.filter);
    const types = typesOf(c);
    checkFilter(ast, types);
    const ctx = evalContext(p);
    return visible.filter((r) => matchesAst(r, ast, types, ctx));
  } catch (e) {
    return queryError(e);
  }
}

function handleItems(method: string, path: string, query: URLSearchParams, body: unknown, p: Principal): Response | null {
  const m = /^\/items\/([^/]+)(?:\/([^/]+))?$/.exec(path);
  if (!m) return null;
  const name = decodeURIComponent(m[1]);
  const id = m[2] ? decodeURIComponent(m[2]) : null;
  const action: PermissionAction = method === 'GET' ? 'read' : method === 'POST' ? 'create' : method === 'DELETE' ? 'delete' : 'update';
  // Permission first: callers without access must not learn which collections exist.
  scopeFor(p, name, action);
  const c = collectionOf(name);

  if (!id) {
    if (method === 'GET') return listItems(p, c, query);
    if (method === 'POST') return createItems(p, c, body);
    if (method === 'PATCH') {
      const b = bodyObject(body);
      const s = scopeFor(p, name, 'update');
      const targets = bulkTargets(p, c, s, b);
      if (!('data' in b)) fail(400, 'invalid_request', 'data is required');
      if (targets.length === 0) return data(200, []);
      return data(200, applyUpdate(p, c, s, targets, b.data).map((r) => readBack(p, c, r)));
    }
    if (method === 'DELETE') {
      const b = bodyObject(body);
      const s = scopeFor(p, name, 'delete');
      const targets = bulkTargets(p, c, s, b);
      for (const row of targets) state.drafts.delete(row.id);
      state.items[c.name] = state.items[c.name].filter((r) => !targets.includes(r));
      return noContent();
    }
    return null;
  }

  if (method === 'GET') return getItem(p, c, id, query);
  if (method === 'PATCH') {
    const s = scopeFor(p, name, 'update');
    const target = visibleRows(p, c, s).find((r) => r.id === id);
    if (!target) return fail(404, 'not_found', 'item not found');
    checkDraftVersion(id, query);
    return data(200, readBack(p, c, applyUpdate(p, c, s, [target], body)[0]));
  }
  if (method === 'DELETE') {
    const s = scopeFor(p, name, 'delete');
    const target = visibleRows(p, c, s).find((r) => r.id === id);
    if (!target) return fail(404, 'not_found', 'item not found');
    state.drafts.delete(target.id);
    state.items[c.name] = state.items[c.name].filter((r) => r !== target);
    return noContent();
  }
  return null;
}

/* -------------------------------------------------------------- administration */

const PUBLIC_ROLE = {
  id: 'public',
  name: 'Public',
  description: 'Permissions of anonymous callers and users without a role',
  admin_access: false,
  app_access: false,
  is_system: true
};

function roleOf(id: string): MockRole | typeof PUBLIC_ROLE {
  if (id === 'public') return PUBLIC_ROLE;
  return state.roles.find((r) => r.id === id) ?? fail(404, 'not_found', 'role not found');
}

function strField(b: Record<string, unknown>, key: string, required = false): string | undefined {
  const v = b[key];
  if (v === undefined) {
    if (required) fail(422, 'validation_error', `${key} is required`);
    return undefined;
  }
  if (typeof v !== 'string') return fail(422, 'validation_error', `${key} must be a string`);
  return v;
}

function checkKnownKeys(b: Record<string, unknown>, allowed: string[]): void {
  for (const k of Object.keys(b)) if (!allowed.includes(k)) fail(422, 'validation_error', `unknown field '${k}' in the request body`);
}

function validatePermissions(raw: unknown): Permission[] {
  if (!Array.isArray(raw)) return fail(422, 'validation_error', 'permissions must be an array');
  const seen = new Set<string>();
  return raw.map((r, i) => {
    if (!isObj(r)) return fail(422, 'validation_error', `permission ${i} must be an object`);
    if (typeof r.collection !== 'string' || !r.collection) fail(422, 'validation_error', `permission ${i}: collection is required`);
    if (!(PERMISSION_ACTIONS as readonly string[]).includes(r.action as string)) fail(422, 'validation_error', `permission ${i}: action must be one of ${PERMISSION_ACTIONS.join(', ')}`);
    if (r.fields != null && !(Array.isArray(r.fields) && r.fields.every((f) => typeof f === 'string'))) fail(422, 'validation_error', `permission ${i}: fields must be null or an array of names`);
    for (const key of ['filter', 'validation'] as const) {
      const v = r[key];
      if (v == null) continue;
      if (!isObj(v)) fail(422, 'validation_error', `permission ${i}: ${key} must be null or an object`);
      try {
        parseFilter(v);
      } catch (e) {
        if (e instanceof QueryError) fail(422, 'validation_error', `permission ${i}: ${key} is not a valid filter: ${e.message}`);
        throw e;
      }
    }
    if (r.presets != null && !isObj(r.presets)) fail(422, 'validation_error', `permission ${i}: presets must be null or an object`);
    const key = `${r.collection}:${r.action}`;
    if (seen.has(key)) fail(409, 'duplicate_permission', `duplicate permission for ${r.collection} ${r.action}`);
    seen.add(key);
    return {
      collection: r.collection as string,
      action: r.action as PermissionAction,
      fields: (r.fields as string[] | null | undefined) ?? null,
      filter: (r.filter as Record<string, unknown> | null | undefined) ?? null,
      validation: (r.validation as Record<string, unknown> | null | undefined) ?? null,
      presets: (r.presets as Record<string, unknown> | null | undefined) ?? null
    };
  });
}

function approvalLevelOf(b: Record<string, unknown>): ApprovalLevel | undefined {
  if (b.approve_change_sets === undefined) return undefined;
  if (!(APPROVAL_LEVELS as readonly unknown[]).includes(b.approve_change_sets)) {
    return fail(422, 'validation_error', `approve_change_sets must be one of ${APPROVAL_LEVELS.join(', ')}`);
  }
  return b.approve_change_sets as ApprovalLevel;
}

function handleRoles(method: string, path: string, body: unknown): Response | null {
  const m = /^\/roles(?:\/([^/]+)(\/permissions)?)?$/.exec(path);
  if (!m) return null;
  const id = m[1] ? decodeURIComponent(m[1]) : null;

  if (!id) {
    if (method === 'GET') return data(200, [...state.roles].sort((a, b) => a.name.localeCompare(b.name)));
    if (method === 'POST') {
      const b = bodyObject(body);
      checkKnownKeys(b, ['name', 'description', 'admin_access', 'app_access', 'approve_change_sets']);
      const name = strField(b, 'name', true)!.trim();
      if (!name) fail(422, 'validation_error', 'name must not be empty');
      if (state.roles.some((r) => r.name.toLowerCase() === name.toLowerCase()) || name.toLowerCase() === 'public') {
        fail(409, 'role_exists', `a role named '${name}' already exists`);
      }
      const stamp = nowIso();
      const role: MockRole = {
        id: uuid(),
        name,
        description: strField(b, 'description') ?? '',
        admin_access: b.admin_access === true,
        app_access: b.app_access === true || b.admin_access === true,
        is_system: false,
        approve_change_sets: approvalLevelOf(b) ?? 'none',
        created_at: stamp,
        updated_at: stamp
      };
      state.roles.push(role);
      state.permissions[role.id] = [];
      return data(201, role);
    }
    return null;
  }

  const role = roleOf(id);
  if (m[2]) {
    if (method === 'GET') return data(200, state.permissions[role.id] ?? []);
    if (method === 'PUT') {
      const perms = validatePermissions(body);
      state.permissions[role.id] = perms;
      return data(200, perms);
    }
    return null;
  }
  if (method === 'GET') return data(200, role);
  if (method === 'PATCH') {
    if (role.id === 'public') return fail(400, 'invalid_operation', 'the public role cannot be edited');
    const real = role as MockRole;
    const b = bodyObject(body);
    checkKnownKeys(b, ['name', 'description', 'admin_access', 'app_access', 'approve_change_sets']);
    const level = approvalLevelOf(b);
    if (level !== undefined) real.approve_change_sets = level;
    const name = strField(b, 'name');
    if (name !== undefined) {
      if (!name.trim()) fail(422, 'validation_error', 'name must not be empty');
      if (state.roles.some((r) => r !== real && r.name.toLowerCase() === name.trim().toLowerCase())) fail(409, 'role_exists', `a role named '${name}' already exists`);
      real.name = name.trim();
    }
    const desc = strField(b, 'description');
    if (desc !== undefined) real.description = desc;
    if (typeof b.admin_access === 'boolean') real.admin_access = b.admin_access;
    if (typeof b.app_access === 'boolean') real.app_access = b.app_access;
    if (real.admin_access) real.app_access = true;
    real.updated_at = nowIso();
    return data(200, real);
  }
  if (method === 'DELETE') {
    const real = role as MockRole;
    if (role.id === 'public' || real.is_system) fail(409, 'role_in_use', 'built-in roles cannot be deleted');
    if (state.users.some((u) => u.role_id === role.id)) fail(409, 'role_in_use', 'users still have this role');
    state.roles = state.roles.filter((r) => r !== real);
    delete state.permissions[real.id];
    return noContent();
  }
  return null;
}

function publicUser(u: MockAccount) {
  const { password, ...rest } = u;
  void password;
  return rest;
}

function handleUsers(method: string, path: string, query: URLSearchParams, body: unknown, p: Principal): Response | null {
  if (method === 'GET' && path === '/users/me') return me(p);
  const m = /^\/users(?:\/([^/]+))?$/.exec(path);
  if (!m) return null;
  requireAdmin(p);
  const id = m[1] ? decodeURIComponent(m[1]) : null;

  if (!id) {
    if (method === 'GET') {
      const limit = query.get('limit') === null ? 100 : Number(query.get('limit'));
      const offset = query.get('offset') === null ? 0 : Number(query.get('offset'));
      if (!Number.isInteger(limit) || limit < 1 || limit > 1000) fail(400, 'invalid_request', 'limit must be 1..1000');
      if (!Number.isInteger(offset) || offset < 0) fail(400, 'invalid_request', 'offset must be >= 0');
      const sorted = [...state.users].sort((a, b) => a.email.localeCompare(b.email));
      return data(200, sorted.slice(offset, offset + limit).map(publicUser));
    }
    if (method === 'POST') {
      const b = bodyObject(body);
      checkKnownKeys(b, ['email', 'password', 'first_name', 'last_name', 'role_id']);
      const email = strField(b, 'email', true)!.trim();
      if (!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(email)) fail(422, 'validation_error', 'email is not valid');
      if (state.users.some((u) => u.email.toLowerCase() === email.toLowerCase())) fail(409, 'user_exists', 'a user with this email already exists');
      const password = strField(b, 'password');
      if (password !== undefined && password.length < 8) fail(422, 'weak_password', 'password must be at least 8 characters');
      const roleId = b.role_id == null ? null : strField(b, 'role_id')!;
      if (roleId && !state.roles.some((r) => r.id === roleId)) fail(422, 'validation_error', 'unknown role_id');
      const stamp = nowIso();
      const user: MockAccount = {
        id: uuid(),
        email,
        password: password ?? null,
        first_name: strField(b, 'first_name') ?? null,
        last_name: strField(b, 'last_name') ?? null,
        status: password === undefined ? 'invited' : 'active',
        role_id: roleId,
        created_at: stamp,
        updated_at: stamp,
        last_login_at: null
      };
      state.users.push(user);
      return data(201, publicUser(user));
    }
    return null;
  }

  const user = state.users.find((u) => u.id === id) ?? fail(404, 'not_found', 'user not found');
  if (method === 'GET') return data(200, publicUser(user));
  if (method === 'PATCH') {
    const b = bodyObject(body);
    checkKnownKeys(b, ['email', 'first_name', 'last_name', 'role_id', 'status', 'password']);
    if (b.email !== undefined) {
      const email = strField(b, 'email')!.trim();
      if (!/^[^@\s]+@[^@\s]+\.[^@\s]+$/.test(email)) fail(422, 'validation_error', 'email is not valid');
      if (state.users.some((u) => u !== user && u.email.toLowerCase() === email.toLowerCase())) fail(409, 'user_exists', 'a user with this email already exists');
      user.email = email;
    }
    if ('first_name' in b) user.first_name = b.first_name === null ? null : (strField(b, 'first_name') ?? null);
    if ('last_name' in b) user.last_name = b.last_name === null ? null : (strField(b, 'last_name') ?? null);
    if ('role_id' in b) {
      const rid = b.role_id === null ? null : strField(b, 'role_id')!;
      if (rid && !state.roles.some((r) => r.id === rid)) fail(422, 'validation_error', 'unknown role_id');
      user.role_id = rid;
    }
    if (b.status !== undefined) {
      if (b.status !== 'active' && b.status !== 'suspended') fail(422, 'validation_error', 'status must be active or suspended');
      user.status = b.status as 'active' | 'suspended';
      if (b.status === 'suspended') revokeSessionsOf(user.id);
    }
    if (b.password !== undefined) {
      const pw = strField(b, 'password')!;
      if (pw.length < 8) fail(422, 'weak_password', 'password must be at least 8 characters');
      user.password = pw;
      if (user.status === 'invited') user.status = 'active';
      revokeSessionsOf(user.id);
    }
    user.updated_at = nowIso();
    return data(200, publicUser(user));
  }
  if (method === 'DELETE') {
    state.users = state.users.filter((u) => u !== user);
    state.tokens = state.tokens.filter((t) => t.user_id !== user.id);
    const gone = new Set(state.agents.filter((a) => a.owner_user_id === user.id).map((a) => a.id));
    state.agents = state.agents.filter((a) => !gone.has(a.id));
    state.agentTokens = state.agentTokens.filter((t) => !gone.has(t.agent_id));
    revokeSessionsOf(user.id);
    return noContent();
  }
  return null;
}

function publicToken(t: StoredToken): ApiToken {
  const { secret, ...rest } = t;
  void secret;
  return rest;
}

function handleTokens(method: string, path: string, query: URLSearchParams, body: unknown, p: Principal): Response | null {
  const m = /^\/tokens(?:\/([^/]+))?$/.exec(path);
  if (!m) return null;
  const admin = requireAdmin(p);
  const id = m[1] ? decodeURIComponent(m[1]) : null;
  if (!id) {
    if (method === 'GET') {
      const userId = query.get('user_id') ?? admin.user.id;
      const list = state.tokens.filter((t) => t.user_id === userId).sort((a, b) => b.created_at.localeCompare(a.created_at));
      return data(200, list.map(publicToken));
    }
    if (method === 'POST') {
      const b = bodyObject(body);
      checkKnownKeys(b, ['name', 'user_id', 'expires_at']);
      const name = strField(b, 'name', true)!.trim();
      if (!name) fail(422, 'validation_error', 'name must not be empty');
      const userId = strField(b, 'user_id') ?? admin.user.id;
      if (!state.users.some((u) => u.id === userId)) fail(404, 'not_found', 'user not found');
      const expires = strField(b, 'expires_at');
      if (expires !== undefined && (Number.isNaN(Date.parse(expires)) || Date.parse(expires) <= Date.now())) {
        fail(422, 'validation_error', 'expires_at must be a future RFC 3339 timestamp');
      }
      const random = randomToken(40);
      const token: StoredToken = {
        id: uuid(),
        user_id: userId,
        name,
        prefix: random.slice(0, 8),
        created_at: nowIso(),
        expires_at: expires ? new Date(Date.parse(expires)).toISOString() : null,
        last_used_at: null,
        revoked_at: null,
        secret: `contentera_pat_${random}`
      };
      state.tokens.push(token);
      return data(201, { ...publicToken(token), token: token.secret });
    }
    return null;
  }
  const token = state.tokens.find((t) => t.id === id) ?? fail(404, 'not_found', 'token not found');
  if (method === 'DELETE') {
    token.revoked_at ??= nowIso();
    return noContent();
  }
  return null;
}

/* ----------------------------------------------------------------------- agents */

const AGENT_TOKEN_TTL_MS = 24 * 3_600_000;

function publicAgentToken(t: StoredAgentToken): AgentToken {
  const { secret, ...rest } = t;
  void secret;
  return rest;
}

function nullableInt(b: Record<string, unknown>, key: string): number | null | undefined {
  const v = b[key];
  if (v === undefined || v === null) return v as null | undefined;
  if (typeof v !== 'number' || !Number.isInteger(v) || v < 0) fail(422, 'invalid_input', `${key} must be a non-negative integer`);
  return v as number;
}

/** Validates and applies agent fields shared by create and update. */
function applyAgentFields(agent: Agent, b: Record<string, unknown>): void {
  if (b.name !== undefined) {
    const name = strField(b, 'name')!.trim();
    if (!name || name.length > 100) fail(422, 'invalid_input', 'agent name must be 1 to 100 characters');
    agent.name = name;
  }
  if (b.description !== undefined) agent.description = strField(b, 'description')!.trim();
  if (b.owner_user_id !== undefined) {
    const owner = strField(b, 'owner_user_id')!;
    if (!state.users.some((u) => u.id === owner)) fail(404, 'not_found', 'user not found');
    agent.owner_user_id = owner;
  }
  if (b.autonomy_level !== undefined) {
    const level = strField(b, 'autonomy_level')!;
    if (!(AUTONOMY_LEVELS as readonly string[]).includes(level)) fail(422, 'validation_error', `unknown autonomy level '${level}'`);
    agent.autonomy_level = level as Agent['autonomy_level'];
  }
  if (b.status !== undefined) {
    if (b.status !== 'active' && b.status !== 'paused') fail(422, 'validation_error', 'status must be active or paused');
    agent.status = b.status as Agent['status'];
  }
  if ('cap_role_id' in b) {
    const cap = b.cap_role_id === null ? null : strField(b, 'cap_role_id')!;
    if (cap && !state.roles.some((r) => r.id === cap)) fail(404, 'not_found', 'role not found');
    agent.cap_role_id = cap;
  }
  const runs = nullableInt(b, 'max_runs_per_day');
  if (runs !== undefined) agent.max_runs_per_day = runs;
  const toks = nullableInt(b, 'max_tokens_per_day');
  if (toks !== undefined) agent.max_tokens_per_day = toks;
  const calls = nullableInt(b, 'max_tool_calls_per_day');
  if (calls !== undefined) agent.max_tool_calls_per_day = calls;
}

const AGENT_KEYS = ['name', 'description', 'owner_user_id', 'autonomy_level', 'cap_role_id', 'max_runs_per_day', 'max_tokens_per_day', 'max_tool_calls_per_day', 'capability_scope'];

/** An agent with today's counters next to its budgets. */
function withUsage(agent: Agent): Agent {
  const u = state.engine.usageOf(agent.id);
  return {
    ...agent,
    usage: { day: u.day, resets_at: state.engine.resetsAt(), proposals: u.proposals, tool_calls: u.tool_calls, proposals_denied: u.proposals_denied, tool_calls_denied: u.tool_calls_denied }
  };
}

function handleAgents(method: string, path: string, body: unknown, p: Principal): Response | null {
  const m = /^\/agents(?:\/([^/]+)(?:\/(pause|resume|tokens)(?:\/([^/]+))?)?)?$/.exec(path);
  if (!m) return null;
  if (method === 'GET' && path === '/agents/mine') {
    const me = requireUser(p);
    if (me.agent) fail(403, 'forbidden', 'an agent cannot list agents');
    return data(200, state.agents.filter((a) => a.owner_user_id === me.user.id).map(withUsage));
  }
  const admin = requireAdmin(p);
  const id = m[1] ? decodeURIComponent(m[1]) : null;
  const sub = m[2] ?? null;
  const tokenId = m[3] ? decodeURIComponent(m[3]) : null;
  if (!id) {
    if (method === 'GET') return data(200, [...state.agents].sort((a, b) => a.name.toLowerCase().localeCompare(b.name.toLowerCase())).map(withUsage));
    if (method === 'POST') {
      const b = bodyObject(body);
      checkKnownKeys(b, AGENT_KEYS);
      strField(b, 'name', true);
      const stamp = nowIso();
      const agent: Agent = {
        id: uuid(),
        name: '',
        description: '',
        owner_user_id: admin.user.id,
        status: 'active',
        autonomy_level: 'draft',
        cap_role_id: null,
        max_runs_per_day: null,
        max_tokens_per_day: null,
        max_tool_calls_per_day: null,
        created_at: stamp,
        updated_at: stamp
      };
      applyAgentFields(agent, b);
      state.agents.push(agent);
      return data(201, withUsage(agent));
    }
    return null;
  }
  const agent = state.agents.find((a) => a.id === id) ?? fail(404, 'not_found', 'agent not found');
  if (sub === null) {
    if (method === 'GET') return data(200, withUsage(agent));
    if (method === 'PATCH') {
      const b = bodyObject(body);
      checkKnownKeys(b, [...AGENT_KEYS, 'status']);
      if (Object.keys(b).length === 0) fail(400, 'invalid_operation', 'nothing to update');
      applyAgentFields(agent, b);
      agent.updated_at = nowIso();
      return data(200, withUsage(agent));
    }
    if (method === 'DELETE') {
      state.agents = state.agents.filter((a) => a !== agent);
      state.agentTokens = state.agentTokens.filter((t) => t.agent_id !== agent.id);
      return noContent();
    }
    return null;
  }
  if ((sub === 'pause' || sub === 'resume') && method === 'POST' && !tokenId) {
    agent.status = sub === 'pause' ? 'paused' : 'active';
    agent.updated_at = nowIso();
    return data(200, withUsage(agent));
  }
  if (sub !== 'tokens') return null;
  if (!tokenId) {
    if (method === 'GET') {
      const list = state.agentTokens.filter((t) => t.agent_id === agent.id).sort((a, b) => b.created_at.localeCompare(a.created_at));
      return data(200, list.map(publicAgentToken));
    }
    if (method === 'POST') {
      const b = bodyObject(body);
      checkKnownKeys(b, ['name', 'expires_at']);
      const name = strField(b, 'name', true)!.trim();
      if (!name) fail(422, 'invalid_input', 'token name must be 1 to 100 characters');
      const expires = strField(b, 'expires_at');
      if (expires !== undefined && (Number.isNaN(Date.parse(expires)) || Date.parse(expires) <= Date.now())) {
        fail(422, 'invalid_input', 'expiry must be in the future');
      }
      const random = randomToken(40);
      const token: StoredAgentToken = {
        id: uuid(),
        agent_id: agent.id,
        name,
        prefix: random.slice(0, 8),
        created_at: nowIso(),
        expires_at: new Date(expires ? Date.parse(expires) : Date.now() + AGENT_TOKEN_TTL_MS).toISOString(),
        last_used_at: null,
        revoked_at: null,
        secret: `contentera_agt_${random}`
      };
      state.agentTokens.push(token);
      return data(201, { ...publicAgentToken(token), token: token.secret });
    }
    return null;
  }
  const token = state.agentTokens.find((t) => t.id === tokenId && t.agent_id === agent.id) ?? fail(404, 'not_found', 'agent token not found');
  if (method === 'DELETE') {
    token.revoked_at ??= nowIso();
    return noContent();
  }
  return null;
}


/* ------------------------------------------------------------------ change sets */

/** Run engine code and turn its errors into the HTTP errors of the server. */
function engine<T>(fn: () => T): T {
  try {
    return fn();
  } catch (e) {
    if (e instanceof EngineError) throw new HttpError(e.status, e.code, e.message, e.details, e.code === 'agent_budget_exceeded' ? { 'Retry-After': '3600' } : {});
    throw e;
  }
}

function handleChangeSets(method: string, path: string, query: URLSearchParams, body: unknown, p: Principal): Response | null {
  const m = /^\/change-sets(?:\/([^/]+)(?:\/(activity|approve|reject|undo))?)?$/.exec(path);
  if (!m) return null;
  const c = callerOf(p);
  const e = state.engine;
  const id = m[1] ? decodeURIComponent(m[1]) : null;
  const sub = m[2] ?? null;
  if (!id) {
    if (method === 'GET') {
      const status = query.get('status');
      const risk = query.get('risk');
      if (risk && !['instant', 'rewrite', 'destructive', 'code'].includes(risk)) fail(400, 'invalid_request', `unknown risk class '${risk}'`);
      return data(200, e.list(c, { status, risk, author: query.get('author'), agent: query.get('agent'), limit: Number(query.get('limit') ?? 50) }));
    }
    if (method === 'POST') {
      const b = bodyObject(body);
      const out = engine(() =>
        e.propose(c, { title: typeof b.title === 'string' ? b.title : '', reason: typeof b.reason === 'string' ? b.reason : '', ops: (Array.isArray(b.ops) ? b.ops : []) as never })
      );
      return data(201, { change_set: out.set, plan: out.plan, decision: out.decision, applied: out.applied });
    }
    return null;
  }
  if (!sub && method === 'GET') return data(200, engine(() => e.get(id, c)));
  if (sub === 'activity' && method === 'GET') return data(200, engine(() => e.trail(id, c)));
  if (sub === 'approve' && method === 'POST') return data(200, engine(() => e.approve(id, c)));
  if (sub === 'reject' && method === 'POST') {
    const b = isObj(body) ? body : {};
    return data(200, engine(() => e.reject(id, c, typeof b.note === 'string' ? b.note : null)));
  }
  if (sub === 'undo' && method === 'POST') {
    const out = engine(() => e.undo(id, c));
    return data(201, { change_set: out.set, applied: out.applied });
  }
  return null;
}

/* -------------------------------------------------------------------------- mcp */

const MCP_TOOLS = [
  { name: 'describe_collection', description: 'Describe one collection: its fields and types.', inputSchema: { type: 'object', properties: { collection: { type: 'string' } }, required: ['collection'] } },
  { name: 'propose_changes', description: 'Propose a change set (schema or content changes) for a person to review.', inputSchema: { type: 'object', properties: { title: { type: 'string' }, reason: { type: 'string' }, ops: { type: 'array' } }, required: ['title', 'ops'] } },
  { name: 'get_change_set', description: 'Read one change set the agent may see.', inputSchema: { type: 'object', properties: { id: { type: 'string' } }, required: ['id'] } },
  { name: 'list_change_sets', description: "List the agent's own change sets.", inputSchema: { type: 'object', properties: { status: { type: 'string' }, limit: { type: 'number' } } } }
];

const rpcResult = (id: unknown, result: unknown) => json(200, { jsonrpc: '2.0', id, result });


function handleMcp(method: string, path: string, body: unknown, p: Principal): Response | null {
  if (path !== '/mcp') return null;
  state.requests++;
  if (method !== 'POST') return json(405, errorBody('method_not_allowed', 'the MCP endpoint takes POST requests'));
  const me = requireUser(p);
  const b = isObj(body) ? body : {};
  const id = b.id ?? null;
  const params = isObj(b.params) ? b.params : {};
  const answer = (res: Response) => res;
  const fromTool = (run: () => unknown): Response => {
    const start = performance.now();
    const record = (outcome: string) => {
      state.calls.unshift({ at: new Date().toISOString(), summary: {
        capability: String(params.name), outcome, duration_ms: Math.round(performance.now() - start)
      } });
      if (state.calls.length > 100) state.calls.pop();
    };
    try {
      const value = run();
      record('ok');
      return json(200, { jsonrpc: '2.0', id, result: { content: [{ type: 'text', text: JSON.stringify(value) }], structuredContent: value, isError: false } });
    } catch (err) {
      const he = err instanceof EngineError ? err : err instanceof HttpError ? err : null;
      if (!he) throw err;
      record(he.code);
      const error = { code: he.code, message: he.message, status: he.status, ...(he.details === undefined ? {} : { details: he.details }) };
      return json(200, { jsonrpc: '2.0', id, result: { content: [{ type: 'text', text: JSON.stringify({ error }) }], structuredContent: { error }, isError: true } });
    }
  };
  switch (b.method) {
    case 'initialize':
      return answer(rpcResult(id, { protocolVersion: '2025-11-25', capabilities: { tools: {} }, serverInfo: { name: 'contentera-mock', version: '0' } }));
    case 'tools/list':
      return answer(rpcResult(id, { tools: MCP_TOOLS }));
    case 'tools/call': {
      const name = String(params.name ?? '');
      const args = isObj(params.arguments) ? params.arguments : {};
      if (!MCP_TOOLS.some((t) => t.name === name)) return answer(json(200, { jsonrpc: '2.0', id, error: { code: -32602, message: `unknown tool '${name}'` } }));
      const c = callerOf(me);
      return fromTool(() => {
        if (c.agent) state.engine.consume(c.agent, 'tool_calls');
        switch (name) {
          case 'describe_collection': {
            const col = state.collections.find((x) => x.name === args.collection);
            if (!col) throw new EngineError(404, 'not_found', `collection '${String(args.collection)}' not found`);
            try {
              scopeFor(me, col.name, 'read');
            } catch (err) {
              if (err instanceof HttpError) throw new EngineError(403, 'forbidden', `no read access to '${col.name}'`);
              throw err;
            }
            return { name: col.name, fields: [...SYSTEM_FIELDS.map((n) => ({ name: n, system: true })), ...col.fields.map((f) => ({ name: f.name, type: f.type, nullable: f.nullable, unique: f.unique }))] };
          }
          case 'propose_changes': {
            const out = state.engine.propose(c, { title: String(args.title ?? ''), reason: String(args.reason ?? ''), ops: (Array.isArray(args.ops) ? args.ops : []) as never });
            return {
              id: out.set.id,
              status: out.set.status,
              risk: out.plan.risk,
              applied: out.applied,
              decision: out.decision,
              next_step: out.applied
                ? 'Applied: the change is live. A person can undo it.'
                : out.set.status === 'proposed'
                  ? `Not applied yet: a person must approve change set ${out.set.id} in Contentera before anything changes. Tell the user, and check back with get_change_set.`
                  : 'Refused: nothing was changed. Fix the problems in decision.reasons and propose again.',
              plan: out.plan,
              change_set: { id: out.set.id, title: out.set.title, status: out.set.status, risk: out.set.risk }
            };
          }
          case 'get_change_set': {
            const set = state.engine.get(String(args.id ?? ''), c);
            return { change_set: { id: set.id, title: set.title, status: set.status, risk: set.risk, applied_at: set.applied_at }, decision: set.decision, plan: set.plan };
          }
          default:
            return { change_sets: state.engine.list(c, { status: typeof args.status === 'string' ? args.status : null, limit: typeof args.limit === 'number' ? args.limit : 20 }).map((s) => ({ id: s.id, title: s.title, status: s.status, risk: s.risk })) };
        }
      });
    }
    default:
      return answer(json(200, { jsonrpc: '2.0', id, error: { code: -32601, message: `method not found: ${String(b.method)}` } }));
  }
}

/* ----------------------------------------------------------------------- router */

function readBody(init?: RequestInit): unknown {
  if (typeof init?.body !== 'string' || init.body === '') return undefined;
  try {
    return JSON.parse(init.body);
  } catch {
    return fail(400, 'invalid_request', 'request body is not valid JSON');
  }
}

function monitoring(method: string, path: string, query: URLSearchParams, body: unknown): Response {
  const m = state.monitoring;
  const range = (query.get('range') ?? '24h') as RangeName;
  if (!['1h', '24h', '7d'].includes(range)) return fail(400, 'invalid_request', 'range must be 1h, 24h or 7d');
  if (method === 'GET' && path === '/monitoring/health') return data(200, m.health(range, state.calls));
  if (method === 'GET' && path === '/monitoring/metrics') return data(200, m.metrics(range, query.get('area')));
  if (method === 'GET' && path === '/monitoring/logs') return json(200, m.logs(query));
  if (path === '/monitoring/alerts') {
    if (method === 'GET') return data(200, { rules: m.rules, events: m.events() });
    if (method === 'POST') return data(201, m.addRule(bodyObject(body) as unknown as NewRule, uuid(), fail));
  }
  const rule = m.rules.find((r) => path === `/monitoring/alerts/${r.id}`);
  if (rule && method === 'PATCH') return data(200, Object.assign(rule, bodyObject(body)));
  if (rule && method === 'DELETE') {
    m.rules = m.rules.filter((r) => r !== rule);
    return noContent();
  }
  return fail(404, 'not_found', 'not found');
}

function backups(method: string, path: string, body: unknown): Response {
  const b = state.backups;
  if (path === '/backups' && method === 'GET') return data(200, b.view());
  if (path === '/backups' && method === 'POST') return data(202, b.ask('backup', null, fail));
  if (path === '/backups/plan' && method === 'PUT') return data(200, Object.assign(b.plan, bodyObject(body)));
  const [, , name = '', step] = path.split('/');
  if (method === 'DELETE' && !step) return data(202, b.ask('delete', name, fail));
  if (method === 'POST' && (step === 'check' || step === 'restore')) return data(202, b.ask(step, name, fail));
  return fail(404, 'not_found', 'not found');
}

function handle(method: string, url: URL, init?: RequestInit): Response {
  const path = url.pathname.replace(/\/+$/, '') || '/';
  const query = url.searchParams;
  const headers = new Headers(init?.headers);

  if (method === 'GET' && path === '/metrics') {
    return new Response(`contentera_mcp_requests_total{node="${state.nodeId}"} ${state.requests}\n`);
  }
  if (method === 'GET' && path === '/health') return json(200, { status: 'ok' });
  if (method === 'GET' && path === '/ready') return json(200, { status: 'ready', node_id: state.nodeId, version: state.version });

  const body = readBody(init);

  if (method === 'POST' && path === '/auth/login') return login(body);
  if (method === 'POST' && path === '/auth/refresh') return refresh(body);
  if (method === 'POST' && path === '/auth/logout') return logout(body);

  const p = authenticate(headers);

  if (method === 'GET' && path === '/activity') {
    requireAdmin(p);
    const since = query.get('since') ?? '';
    const until = query.get('until') ?? '9999';
    if (query.get('action') === 'capability.invoke') {
      return data(200, state.calls.filter((c) => c.at >= since && c.at < until));
    }
    if (query.get('action') === null) {
      const kind = query.get('actor_kind');
      const offset = Number(query.get('offset') ?? 0);
      return data(200, activity(state.calls)
        .filter((a) => a.at >= since && a.at < until && (!kind || a.actor.kind === kind))
        .slice(offset, offset + Number(query.get('limit') ?? 100)));
    }
    const count = state.engine.list(callerOf(p), { limit: Infinity }).filter((s) =>
      s.author.kind === 'agent' && s.created_at >= since && s.created_at < until).length;
    return data(200, [], { total_count: count });
  }

  if (path === '/backups' || path.startsWith('/backups/')) {
    requireAdmin(p);
    return backups(method, path, body);
  }

  if (path.startsWith('/ai/') && path !== '/ai/models') {
    requireAdmin(p);
    const answer = state.ai.handle(method, path, method === 'GET' || body === undefined ? {} : bodyObject(body), fail);
    return answer === undefined ? noContent() : data(method === 'POST' && path === '/ai/connections' ? 201 : 200, answer);
  }

  if (path.startsWith('/monitoring/')) {
    requireAdmin(p);
    return monitoring(method, path, query, body);
  }

  if (path.startsWith('/omni/')) {
    requireAdmin(p);
    if (method === 'GET' && path === '/omni/clicks') {
      return data(200,{enabled:true,report:{total:0,links:0,channels:[],posts:[]}});
    }
    if (method === 'GET' && path === '/omni/status') {
      return data(200, { custom_http: true, channels_needing_attention: 0, access: { channels: true, create_channels: true, update_channels: true, posts: true, create_posts: true, publish: true } });
    }
    if (method === 'GET' && path === '/omni/integrations') {
      return data(200, Object.entries({ telegram: 4096, facebook: 63206, mastodon: 500, linkedin: 3000,
        x: 280, zalo: 2000, youtube: 5000, tiktok: 2200, custom_http: 20000 }).map(([kind,max_text]) => ({
          kind, max_text, max_caption: kind === 'telegram' ? 1024 : max_text,
          can_delete: ['telegram','facebook','mastodon'].includes(kind)
        })));
    }
    if (method === 'GET' && path === '/omni/channels') {
      const offset = Number(query.get('offset') ?? 0);
      return data(200, state.channels.slice(offset, offset + 100));
    }
    if (method === 'POST' && (path === '/omni/integrations/test' || path === '/omni/channels')) {
      const {name, kind, config} = bodyObject(body);
      if (path.endsWith('/test')) return data(200, { connected: true });
      const row = {id:uuid(), name, kind, config, status:'active'};
      state.channels.push(row);
      return data(201, row);
    }
    const [, , resource, id, action] = path.split('/');
    if (resource === 'channels' && method === 'PATCH') {
      const channel = state.channels.find(c => c.id === id) ?? fail(404, 'not_found', 'Channel missing');
      const patch = bodyObject(body);
      if (patch.status) channel.status = patch.status;
      return data(200, channel);
    }
    if (resource === 'posts') {
      if (!id && method === 'GET') {
        const start = Number(query.get('offset') ?? 0);
        return data(200, state.posts.filter(p => !query.get('status') || p.status === query.get('status'))
          .slice(start, start + Number(query.get('limit') ?? 50)));
      }
      if (!id && method === 'POST') {
        const post = { ...bodyObject(body), id: uuid(), created_at: nowIso(), status: 'pending_approval', deliveries: [] } as unknown as Detail;
        if (!post.body?.trim() || !post.channel_ids?.length) fail(422, 'invalid_value', 'Choose channels and enter a message');
        state.posts.unshift(post);
        return data(201, post);
      }
      const post = state.posts.find(p => p.id === id) ?? fail(404, 'not_found', 'Post missing');
      if (method === 'PATCH' || action === 'approve' || action === 'reject') {
        if (post.status !== 'pending_approval') fail(409, 'conflict', 'Post already reviewed');
        const input = bodyObject(body);
        if (method === 'PATCH') Object.assign(post, input);
        else {
          post.decision_note = String(input.note ?? '');
          post.status = action === 'approve' ? 'approved' : 'rejected';
          if (action === 'approve') post.deliveries = post.channel_ids.map(channel_id => ({
            id: uuid(), channel_id, state: 'queued', attempt: 0
          }));
        }
      }
      if (action === 'cancel') {
        post.status = 'cancelled';
        for (const d of post.deliveries) if (d.state === 'queued') d.state = 'cancelled';
      }
      if (action === 'schedule') post.publish_at = bodyObject(body).publish_at as string | undefined;
      for (const delivery of post.deliveries) {
        if (delivery.state !== 'queued') continue;
        delivery.next_attempt_at = post.publish_at;
        if (!post.publish_at || Date.parse(post.publish_at) <= Date.now()) {
          delivery.state = 'sent';
          delivery.attempt++;
        }
      }
      return data(200, post);
    }
    if (resource === 'deliveries') {
      const delivery: Delivery = state.posts.flatMap(p => p.deliveries).find(d => d.id === id) ?? fail(404, 'not_found', 'Delivery missing');
      if (action === 'cancel') delivery.state = 'cancelled';
      if (action === 'unpublish') delivery.unpublished_at = nowIso();
      if (action === 'retry') delivery.state = 'queued';
      return data(200, { ...delivery, attempts: delivery.attempt ? [
        { attempt: delivery.attempt, outcome: 'sent', node: state.nodeId, started_at: nowIso() }
      ] : [] });
    }
    if (method === 'POST' && path.endsWith('/validate')) {
      const row = state.channels.find((c) => c.id === path.split('/')[3]);
      return row ? data(200, row) : fail(404, 'not_found', 'Channel missing');
    }
  }

  const res =
    handleSchema(method, path, query, body, p) ??
    handleWorkflow(method, path, query, body, p) ??
    handleItems(method, path, query, body, p) ??
    handleUsers(method, path, query, body, p) ??
    (path.startsWith('/roles') ? (requireAdmin(p), handleRoles(method, path, body)) : null) ??
    handleTokens(method, path, query, body, p) ??
    handleAgents(method, path, body, p) ??
    handleChangeSets(method, path, query, body, p) ??
    handleMcp(method, path, body, p);
  return res ?? fail(404, 'not_found', `no route for ${method} ${path}`);
}

/** fetch-compatible entry point. */
export async function fakeBackendFetch(input: string, init?: RequestInit): Promise<Response> {
  if (config.latencyMs > 0) await new Promise((r) => setTimeout(r, config.latencyMs));
  try {
    return handle((init?.method ?? 'GET').toUpperCase(), new URL(input), init);
  } catch (e) {
    if (e instanceof HttpError) return json(e.status, errorBody(e.code, e.message, e.details), e.headers);
    if (e instanceof QueryError) return json(e.status, errorBody(e.code, e.message, e.details));
    return json(500, errorBody('internal_error', 'internal error'));
  }
}
