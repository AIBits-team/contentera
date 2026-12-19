import { createClient, type RequestOptions } from '@contentera/client';
import type { Collections } from './contentera.generated';

export function posts(url: string) {
  const client = createClient<Collections>({ url });
  return (options?: RequestOptions) => client.items('web_posts').list({
    fields: ['id', 'title'], sort: ['title'], limit: 20
  }, options);
}
