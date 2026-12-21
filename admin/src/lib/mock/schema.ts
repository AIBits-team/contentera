/** Migration planning of the mock backend (the phase 0 `operations` of a change response). */
import {
  FIELD_TYPES,
  WORKFLOW_FIELDS,
  type Collection,
  type CollectionMode,
  type Field,
  type FieldType,
  type OnDeleteRule,
  type PlanClass,
  type Relation,
  type RelationKind
} from '../api/types';

export interface MockOperation {
  kind: string;
  class: PlanClass;
  description: string;
  sql: string[];
}

const SQL_TYPES: Record<FieldType, string> = {
  string: 'varchar(255)',
  text: 'text',
  integer: 'integer',
  bigint: 'bigint',
  boolean: 'boolean',
  decimal: 'numeric',
  timestamp: 'timestamptz',
  uuid: 'uuid',
  json: 'jsonb'
};

export const IDENT = /^[a-z][a-z0-9_]{0,62}$/;
export const COLLECTION_IDENT = /^[a-z][a-z0-9_]{0,60}$/;
const RESERVED = new Set(['id', 'created_at', 'updated_at', 'select', 'table', 'order', 'user', 'group']);

export const q = (name: string) => `"${name}"`;
export const table = (collection: string) => q(`c_${collection}`);

function literal(v: unknown): string {
  return typeof v === 'string' ? `'${v.replace(/'/g, "''")}'` : JSON.stringify(v);
}

function columnSql(f: Field): string {
  return (
    `${q(f.name)} ${SQL_TYPES[f.type]}` +
    `${f.nullable ? '' : ' NOT NULL'}` +
    `${f.default !== null && f.default !== undefined ? ` DEFAULT ${literal(f.default)}` : ''}`
  );
}

export function validateField(f: Field): string | null {
  if (!IDENT.test(f.name)) return `invalid field name '${f.name}': must match [a-z][a-z0-9_]{0,62}`;
  if (RESERVED.has(f.name)) return `field name '${f.name}' is reserved`;
  if (!(FIELD_TYPES as readonly string[]).includes(f.type)) return `unknown field type '${String(f.type)}'`;
  return null;
}

/** An annotation as the server stores it: trimmed, empty means absent. */
export function annotation(raw: unknown): string | undefined {
  return typeof raw === 'string' && raw.trim() !== '' ? raw.trim() : undefined;
}

export function normaliseField(raw: Record<string, unknown>): Field {
  const f: Field = {
    name: String(raw.name ?? ''),
    type: raw.type as FieldType,
    nullable: raw.nullable === undefined ? true : raw.nullable === true,
    unique: raw.unique === true,
    default: raw.default ?? null
  };
  const description = annotation(raw.description);
  const hint = annotation(raw.agent_hint);
  if (description) f.description = description;
  if (hint) f.agent_hint = hint;
  // The server serialises `storage` only when it is `flex` (ADR-023).
  if (raw.storage === 'flex') f.storage = 'flex';
  return f;
}

/** `storage` as the server parses it; the default (`typed`) is not sent. */
export function storageError(raw: unknown): string | null {
  if (raw === undefined || raw === 'typed' || raw === 'flex') return null;
  return `unknown field storage '${String(raw)}' (expected 'typed' or 'flex')`;
}

export function isFlexField(f: Field): boolean {
  return f.storage === 'flex';
}

export function hasFlexPart(mode: CollectionMode | undefined): boolean {
  return mode === 'flex' || mode === 'hybrid';
}

const op = (kind: string, cls: PlanClass, description: string, ...sql: string[]): MockOperation => ({
  kind,
  class: cls,
  description,
  sql
});

export function workflowFields(): Field[] {
  return WORKFLOW_FIELDS.map((name) => normaliseField(name === 'status'
    ? { name, type: 'string', nullable: false, default: 'draft' }
    : { name, type: 'timestamp' }));
}

export function statusIndex(name: string, cls: PlanClass): MockOperation {
  return op('add_index', cls, `index on c_${name}.status`,
    `CREATE INDEX ${q(`c_${name}_status_idx`)} ON ${table(name)} ("status")`);
}

