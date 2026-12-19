import { html, render } from 'lit';
import { defineContenteraElements } from '@contentera/client/browser';

defineContenteraElements();
const target = document.getElementById('app');
if (!target) throw new Error('Missing app container');
const refresh = () => document.querySelector<HTMLElement & { refresh(): void }>('contentera-list')?.refresh();
render(html`<h1>Articles</h1>
  <contentera-list collection="web_posts"></contentera-list>
  <button @click=${refresh}>Refresh</button>`, target);
