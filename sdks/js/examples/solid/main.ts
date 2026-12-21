import { render } from 'solid-js/web';
import html from 'solid-js/html';
import { createContentera } from '@contentera/client/solid';
import { posts } from '../posts';

const target = document.getElementById('app');
if (!target) throw new Error('Missing app container');
render(() => {
  const { state, refresh } = createContentera(posts('/api'));
  return html`<section>
    <h1>Articles</h1>
    <p role="alert">${() => state().error?.message}</p>
    <ul>${() => state().data?.map(post => html`<li>${post.title}</li>`)}</ul>
    <button onClick=${refresh} disabled=${() => state().loading}>Refresh</button>
  </section>`;
}, target);