export function planWorkflow(name: string, enable: boolean): MockOperation[] {
  if (!enable) return WORKFLOW_FIELDS.flatMap((field) => planDropField(name, field));
  const operations = workflowFields().flatMap((f) =>
    planAddField(name, f.name === 'status' ? { ...f, default: 'published' } : f));
  operations.push(op('set_default', 'instant', 'Default new items to draft',
    `ALTER TABLE ${table(name)} ALTER COLUMN "status" SET DEFAULT 'draft'`), statusIndex(name, 'rewrite'));
  return operations;
}

export function planCreate(name: string, fields: Field[]): MockOperation[] {
  const t = table(name);
  const plan = [
    op(
      'create_table',
      'instant',
      `create table c_${name}`,
      `CREATE TABLE ${t} (\n  "id" uuid PRIMARY KEY DEFAULT gen_random_uuid(),\n  "created_at" timestamptz NOT NULL DEFAULT now(),\n  "updated_at" timestamptz NOT NULL DEFAULT now()${fields.map((f) => `,\n  ${columnSql(f)}`).join('')}\n)`
    )
  ];
  for (const f of fields.filter((x) => x.unique)) {
    plan.push(op('add_index', 'instant', `unique index on c_${name}.${f.name}`, `CREATE UNIQUE INDEX ${q(`c_${name}_${f.name}_key`)} ON ${t} (${q(f.name)})`));
  }
  // Dev helpers to try the confirmation flow without a real table of data.
  if (name.startsWith('demo_rewrite_')) {
    plan.push(op('alter_column_type', 'rewrite', 'demo: rewrite the table', `ALTER TABLE ${t} SET (fillfactor = 70)`, `VACUUM FULL ${t}`));
  }
  if (name.startsWith('demo_destructive_')) {
    plan.push(op('drop_column', 'destructive', 'demo: drop a legacy column', `ALTER TABLE ${t} DROP COLUMN "legacy"`));
  }
  return plan;
}

export function planAddField(collection: string, f: Field): MockOperation[] {
  const t = table(collection);
  // NOT NULL without a default cannot be added to a table that has rows: classed rewrite.
  const rewrite = !f.nullable && (f.default === null || f.default === undefined);
  const plan = [op('add_column', rewrite ? 'rewrite' : 'instant', `add column c_${collection}.${f.name}`, `ALTER TABLE ${t} ADD COLUMN ${columnSql(f)}`)];
  if (f.unique) plan.push(op('add_index', 'rewrite', `unique index on c_${collection}.${f.name}`, `CREATE UNIQUE INDEX ${q(`c_${collection}_${f.name}_key`)} ON ${t} (${q(f.name)})`));
  return plan;
}

export function planPatchField(collection: string, old: Field, next: Field): MockOperation[] {
  const t = table(collection);
  const plan: MockOperation[] = [];
  if (old.name !== next.name) {
    plan.push(op('rename_column', 'instant', `rename column c_${collection}.${old.name} to ${next.name}`, `ALTER TABLE ${t} RENAME COLUMN ${q(old.name)} TO ${q(next.name)}`));
  }
  if (old.type !== next.type) {
    plan.push(op('alter_column_type', 'rewrite', `change type of ${next.name} to ${next.type}`, `ALTER TABLE ${t} ALTER COLUMN ${q(next.name)} TYPE ${SQL_TYPES[next.type]} USING ${q(next.name)}::${SQL_TYPES[next.type]}`));
  }
  if (old.nullable !== next.nullable) {
    plan.push(
      next.nullable
        ? op('drop_not_null', 'instant', `drop NOT NULL on ${next.name}`, `ALTER TABLE ${t} ALTER COLUMN ${q(next.name)} DROP NOT NULL`)
        : op('set_not_null', 'rewrite', `set NOT NULL on ${next.name}`, `ALTER TABLE ${t} ALTER COLUMN ${q(next.name)} SET NOT NULL`)
    );
  }
  if (old.unique !== next.unique) {
    plan.push(
      next.unique
        ? op('add_index', 'rewrite', `unique index on ${next.name}`, `CREATE UNIQUE INDEX ${q(`c_${collection}_${next.name}_key`)} ON ${t} (${q(next.name)})`)
        : op('drop_index', 'instant', `drop unique index on ${next.name}`, `DROP INDEX ${q(`c_${collection}_${old.name}_key`)}`)
    );
  }
  if (JSON.stringify(old.default) !== JSON.stringify(next.default)) {
    plan.push(
      next.default === null || next.default === undefined
        ? op('set_default', 'instant', `drop default of ${next.name}`, `ALTER TABLE ${t} ALTER COLUMN ${q(next.name)} DROP DEFAULT`)
        : op('set_default', 'instant', `set default of ${next.name}`, `ALTER TABLE ${t} ALTER COLUMN ${q(next.name)} SET DEFAULT ${literal(next.default)}`)
    );
  }
  return plan;
}

