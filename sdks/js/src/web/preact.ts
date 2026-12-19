import { useCallback, useEffect, useState } from 'preact/hooks';
import { start, type Query, type QueryState } from './query.js';

/** Pass a stable function (useCallback for queries depending on props). */
export function useContentera<T>(load: Query<T>) {
  const [revision, setRevision] = useState(0);
  const refresh = useCallback(() => { setRevision(n => n + 1); }, []);
  const [state, setState] = useState<QueryState<T>>({ loading: true });
  useEffect(() => start(load, setState).stop, [load, revision]);
  return { ...state, refresh };
}
