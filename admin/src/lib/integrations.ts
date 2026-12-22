export const sources = {
  'post.title': 'Post title',
  'post.body': 'Post body',
  'post.link': 'Post link',
  'post.media': 'Media list',
  'delivery.idempotency_key': 'Delivery key',
  literal: 'Fixed text'
};
export type Mapping = { key: string; source: keyof typeof sources; literal: string };
export function defaults(): Mapping[] {
  return [
    { key: 'title', source: 'post.title', literal: '' },
    { key: 'content', source: 'post.body', literal: '' },
    { key: 'images', source: 'post.media', literal: '' }
  ];
}
const example = {
  'post.title': 'A morning in Hội An',
  'post.body': 'The first boats return to the market.',
  'post.link': 'https://example.org/stories/hoi-an',
  'post.media': [{ url: 'https://example.org/river.jpg', alt: 'Boats at sunrise' }],
  'delivery.idempotency_key': 'sample-delivery-001'
};

type RecordTree = { [key: string]: RecordTree | string | typeof example['post.media'] };
export function payload(rows: Mapping[], preview = false) {
  if (!rows.length) throw new Error('Add at least one request field.');
  const root: RecordTree = Object.create(null);
  for (const row of rows) {
    const path = row.key.trim().split('.');
    if (path.length > 16 || path.some((part) => !/^[a-zA-Z0-9_-]+$/.test(part) || ['__proto__','constructor','prototype'].includes(part))) {
      throw new Error('Use letters, numbers, underscores or hyphens. Separate nested fields with dots.');
    }
    let obj = root;
    for (const part of path.slice(0, -1)) {
      const next: RecordTree | string | typeof example['post.media'] = obj[part] ??= Object.create(null);
      if (typeof next === 'string' || Array.isArray(next)) throw new Error('A field cannot also contain nested fields.');
      obj = next;
    }
    const key = path[path.length - 1];
    if (Object.hasOwn(obj, key)) throw new Error('Each destination field must have a unique path.');
    if (row.source === 'literal' && /\{\{|\}\}/.test(row.literal)) throw new Error('Fixed text cannot contain template markers.');
    obj[key] = row.source === 'literal' ? row.literal : preview ? example[row.source] : '{{' + row.source + '}}';
  }
  return root;
}

export function responsePath(input: string) {
  const path = input.trim().replace(/^\$\./, '');
  if (!/^[\w-]+(\.[\w-]+)*$/.test(path) || path.length > 256) throw new Error('Use a response path such as data.id or items.0.id.');
  return '$.' + path;
}

export interface Channel {
  id: string;
  name: string;
  kind: string;
  status: string;
  config: { authentication: { type: 'none' } | { type: 'bearer'; credential: string }; endpoint: string; payload: RecordTree; response: Record<string,string> };
}
/** A credential value, or the name of a secret in the Secret Manager. */
export type Credential = string | { secret_ref: string };
export function credential(input: string, stored: boolean): Credential {
  const value = input.trim();
  if (!stored) return value;
  if (!/^[a-z][a-z0-9_-]{0,47}\/[a-z][a-z0-9_-]{0,47}$/.test(value)) {
    throw new Error('Enter a secret name such as integrations/news.');
  }
  return { secret_ref: value };
}
export interface OmniAccess {
  custom_http: boolean;
  stored_secrets?: boolean;
  access: { channels: boolean; create_channels: boolean; update_channels: boolean };
}
export interface Draft {
  kind: 'custom_http';
  name: string;
  config: Channel['config'] & { method: 'POST' };
  credentials: Record<string, Credential>;
}
