// The parts of the Cloudflare API that connect a Pages project. Wrangler uploads the files.
import { check } from './hosting.mjs';

const api = 'https://api.cloudflare.com/client/v4';
export const label = 'Cloudflare';
export const accountId = /^[a-f0-9]{32}$/;

/** Answers with the result, or null for something that does not exist. */
async function call(request, key, path, method = 'GET', body) {
  let response, data;
  try {
    response = await request(api + path, {
      method,
      redirect: 'error',
      headers: { authorization: 'Bearer ' + key, ...(body && { 'content-type': 'application/json' }) },
      body: body && JSON.stringify(body),
      signal: AbortSignal.timeout(20000)
    });
    data = await response.json();
  } catch {
    check(false, 'Cloudflare does not answer. Check the internet connection, then try again.');
  }
  if (response.status === 404) return null;
  const [error] = data?.errors ?? [];
  // A key in the wrong format is a bad request: 6003 and 6111.
  if ([401, 403].includes(response.status) || [6003, 6111].includes(error?.code))
    throw Object.assign(Error('Cloudflare does not accept this key.'), { status: 422, refused: true });
  check(response.ok && data?.success, 'Cloudflare answered: ' + String(error?.message ?? response.status).slice(0, 200));
  return data;
}
const project = (target) => '/accounts/' + target.account + '/pages/projects/' + target.project;

async function projects(request, key, account) {
  const found = [];
  for (let page = 1, pages = 1; page <= pages && page <= 50; page++) {
    const data = await call(request, key, '/accounts/' + account + '/pages/projects?page=' + page);
    found.push(...(data?.result ?? []));
    pages = data?.result_info?.total_pages ?? 1;
  }
  // The next push to a connected Git repository would replace what is published from here.
  return found
    .filter((p) => !p.source && p.subdomain && /^[a-z]/.test(p.name))
    .map((p) => ({ name: p.name, domain: p.subdomain }));
}
/** The accounts that a key can publish to, each with its projects. */
export async function accounts(request, key) {
  const list = (await call(request, key, '/accounts?per_page=50'))?.result ?? [];
  const found = [];
  let refused;
  for (const { id, name } of list)
    try {
      found.push({ id, name, projects: await projects(request, key, id) });
    } catch (e) {
      if (!e.refused) throw e;
      refused = e;
    }
  if (!found.length && refused) throw refused;
  check(found.length, 'This key does not open an account. Create it again with the button above.');
  return found;
}
/** Creates a project, or takes one that is there. */
export async function claim(request, key, { account, project: name, create }) {
  const target = { account, project: name };
  const existing = (await call(request, key, project(target)))?.result;
  if (create) check(!existing, 'You already have a project with this name. Choose it under One I already have.');
  else check(existing, 'This project no longer exists in Cloudflare.');
  const made =
    existing ??
    (
      await call(request, key, '/accounts/' + account + '/pages/projects', 'POST', {
        name,
        production_branch: 'main'
      })
    )?.result;
  check(made?.subdomain, 'Cloudflare did not create the project. Try again.');
  return {
    target: { provider: 'pages', account, project: name, domain: made.subdomain, branch: made.production_branch },
    address: made.domains?.find((d) => d !== made.subdomain)
  };
}
/** Proves that the key still opens the project. */
export async function test(request, key, target) {
  check(
    await call(request, key, project(target)),
    'The project ' + target.project + ' no longer exists in Cloudflare. Remove this connection, then connect again.'
  );
}
/** Connects an address, or asks Cloudflare to look at it again. Says whether it works. */
export async function address(request, key, target, domain) {
  const path = project(target) + '/domains';
  let state = (await call(request, key, path + '/' + domain))?.result;
  if (!state) state = (await call(request, key, path, 'POST', { name: domain }))?.result;
  else if (!['active', 'initializing'].includes(state.status))
    state = (await call(request, key, path + '/' + domain, 'PATCH'))?.result ?? state;
  check(state, 'Cloudflare did not add ' + domain + '. Try again.');
  check(state.status !== 'blocked', 'Cloudflare blocks ' + domain + '. Contact Cloudflare support.');
  return state.status === 'active';
}
export async function dropAddress(request, key, target, domain) {
  await call(request, key, project(target) + '/domains/' + domain, 'DELETE');
}
/** Deletes the project and every version in it. */
export async function remove(request, key, target, domain) {
  // Cloudflare keeps a project that still has an address of its own.
  if (domain) await dropAddress(request, key, target, domain);
  await call(request, key, project(target), 'DELETE');
}
/** The DNS records that lead an address to the project. */
export const records = (target, domain) => [{ type: 'CNAME', name: domain, value: target.domain }];
