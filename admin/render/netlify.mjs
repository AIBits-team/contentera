// The parts of the Netlify API that connect a site and publish to it.
import { createHash } from 'node:crypto';
import { check, publicFiles, headers as cacheRules } from './hosting.mjs';

const api = 'https://api.netlify.com/api/v1';
export const label = 'Netlify';
export const accountId = /^[a-z0-9][a-z0-9_-]{0,99}$/i;

/** Answers with the result, or null for something that does not exist. */
async function call(request, key, path, { method = 'GET', body, taken } = {}) {
  let response, data;
  const raw = Buffer.isBuffer(body);
  try {
    response = await request(api + path, {
      method,
      redirect: 'error',
      headers: {
        authorization: 'Bearer ' + key,
        'user-agent': 'Contentera',
        ...(body && { 'content-type': raw ? 'application/octet-stream' : 'application/json' })
      },
      body: body && !raw ? JSON.stringify(body) : body,
      signal: AbortSignal.timeout(raw ? 120000 : 30000)
    });
    data = await response.json().catch(() => null);
  } catch {
    check(false, 'Netlify does not answer. Check the internet connection, then try again.');
  }
  if (response.status === 404) return null;
  if (response.status === 401)
    throw Object.assign(Error('Netlify does not accept this key.'), { status: 422, refused: true });
  check(response.status !== 429, 'Netlify accepts 3 versions a minute and 100 a day. Wait a little, then try again.');
  check(response.status !== 422 || !taken, taken);
  const reason = data?.message ?? (data?.errors ? JSON.stringify(data.errors) : response.status);
  check(response.ok, 'Netlify answered: ' + String(reason).slice(0, 200));
  return data ?? {};
}
/** Every page of a list. */
async function all(request, key, path) {
  const found = [];
  for (let page = 1; page <= 50; page++) {
    const list = (await call(request, key, path + (path.includes('?') ? '&' : '?') + 'per_page=100&page=' + page)) ?? [];
    found.push(...list);
    if (list.length < 100) break;
  }
  return found;
}
const free = (site) => site.name + '.netlify.app';
// The next push to a connected Git repository would replace what is published from here.
const usable = (site) => !site.build_settings?.repo_url;

/** The teams that a key opens, each with its sites. */
export async function accounts(request, key) {
  const teams = (await call(request, key, '/accounts')) ?? [];
  const found = [];
  for (const { slug, name } of teams) {
    const sites = await all(request, key, '/' + encodeURIComponent(slug) + '/sites');
    found.push({ id: slug, name, projects: sites.filter(usable).map((s) => ({ name: s.name, domain: free(s) })) });
  }
  check(found.length, 'This key does not open a Netlify team. Create a new key with the button above.');
  return found;
}
/** Creates a site, or takes one that is there. */
export async function claim(request, key, { account, project, create }) {
  const path = '/' + encodeURIComponent(account) + '/sites';
  let site;
  if (create)
    site = await call(request, key, path, {
      method: 'POST',
      body: { name: project },
      taken: 'The name ' + project + ' is already used on Netlify. Choose another one.'
    });
  else site = (await all(request, key, path + '?name=' + project)).find((s) => s.name === project && usable(s));
  check(site?.id && site.name, create ? 'Netlify did not create the site. Try again.' : 'This site no longer exists in Netlify.');
  return {
    target: { provider: 'netlify', account, project: site.name, siteId: site.id, domain: free(site) },
    address: site.custom_domain || undefined
  };
}
/** Proves that the key still opens the site. */
export async function test(request, key, target) {
  check(
    await call(request, key, '/sites/' + target.siteId),
    'The site ' + target.project + ' no longer exists in Netlify. Remove this connection, then connect again.'
  );
}
/** Connects an address, or asks Netlify for its certificate again. Says whether it works. */
export async function address(request, key, target, domain) {
  const path = '/sites/' + target.siteId;
  const site = await call(request, key, path);
  if (site?.custom_domain !== domain)
    await call(request, key, path, {
      method: 'PATCH',
      body: { custom_domain: domain },
      taken: 'Netlify does not accept ' + domain + '. Another Netlify site may use it.'
    });
  const works = async (method) => {
    const found = await call(request, key, path + '/ssl', { method });
    return found?.state === 'issued' && !!found.domains?.includes(domain);
  };
  if (await works('GET')) return true;
  try {
    return await works('POST');
  } catch (e) {
    // Netlify refuses to make a certificate until DNS leads to it.
    if (e.refused) throw e;
    return false;
  }
}
export async function dropAddress(request, key, target) {
  await call(request, key, '/sites/' + target.siteId, { method: 'PATCH', body: { custom_domain: null } });
}
/** Deletes the site and every version of it. */
export async function remove(request, key, target) {
  await call(request, key, '/sites/' + target.siteId, { method: 'DELETE' });
}
/** The part of an address that its owner bought: example.com, or example.com.vn. */
function bought(domain) {
  const parts = domain.split('.');
  const country = parts.at(-1).length === 2 && /^(com?|net|org|edu|gov|ac)$/.test(parts.at(-2));
  return parts.slice(country ? -3 : -2).join('.');
}
/** The DNS records that lead an address to the site. Netlify forwards www and the address without it to each other. */
export function records(target, domain) {
  const bare = bought(domain);
  const cname = (name) => ({ type: 'CNAME', name, value: target.domain });
  if (domain !== bare && domain !== 'www.' + bare) return [cname(domain)];
  return [cname('www.' + bare), { type: 'A', name: bare, value: '75.2.60.5' }];
}

/** Sends a version. One that Netlify still has is only switched on, which is not a new deploy. */
export async function publish(request, key, target, release, wait = 2000) {
  const path = '/sites/' + target.siteId + '/deploys';
  const kept = (await call(request, key, path + '?per_page=100')) ?? [];
  const old = kept.find((d) => d.title === release.digest && ['ready', 'current'].includes(d.state));
  if (old && (await call(request, key, path + '/' + old.id + '/restore', { method: 'POST' }))) return;

  const files = {},
    contents = new Map();
  for (const [name, data] of [...publicFiles(release, true), ['_headers', cacheRules]]) {
    const body = Buffer.from(data);
    const sha = createHash('sha1').update(body).digest('hex');
    files['/' + name] = sha;
    contents.set(sha, { name, body });
  }
  const deploy = await call(request, key, path + '?title=' + release.digest, { method: 'POST', body: { files, async: true } });
  check(deploy?.id, 'This site no longer exists in Netlify.');
  const until = async (states, seconds) => {
    for (const end = Date.now() + seconds * 1000; Date.now() < end; await new Promise((ok) => setTimeout(ok, wait))) {
      const now = await call(request, key, '/deploys/' + deploy.id);
      check(now && now.state !== 'error', 'Netlify could not publish: ' + String(now?.error_message ?? 'unknown reason').slice(0, 200));
      if (states.includes(now.state)) return now;
    }
    check(false, 'Netlify is still working on this version. Try again in a few minutes.');
  };
  const { required } = await until(['prepared', 'uploading', 'uploaded', 'ready'], 60);
  for (const sha of required ?? []) {
    const file = contents.get(sha);
    check(file, 'Netlify asked for a file that this version does not have.');
    const send = () => call(request, key, '/deploys/' + deploy.id + '/files/' + file.name, { method: 'PUT', body: file.body });
    // Netlify advises to repeat an upload that failed.
    await send().catch((e) => {
      if (e.refused) throw e;
      return send();
    });
  }
  await until(['ready'], 120);
}