export function planDropField(collection: string, name: string): MockOperation[] {
  return [op('drop_column', 'destructive', `drop column c_${collection}.${name}`, `ALTER TABLE ${table(collection)} DROP COLUMN ${q(name)}`)];
}

export function planDropCollection(collection: string): MockOperation[] {
  return [op('drop_table', 'destructive', `drop table c_${collection}`, `DROP TABLE ${table(collection)}`)];
}


/* --------------------------------------------------------- relations (ADR-019) */

const SYSTEM_COLUMNS = new Set(['id', 'created_at', 'updated_at']);
export const RELATION_IDENT = /^[a-z][a-z0-9_]{0,59}$/;

export function defaultOnDelete(kind: RelationKind): OnDeleteRule {
  return kind === 'many_to_one' ? 'restrict' : 'cascade';
}

export function junctionName(source: string, relation: string): string {
  return `j_${source}__${relation}`;
}

/** The field a relation's value is written under, or null when it has no column. */
export function keyField(r: Pick<Relation, 'name' | 'kind'>): string | null {
  return r.kind === 'many_to_one' ? `${r.name}_id` : null;
}

/** The managed key field a many-to-one adds to its collection. */
export function keyFieldDef(r: Relation): Field {
  return normaliseField({ name: `${r.name}_id`, type: 'uuid', nullable: !r.required });
}

/** The relation that owns this field of the collection, if any. */
export function managedField(c: Collection, name: string): Relation | null {
  return (c.relations ?? []).find((r) => keyField(r) === name) ?? null;
}

/** Is this name already the inverse side of a relation pointing at the collection? */
export function inverseOn(target: Collection, name: string, collections: readonly Collection[]): boolean {
  return collections.some((c) => (c.relations ?? []).some((r) => r.target === target.name && r.inverse === name));
}

/** A relation definition as the server stores it: defaults filled in, annotations trimmed. */
export function normaliseRelation(raw: Record<string, unknown>): Relation {
  const kind = raw.kind as RelationKind;
  const r: Relation = {
    name: String(raw.name ?? ''),
    kind,
    target: String(raw.target ?? ''),
    on_delete: (raw.on_delete as OnDeleteRule | undefined) ?? defaultOnDelete(kind),
    required: raw.required === true
  };
  const inverse = annotation(raw.inverse);
  if (inverse) r.inverse = inverse;
  const description = annotation(raw.description);
  if (description) r.description = description;
  const hint = annotation(raw.agent_hint);
  if (hint) r.agent_hint = hint;
  return r;
}

const isTyped = (c: Collection) => (c.mode ?? 'typed') === 'typed';

export interface RelationCheck {
  /** The collection the relation is declared on; null while it is being created. */
  source: Collection | null;
  /** Name of the source, for the messages and for a relation to itself. */
  sourceName: string;
  /** The fields the source has, to catch a name clash. */
  fields: readonly Field[];
  collections: readonly Collection[];
  /** The other relations of the source. */
  existing?: readonly Relation[];
}

