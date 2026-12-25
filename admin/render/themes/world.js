/**
 * What Astro's page writer expects from a server, for an engine that has only JavaScript itself. These are
 * small stand-ins without access to anything. They run inside the closed engine, before the theme.
 */
(() => {
  const missing = (what) => () => {
    throw Error(what + ' is not available in a theme.');
  };
  class Headers {
    #all = new Map();
    constructor(from = []) {
      for (const [k, v] of from[Symbol.iterator] ? from : Object.entries(from)) this.append(k, v);
    }
    get = (k) => this.#all.get(k.toLowerCase()) ?? null;
    has = (k) => this.#all.has(k.toLowerCase());
    set = (k, v) => void this.#all.set(k.toLowerCase(), String(v));
    append = (k, v) => this.set(k, this.has(k) ? this.get(k) + ', ' + v : v);
    delete = (k) => void this.#all.delete(k.toLowerCase());
    getSetCookie = () => [];
    forEach = (f) => this.#all.forEach((v, k) => f(v, k, this));
    entries = () => this.#all.entries();
    keys = () => this.#all.keys();
    values = () => this.#all.values();
    [Symbol.iterator]() {
      return this.#all.entries();
    }
  }
  const decode = (s) => decodeURIComponent(s.replaceAll('+', ' '));
  class URLSearchParams {
    #all = [];
    constructor(from = '') {
      if (typeof from === 'string')
        this.#all = from.replace(/^\?/, '').split('&').filter(Boolean).map((p) => {
          const at = (p + '=').indexOf('=');
          return [decode(p.slice(0, at)), decode(p.slice(at + 1))];
        });
      else for (const [k, v] of from[Symbol.iterator] ? from : Object.entries(from)) this.append(k, v);
    }
    get = (k) => this.#all.find(([n]) => n === k)?.[1] ?? null;
    getAll = (k) => this.#all.filter(([n]) => n === k).map(([, v]) => v);
    has = (k) => this.#all.some(([n]) => n === k);
    append = (k, v) => void this.#all.push([String(k), String(v)]);
    delete = (k) => void (this.#all = this.#all.filter(([n]) => n !== k));
    set = (k, v) => {
      this.delete(k);
      this.append(k, v);
    };
    forEach = (f) => this.#all.forEach(([k, v]) => f(v, k, this));
    entries = () => this.#all.values();
    keys = () => this.#all.map(([k]) => k).values();
    values = () => this.#all.map(([, v]) => v).values();
    toString = () => this.#all.map((p) => p.map(encodeURIComponent).join('=')).join('&');
    [Symbol.iterator]() {
      return this.#all.values();
    }
  }
  class URL {
    constructor(address, base) {
      address = String(address).trim();
      if (!/^[a-z][a-z0-9+.-]*:/i.test(address)) {
        if (base === undefined) throw TypeError('Invalid URL');
        const b = new URL(base);
        if (address.startsWith('//')) address = b.protocol + address;
        else if (address.startsWith('/')) address = b.origin + address;
        else if (/^[?#]/.test(address)) address = b.origin + b.pathname + (address[0] === '#' ? b.search : '') + address;
        else address = b.origin + b.pathname.replace(/[^/]*$/, '') + address;
      }
      const [, scheme, host, path, search, hash] = /^([a-z][a-z0-9+.-]*:)(?:\/\/([^/?#]*))?([^?#]*)(\?[^#]*)?(#.*)?$/is.exec(address);
      this.protocol = scheme.toLowerCase();
      this.host = (host ?? '').replace(/^.*@/, '').toLowerCase();
      [this.hostname, this.port = ''] = this.host.split(':');
      const parts = [];
      for (const part of path.split('/')) {
        if (part !== '..' && part !== '.') parts.push(part);
        else if (part === '..' && parts.length > 1) parts.pop();
      }
      this.pathname = parts.join('/') || (host === undefined ? '' : '/');
      this.search = search === '?' ? '' : (search ?? '');
      this.hash = hash === '#' ? '' : (hash ?? '');
      this.searchParams = new URLSearchParams(this.search);
      this.username = this.password = '';
    }
    static canParse(address, base) {
      try {
        return Boolean(new URL(address, base));
      } catch {
        return false;
      }
    }
    get origin() {
      return this.protocol + '//' + this.host;
    }
    get href() {
      return this.protocol + (this.host ? '//' + this.host : '') + this.pathname + this.search + this.hash;
    }
    toString = () => this.href;
    toJSON = () => this.href;
  }
  class TextEncoder {
    encode = (s = '') => Uint8Array.from(unescape(encodeURIComponent(s)), (c) => c.charCodeAt(0));
  }
  class TextDecoder {
    decode(bytes = []) {
      let s = '';
      for (const b of new Uint8Array(bytes.buffer ?? bytes, bytes.byteOffset ?? 0, bytes.byteLength)) s += String.fromCharCode(b);
      return decodeURIComponent(escape(s));
    }
  }
  class Request {
    constructor(url, { method = 'GET', headers } = {}) {
      Object.assign(this, { url: String(url), method, headers: new Headers(headers), body: null });
    }
    clone = () => this;
  }
  class Response {
    constructor(body = null, { status = 200, statusText = '', headers } = {}) {
      Object.assign(this, { body, status, statusText, headers: new Headers(headers), ok: status >= 200 && status < 300 });
    }
    text = async () => (typeof this.body === 'string' ? this.body : this.body ? new TextDecoder().decode(this.body) : '');
    clone = () => this;
  }
  const none = class {};
  const nothing = () => {};
  // Astro reports a failed component here, and the author should see why it failed.
  const said = (...all) => (globalThis.said = all.map((x) => String(x?.message ?? x)).join(' ').slice(0, 2000));
  const words = class {
    constructor(language) {
      // Astro asks for the time of its messages without a language.
      this.format = Array.isArray(language) && !language.length ? () => '' : missing('Intl');
    }
  };
  Object.assign(globalThis, {
    global: globalThis,
    Headers, URL, URLSearchParams, TextEncoder, TextDecoder, Request, Response,
    ReadableStream: none, WritableStream: none, TransformStream: none, AbortController: none, Event: none, EventTarget: none,
    Intl: { DateTimeFormat: words, NumberFormat: words },
    console: { log: nothing, info: nothing, debug: nothing, warn: nothing, error: said },
    process: { env: {}, argv: [], versions: {}, cwd: () => '/' },
    crypto: { subtle: {} },
    performance: { now: () => Date.now() },
    fetch: missing('The internet'),
    // Nothing happens while a page is built, so waiting has no use.
    setTimeout: (f, _ms, ...all) => void Promise.resolve().then(() => f(...all)),
    clearTimeout: nothing,
    queueMicrotask: (f) => void Promise.resolve().then(f)
  });
})();
