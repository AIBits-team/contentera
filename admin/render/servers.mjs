// Website servers that were connected in the Publish tab. Their keys stay in the release volume.
import { randomBytes } from 'node:crypto';
import { lookup } from 'node:dns/promises';
import { join } from 'node:path';
import { zipSync } from '../build-render/compiler.js';
import { check } from './hosting.mjs';
import { newKey, serverFiles } from './remote/files.mjs';
import { Store } from './store.mjs';

const hostOf = (target) => new URL(target.endpoint).hostname;
/** www.example.org also answers example.org, and the other way round. */
export function counterpart(domain) {
  if (domain.startsWith('www.') && domain.split('.').length > 2) return domain.slice(4);
  return domain.split('.').length === 2 ? 'www.' + domain : null;
}
const reasons = {
  ENOTFOUND: (host) => host + ' has no DNS record yet. A new record can take up to an hour to work.',
  ECONNREFUSED: (host) => 'The server at ' + host + ' does not answer. Start the package there and open port 443.',
  certificate: (host) => 'HTTPS is not ready at ' + host + ' yet. Wait a minute, then check again.',
  other: (host) => host + ' does not answer. Check its DNS record and that ports 80 and 443 are open.'
};
reasons.EAI_AGAIN = reasons.ENOTFOUND;

export class Servers extends Store {
  gone = 'This server is no longer connected. Refresh the page.';
  constructor(dir, { request = fetch, resolve = lookup } = {}) {
    super(join(dir, 'servers.json'));
    this.request = request;
    this.resolve = resolve;
  }
  describe({ target, connected }) {
    return { server: hostOf(target), aliases: target.aliases, connected };
  }
  hosts() {
    return [...new Set(this.entries.map((e) => hostOf(e.target)))];
  }
  async add(site, { domain, server } = {}, fixed = []) {
    const name = 'server-' + randomBytes(4).toString('hex');
    await this.change((entries) => {
      const used = [...fixed, ...entries.map((e) => e.target)];
      const taken = (address) =>
        used.some((t) => t.domain === address || t.aliases?.includes(address)) ||
        entries.some((e) => hostOf(e.target) === address);
      check(typeof domain === 'string' && typeof server === 'string', 'Enter both addresses.');
      check(domain !== server, 'The website and the server need different addresses.');
      check(!taken(domain), domain + ' is already in use. Choose another address.');
      check(
        !used.some((t) => t.domain === server || t.aliases?.includes(server)),
        server + ' is the address of a website. Choose another address for the server.'
      );
      const other = counterpart(domain);
      const target = {
        name,
        provider: 'remote',
        site,
        domain,
        aliases: other && other !== server && !taken(other) ? [other] : [],
        endpoint: 'https://' + server
      };
      const same = entries.find((e) => hostOf(e.target) === server);
      return [...entries, { target, key: same?.key ?? newKey(), connected: same?.connected ?? false }];
    });
    return name;
  }
  async package(site, name) {
    const { target, key } = this.find(site, name);
    return Buffer.from(zipSync(await serverFiles(hostOf(target), key)));
  }
  /** Asks the server for its list of websites. This proves its DNS, HTTPS and key. */
  async check(site, name) {
    const { target, key } = this.find(site, name);
    const host = hostOf(target);
    let response;
    try {
      response = await this.request(target.endpoint + '/v1/sites', {
        headers: { authorization: 'Bearer ' + key },
        redirect: 'error',
        cache: 'no-store',
        signal: AbortSignal.timeout(10000)
      });
    } catch (e) {
      const code = String(e.cause?.code ?? '');
      const kind = /SSL|TLS|CERT|SIGNATURE/.test(code) ? 'certificate' : code;
      check(false, (Object.hasOwn(reasons, kind) ? reasons[kind] : reasons.other)(host));
    }
    check(response.status !== 401, host + ' has a different key. Download the package again and start it there.');
    const list = response.ok ? await response.json().catch(() => null) : null;
    check(Array.isArray(list), 'Something else answers at ' + host + '. Check where its DNS record points.');
    await this.change((entries) =>
      entries.map((e) => (hostOf(e.target) === host && e.key === key ? { ...e, connected: true } : e))
    );
  }
  /** Deletes the website on its server. The server and its other websites stay. */
  async takeDown(site, name) {
    const { target, key } = this.find(site, name);
    const host = hostOf(target);
    let response;
    try {
      response = await this.request(target.endpoint + '/v1/sites/' + target.domain, {
        method: 'DELETE',
        headers: { authorization: 'Bearer ' + key, 'x-contentera-site': site },
        redirect: 'error',
        signal: AbortSignal.timeout(30000)
      });
    } catch {
      check(false, host + ' does not answer, so ' + target.domain + ' is still online.');
    }
    // A package from before websites could be deleted does not know this address.
    check(
      response.status !== 404,
      'The package on ' + host + ' is too old to delete a website. Update it first, or leave ' + target.domain + ' online.'
    );
    check(response.ok, host + ' answered: ' + (await response.text()).slice(0, 200));
  }
  /** The website addresses that do not lead to the server yet. A proxy in front can cause a false alarm. */
  async astray(target) {
    const find = (host) =>
      this.resolve(host, { all: true }).then(
        (list) => list.map((a) => a.address),
        () => []
      );
    const server = await find(hostOf(target));
    const wrong = await Promise.all(
      [target.domain, ...(target.aliases ?? [])].map(async (address) =>
        (await find(address)).some((ip) => server.includes(ip)) ? null : address
      )
    );
    return wrong.filter(Boolean);
  }
}
