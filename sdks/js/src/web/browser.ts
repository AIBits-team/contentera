import { createClient } from '../client.js';
import { start } from './query.js';

export { createClient, start as watchQuery };
export type { Query, QueryState } from './query.js';

/** Explicit registration keeps the module safe to import during server rendering. */
export function defineContenteraElements() {
  if (customElements.get('contentera-list')) return;
  class ContenteraList extends HTMLElement {
    static observedAttributes = ['api', 'collection', 'field'];
    private request?: ReturnType<typeof start>;

    connectedCallback() { this.sync(); }
    attributeChangedCallback() { if (this.isConnected) this.sync(); }
    disconnectedCallback() { this.request?.stop(); }
    refresh() { this.request?.refresh(); }

    private sync() {
      this.request?.stop();
      const collection = this.getAttribute('collection');
      const field = this.getAttribute('field') ?? 'title';
      const url = this.getAttribute('api') ?? '/api';
      const valid = /^[a-z][a-z0-9_]{0,60}$/;
      if (!collection || !valid.test(collection) || !valid.test(field) || !url) {
        this.setAttribute('aria-busy', 'false');
        this.textContent = 'Specify an API, collection and field.';
        return;
      }
      const client = createClient({
        url, fetch: (input, init) => fetch(input, { ...init, credentials: 'omit' })
      });
      this.request = start(
        options => client.items(collection).list({ fields: [field], limit: 20 }, options),
        state => {
          this.setAttribute('aria-busy', String(state.loading));
          if (state.loading) { this.textContent = 'Loading…'; return; }
          if (state.error) {
            this.textContent = 'Could not load items.';
            this.dispatchEvent(new CustomEvent('contentera-error', { detail: state.error }));
            return;
          }
          const list = document.createElement('ul');
          for (const row of state.data) {
            const li = document.createElement('li');
            const value = Object.hasOwn(row, field) ? row[field] : null;
            li.textContent = value == null ? '' : typeof value === 'string' ? value : JSON.stringify(value);
            list.append(li);
          }
          this.replaceChildren(list);
          this.dispatchEvent(new CustomEvent('contentera-load', { detail: state.data }));
        }
      );
    }
  }
  customElements.define('contentera-list', ContenteraList);
}