/** Why this relation cannot be saved, or null when it can. */
export function validateRelation(r: Relation, check: RelationCheck): string | null {
  if (!RELATION_IDENT.test(r.name)) {
    return `invalid relation name '${r.name}': must match [a-z][a-z0-9_]{0,59}`;
  }
  if (SYSTEM_COLUMNS.has(r.name) || RESERVED.has(r.name)) return `relation name '${r.name}' is reserved`;
  if (r.kind !== 'many_to_one' && r.kind !== 'many_to_many') return `unknown relation kind '${String(r.kind)}'`;
  if (!['restrict', 'cascade', 'set_null'].includes(r.on_delete ?? '')) {
    return `unknown on_delete rule '${String(r.on_delete)}'`;
  }
  if (r.kind === 'many_to_many') {
    if (r.required) return 'a many_to_many relation cannot be required';
    if (r.on_delete === 'set_null') return 'a many_to_many relation cannot use on_delete set_null';
  } else if (r.required && r.on_delete === 'set_null') {
    return 'a required relation cannot use on_delete set_null';
  }
  if (check.source && !isTyped(check.source)) {
    return `relations need a typed collection: '${check.sourceName}' is not typed`;
  }
  const target = check.collections.find((c) => c.name === r.target);
  if (!target) {
    if (r.target !== check.sourceName) return `unknown target collection '${r.target}'`;
  } else if (!isTyped(target)) {
    return `relations need a typed collection: '${r.target}' is not typed`;
  }
  if (check.fields.some((f) => f.name === r.name)) {
    return `a field of '${check.sourceName}' is already named '${r.name}'`;
  }
  if ((check.existing ?? []).some((x) => x.name === r.name)) return `relation '${r.name}' already exists`;
  if (r.inverse) {
    if (!RELATION_IDENT.test(r.inverse)) {
      return `invalid inverse name '${r.inverse}': must match [a-z][a-z0-9_]{0,59}`;
    }
    if (SYSTEM_COLUMNS.has(r.inverse) || RESERVED.has(r.inverse)) return `inverse name '${r.inverse}' is reserved`;
    if (target) {
      if (target.fields.some((f) => f.name === r.inverse)) return `'${r.inverse}' is already a field of '${r.target}'`;
      if ((target.relations ?? []).some((x) => x.name === r.inverse)) {
        return `'${r.inverse}' is already a relation of '${r.target}'`;
      }
      const others = check.collections.flatMap((c) =>
        (c.relations ?? []).filter((x) => x.target === target.name && x !== r && x.inverse === r.inverse)
      );
      if (others.length) return `'${r.inverse}' is already an inverse of '${r.target}'`;
    }
  }
  return null;
}

const ON_DELETE_SQL: Record<OnDeleteRule, string> = {
  restrict: 'RESTRICT',
  cascade: 'CASCADE',
  set_null: 'SET NULL'
};

function foreignKeySql(source: string, r: Relation, notValid: boolean): string {
  const constraint = q(`c_${source}_${r.name}_id_fkey`);
  const rule = ON_DELETE_SQL[r.on_delete ?? 'restrict'];
  return (
    `ALTER TABLE ${table(source)} ADD CONSTRAINT ${constraint} FOREIGN KEY (${q(`${r.name}_id`)}) ` +
    `REFERENCES ${table(r.target)} ("id") ON DELETE ${rule}${notValid ? ' NOT VALID' : ''}`
  );
}

export interface AddRelationOptions {
  /** The `<name>_id` column already exists and is adopted: every row is validated (a rewrite). */
  adopt?: boolean;
  /** The collection is being created: the column comes with the table, nothing to add. */
  created?: boolean;
}

