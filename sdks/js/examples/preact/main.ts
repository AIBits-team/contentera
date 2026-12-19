import { h, render } from 'preact';
import { useContentera } from '@contentera/client/preact';
import { posts } from '../posts';

const load = posts('/api');
function Articles() {
  const { data, error, loading, refresh } = useContentera(load);
  return h('section', null,
    h('h1', null, 'Articles'),
    error && h('p', { role: 'alert' }, error.message),
    h('ul', null, data?.map(post => h('li', { key: post.id }, post.title))),
    h('button', { onClick: refresh, disabled: loading }, 'Refresh')
  );
}
const target = document.getElementById('app');
if (!target) throw new Error('Missing app container');
render(h(Articles, null), target);
