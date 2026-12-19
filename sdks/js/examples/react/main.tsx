import { createRoot } from 'react-dom/client';
import { useContentera } from '@contentera/client/react';
import { posts } from '../posts';

const load = posts('/api');

function Articles() {
  const { data, loading, error, refresh } = useContentera(load);
  return <>
    <h1>Articles</h1>
    {loading && <p role="status">Loading…</p>}
    {error && <p role="alert">{error.message}</p>}
    <ul>{data?.map(post => <li key={post.id}>{post.title}</li>)}</ul>
    <button onClick={refresh} disabled={loading}>Refresh</button>
  </>;
}

const target = document.getElementById('app');
if (!target) throw new Error('Missing app container');
createRoot(target).render(<Articles />);