export function planAddRelation(source: string, r: Relation, opts: AddRelationOptions = {}): MockOperation[] {
  if (r.kind === 'many_to_many') {
    const j = junctionName(source, r.name);
    return [
      op(
        'create_junction_table',
        'instant',
        `create junction table ${j}`,
        `CREATE TABLE ${q(j)} (\n  "source_id" uuid NOT NULL,\n  "target_id" uuid NOT NULL,\n  "position" integer NOT NULL DEFAULT 0,\n  CONSTRAINT ${q(`${j}_pkey`)} PRIMARY KEY ("source_id", "target_id"),\n  CONSTRAINT ${q(`${j}_source_id_fkey`)} FOREIGN KEY ("source_id") REFERENCES ${table(source)} ("id") ON DELETE CASCADE,\n  CONSTRAINT ${q(`${j}_target_id_fkey`)} FOREIGN KEY ("target_id") REFERENCES ${table(r.target)} ("id") ON DELETE CASCADE\n)`,
        `CREATE INDEX ${q(`${j}_target_id_key`)} ON ${q(j)} ("target_id")`
      )
    ];
  }
  const column = q(`${r.name}_id`);
  const adopt = opts.adopt === true;
  const plan: MockOperation[] = [];
  if (!adopt && !opts.created) {
    plan.push(
      op(
        'add_column',
        r.required ? 'rewrite' : 'instant',
        `add column c_${source}.${r.name}_id`,
        `ALTER TABLE ${table(source)} ADD COLUMN ${column} uuid${r.required ? ' NOT NULL' : ''}`
      )
    );
  } else if (adopt && r.required) {
    plan.push(
      op(
        'set_not_null',
        'rewrite',
        `set NOT NULL on ${r.name}_id`,
        `ALTER TABLE ${table(source)} ALTER COLUMN ${column} SET NOT NULL`
      )
    );
  }
  const cls = adopt ? 'rewrite' : 'instant';
  plan.push(
    op(
      'add_foreign_key',
      cls,
      `foreign key c_${source}.${r.name}_id -> c_${r.target}`,
      foreignKeySql(source, r, !adopt && !r.required)
    ),
    op(
      'add_index',
      cls,
      `index on c_${source}.${r.name}_id`,
      `CREATE INDEX ${q(`c_${source}_${r.name}_id_key`)} ON ${table(source)} (${column})`
    )
  );
  return plan;
}

export function planUpdateRelation(source: string, before: Relation, after: Relation): MockOperation[] {
  const plan: MockOperation[] = [];
  const column = q(`${after.name}_id`);
  const constraint = q(`c_${source}_${after.name}_id_fkey`);
  if (before.on_delete !== after.on_delete) {
    const rule = ON_DELETE_SQL[after.on_delete ?? 'restrict'];
    plan.push(
      op(
        'alter_foreign_key',
        'instant',
        `on delete of ${source}.${after.name}: ${before.on_delete} -> ${after.on_delete}`,
        `ALTER TABLE ${table(source)} DROP CONSTRAINT ${constraint}, ADD CONSTRAINT ${constraint} FOREIGN KEY (${column}) REFERENCES ${table(after.target)} ("id") ON DELETE ${rule} NOT VALID`
      )
    );
  }
  if (before.required !== after.required) {
    plan.push(
      after.required
        ? op(
            'set_not_null',
            'rewrite',
            `set NOT NULL on ${after.name}_id`,
            `ALTER TABLE ${table(source)} ALTER COLUMN ${column} SET NOT NULL`
          )
        : op(
            'drop_not_null',
            'instant',
            `drop NOT NULL on ${after.name}_id`,
            `ALTER TABLE ${table(source)} ALTER COLUMN ${column} DROP NOT NULL`
          )
    );
  }
  const meta = (['inverse', 'description', 'agent_hint'] as const).filter(
    (k) => (before[k] ?? null) !== (after[k] ?? null)
  );
  if (meta.length) {
    plan.push(
      op(
        'set_relation_meta',
        'instant',
        `update ${meta.join(', ')} of ${source}.${after.name}`,
        '-- no SQL: the registry only'
      )
    );
  }
  return plan;
}

export function planDropRelation(source: string, r: Relation): MockOperation[] {
  if (r.kind === 'many_to_many') {
    const j = junctionName(source, r.name);
    return [op('drop_junction_table', 'destructive', `drop junction table ${j}`, `DROP TABLE ${q(j)}`)];
  }
  return [
    op(
      'drop_foreign_key',
      'instant',
      `drop foreign key c_${source}.${r.name}_id`,
      `ALTER TABLE ${table(source)} DROP CONSTRAINT ${q(`c_${source}_${r.name}_id_fkey`)}`
    ),
    op(
      'drop_index',
      'instant',
      `drop index on c_${source}.${r.name}_id`,
      `DROP INDEX ${q(`c_${source}_${r.name}_id_key`)}`
    )
  ];
}

