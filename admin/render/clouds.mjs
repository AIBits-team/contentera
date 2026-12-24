// Hosting services that were connected in the Publish tab with a key from the owner's account.
import { randomBytes } from 'node:crypto';
import { join } from 'node:path';
import * as cloudflare from './cloudflare.mjs';
import * as netlify from './netlify.mjs';
import { check, validateDomain } from './hosting.mjs';
import { Store } from './store.mjs';

const providers = { pages: cloudflare, netlify };
const clean = (key) => {
  check(typeof key === 'string' && /^[\x21-\x7e]{10,500}$/.test(key.trim()), 'Paste the whole key.');
  return key.trim();
};

export class Clouds extends Store {
  constructor(dir, { request = fetch } = {}) {
    super(join(dir, 'clouds.json'));
    this.request = request;
  }
  describe({ target, owner, address, refused }) {
    return {
      owner,
      refused: !!refused,
      address: address && { ...address, records: providers[target.provider].records(target, address.domain) }
    };
  }
  provider(name) {
    check(Object.hasOwn(providers, name), 'Unknown hosting service.');
    return providers[name];
  }
  /** Every address in use here, so that no other website gets it. */
  addresses() {
    return this.entries.flatMap((e) => [e.target.domain, e.address?.domain]).filter(Boolean);
  }
  async edit(site, name, values) {
    this.find(site, name);
    await this.change((entries) => entries.map((e) => (e.target.name === name ? { ...e, ...values } : e)));
  }
  accounts({ provider, key } = {}) {
    return this.provider(provider).accounts(this.request, clean(key));
  }
  async add(site, { provider, key, owner, account, project, create } = {}, fixed = []) {
    const service = this.provider(provider);
    key = clean(key);
    check(typeof account === 'string' && service.accountId.test(account), 'Choose an account.');
    check(
      typeof project === 'string' && /^[a-z][a-z0-9-]{0,54}[a-z0-9]$/.test(project),
      'Use small letters, numbers and dashes for the name. Start with a letter.'
    );
    const free = (entries) =>
      check(
        ![...fixed, ...entries.map((e) => e.target)].some(
          (t) => t.provider === provider && t.account === account && t.project === project
        ),
        'Another website is already published to ' + project + '. Choose another name.'
      );
    free(this.entries);
    const { target, address } = await service.claim(this.request, key, { account, project, create: !!create });
    const name = 'cloud-' + randomBytes(4).toString('hex');
    await this.change((entries) => {
      free(entries);
      return [
        ...entries,
        {
          target: { name, site, ...target },
          key,
          owner: String(owner ?? '').slice(0, 100),
          ...(address && { address: { domain: address, live: false } })
        }
      ];
    });
    return name;
  }
  async replaceKey(site, name, key) {
    const { target } = this.find(site, name);
    key = clean(key);
    await this.provider(target.provider).test(this.request, key, target);
    await this.edit(site, name, { key, refused: false });
  }
  /** Checks the key, and whether the owner's address works by now. */
  async check(site, name) {
    const { target, key, address, refused } = this.find(site, name);
    const service = this.provider(target.provider);
    try {
      await service.test(this.request, key, target);
      if (refused) await this.edit(site, name, { refused: false });
      if (address && !address.live && (await service.address(this.request, key, target, address.domain)))
        await this.edit(site, name, { address: { ...address, live: true } });
    } catch (e) {
      if (e.refused && !refused) await this.edit(site, name, { refused: true });
      throw e;
    }
  }
  /** Adds the owner's web address, or removes it when `domain` is empty. */
  async setAddress(site, name, domain, used = []) {
    const { target, key, address } = this.find(site, name);
    const service = this.provider(target.provider);
    if (!domain) {
      if (address) await service.dropAddress(this.request, key, target, address.domain);
      return this.edit(site, name, { address: undefined });
    }
    validateDomain(domain);
    check(!address, 'Remove the current address first.');
    check(![...used, ...this.addresses()].includes(domain), domain + ' is already in use. Choose another address.');
    const live = await service.address(this.request, key, target, domain);
    await this.edit(site, name, { address: { domain, live } });
  }
  /** Deletes the website at the hosting service. One that is already gone there is fine. */
  async takeDown(site, name) {
    const { target, key, address, refused } = this.find(site, name);
    try {
      await this.provider(target.provider).remove(this.request, key, target, address?.domain);
    } catch (e) {
      if (e.refused && !refused) await this.edit(site, name, { refused: true });
      throw e;
    }
  }
}
