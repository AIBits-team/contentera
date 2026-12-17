import { payload, responsePath, sources, type Channel, type Mapping } from './integrations';

export const templateLimit = 256 * 1024;
const tooLarge = 'Templates must be 256 KiB or smaller.';
const invalid = 'Expected a Contentera custom HTTP template (version 1).';
const unsupported = 'This channel uses a payload the visual builder cannot represent. No template was exported.';

function record(value: unknown): value is Record<string, unknown> {
  return !!value && typeof value === 'object' && !Array.isArray(value);
}

function fields(value: unknown, allowed: string[]): asserts value is Record<string, unknown> {
  if (!record(value) || Object.keys(value).some((key) => !allowed.includes(key))) {
    throw new Error(invalid);
  }
}

// Construct a new representation in both directions. Never serialize a channel,
// draft, credential reference or literal value, even if a caller adds properties.
function template(authentication: unknown, mappings: unknown, response: unknown) {
  if ((authentication !== 'bearer' && authentication !== 'none') || !Array.isArray(mappings)) {
    throw new Error(invalid);
  }
  // Bound the number of interactive controls a local file can create.
  if (mappings.length > 512) throw new Error('Templates support up to 512 fields.');
  fields(response, ['external_id', 'url']);
  if (typeof response.external_id !== 'string' ||
      (response.url !== undefined && typeof response.url !== 'string')) throw new Error(invalid);

  const rows = mappings.map((entry): Mapping => {
    fields(entry, ['key', 'source']);
    const { key, source } = entry;
    if (typeof key !== 'string' || typeof source !== 'string' || !Object.hasOwn(sources, source)) {
      throw new Error(invalid);
    }
    return { key: key.trim(), source: source as Mapping['source'], literal: '' };
  });
  const body = payload(rows);
  if (new TextEncoder().encode(JSON.stringify(body)).length > 65536) {
    throw new Error('The request mapping exceeds 64 KiB.');
  }
  return {
    bearer: authentication === 'bearer', rows,
    idPath: responsePath(response.external_id),
    urlPath: response.url === undefined ? '' : responsePath(response.url)
  };
}

export function importTemplate(text: string) {
  if (new TextEncoder().encode(text).length > templateLimit) throw new Error(tooLarge);
  let data: unknown;
  try { data = JSON.parse(text); }
  catch { throw new Error('The template is not valid JSON.'); }
  fields(data, ['kind', 'version', 'authentication', 'fields', 'response']);
  if (data.kind !== 'custom_http' || data.version !== 1) throw new Error(invalid);
  return template(data.authentication, data.fields, data.response);
}

export function exportTemplate(config: Channel['config']) {
  const mappings: { key: string; source: string }[] = [];
  function visit(value: unknown, prefix = '', depth = 0) {
    if (!record(value) || !Object.keys(value).length || depth >= 16) throw new Error(unsupported);
    for (const [part, child] of Object.entries(value)) {
      if (!/^[\w-]+$/.test(part)) throw new Error(unsupported);
      const key = prefix + part;
      if (typeof child === 'string') {
        const source = Object.keys(sources).find((s) => s !== 'literal' && child === '{{' + s + '}}');
        if (!source && /\{\{|\}\}/.test(child)) throw new Error(unsupported);
        mappings.push({ key, source: source ?? 'literal' });
      } else {
        visit(child, key + '.', depth + 1);
      }
    }
  }
  visit(config.payload);
  const { idPath, urlPath } = template(config.authentication.type, mappings, config.response);
  const text = JSON.stringify({
    version: 1, kind: 'custom_http', authentication: config.authentication.type,
    fields: mappings, response: { external_id: idPath, url: urlPath || undefined }
  }, null, 2);
  if (new TextEncoder().encode(text).length > templateLimit) throw new Error(tooLarge);
  return text;
}
