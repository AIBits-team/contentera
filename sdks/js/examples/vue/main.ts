import { createApp, h } from 'vue';
import { useContentera } from '@contentera/client/vue';
import { posts } from '../posts';

createApp({
  setup() {
    const { state, refresh } = useContentera(posts('/api'));
    return () => h('div', [
      h('h1', 'Articles'),
      state.value.loading && h('p', { role: 'status' }, 'Loading…'),
      state.value.error && h('p', { role: 'alert' }, state.value.error.message),
      h('ul', state.value.data?.map(post => h('li', { key: post.id }, post.title)) ?? []),
      h('button', { onClick: refresh, disabled: state.value.loading }, 'Refresh')
    ]);
  }
}).mount('#app');