/** Annotations live in the registry only: no DDL. */
export function planAnnotations(collection: string, field?: string): MockOperation {
  return op(
    'set_annotations',
    'instant',
    field
      ? `update annotations of c_${collection}.${field} (metadata only)`
      : `update annotations of c_${collection} (metadata only)`,
    '-- no SQL: the registry only'
  );
}

export function worstClass(ops: readonly MockOperation[]): PlanClass {
  if (ops.some((o) => o.class === 'destructive')) return 'destructive';
  if (ops.some((o) => o.class === 'rewrite')) return 'rewrite';
  return 'instant';
}
/* ------------------------------------------- flex and hybrid (ADR-008, ADR-018, ADR-023) */

/** A registry-only operation: the flex database changes, there is no DDL in the main one. */
function flexify(o: MockOperation): MockOperation {
  return { ...o, description: `flex, no DDL: ${o.description}`, sql: [] };
}

export function planFlexOptions(collection: string, infer: boolean, max: number): MockOperation {
  return flexify(
    op(
      'set_flex_options',
      'instant',
      `set flex options of ${collection}: infer_attributes=${infer}, max_attributes=${max}`
    )
  );
}

/** A flex collection: the typed plan, marked as registry-only. */
export function planCreateFlex(name: string, fields: Field[]): MockOperation[] {
  return planCreate(name, fields).map(flexify);
}

/** A hybrid collection: a table of its typed fields; the flex fields need no DDL. */
export function planCreateHybrid(name: string, fields: Field[], infer: boolean, max: number): MockOperation[] {
  return [...planCreate(name, fields.filter((f) => !isFlexField(f))), planFlexOptions(name, infer, max)];
}

/** Adding a field: a column, or an attribute when the field (or the whole collection) is flex. */
export function planAddFieldIn(collection: string, mode: CollectionMode | undefined, f: Field): MockOperation[] {
  const ops = planAddField(collection, f);
  return mode === 'flex' || isFlexField(f) ? ops.map(flexify) : ops;
}

/** Changing a field: the typed plan, registry-only while the field lives in the flex part. */
export function planPatchFieldIn(
  collection: string,
  mode: CollectionMode | undefined,
  old: Field,
  next: Field
): MockOperation[] {
  const ops = planPatchField(collection, old, next);
  const flex = mode === 'flex' || isFlexField(old) || isFlexField(next);
  return flex ? ops.map(flexify) : ops;
}

/** Dropping a field: a column, or an attribute. */
export function planDropFieldIn(collection: string, mode: CollectionMode | undefined, f: Field): MockOperation[] {
  const ops = planDropField(collection, f.name);
  return mode === 'flex' || isFlexField(f) ? ops.map(flexify) : ops;
}

/** Moving a flex field of a hybrid collection into the table (ADR-023): a rewrite. */
export function planPromoteField(collection: string, f: Field): MockOperation[] {
  // The column is added plain; the copy installs what the field declares afterwards.
  const plain: Field = { ...f, nullable: true, unique: false, default: null };
  return [
    op(
      'promote_field',
      'rewrite',
      `promote flex field c_${collection}.${f.name} (${f.type}) to a column: add the column, copy every value ` +
        'from the flex part in the same transaction, then remove the flex values after the commit',
      `ALTER TABLE ${table(collection)} ADD COLUMN ${columnSql(plain)}`
    )
  ];
}

/** Moving a flex collection into a table (ADR-018): a rewrite that creates the table. */
export function planPromoteCollection(name: string, fields: Field[]): MockOperation[] {
  return [
    op(
      'promote_collection',
      'rewrite',
      `promote flex collection ${name} to typed: create table c_${name}, copy every item with its id ` +
        'and timestamps in the same transaction, then remove the flex data after the commit'
    ),
    ...planCreate(name, fields)
  ];
}
